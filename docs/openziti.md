# Reach a Jellyfin server through OpenZiti

FinNative can reach its Jellyfin server over an [OpenZiti](https://openziti.io) network instead of
the open internet: the server becomes a dial-only Ziti service, and the app dials it through the
embedded OpenZiti C SDK. This guide explains how the integration works, how to build and deploy the
SDK on the TV, and how to enroll the app's identity with a **JWT** or with an **external
authenticator** such as authentik.

## How the integration works

- The new `plx_ziti` crate (`rust-modules/ziti/`) uses the OpenZiti C SDK (`libziti`) **linked
  statically into the app binary** (cargo feature `link-static`, enabled by the app's
  `ziti-static` feature on every build): `make ziti` cross-builds `libziti.a` for webOS and the
  Makefile links it into `pkg/plxnative` — no `dlopen`, no library to deploy, no DT_NEEDED. A host
  build without the feature links stub symbols and reports the SDK unavailable, using the server's
  own address.
- `plx_ziti::runtime` reads `ziti.json` from the install's runtime dir (`/tmp/<app id>`, see
  `make -s print-rundir`), enrolls or reloads the identity, and starts one **local forwarder**
  (`plx_ziti::tunnel`): a 127.0.0.1 listener that dials the Ziti service through the SDK for every
  accepted socket. All existing transports then work unchanged against `http://127.0.0.1:<port>`.
- The Jellyfin layer routes through it when a service is configured: the saved server record's
  `jellyfinZitiService` extension (`backend::ZITI_KEY`), else the `service` named in `ziti.json`
  (`backend::routed_base`, `backend::routed_client`).
- On a stable build, the plaintext loopback origin needs its credential grant like any plaintext
  server (Settings → *Unencrypted connections*); on a debug build it is allowed. Over the forwarder
  the bytes are encrypted by the overlay regardless.

## 1. The OpenZiti network

You need an OpenZiti controller and at least one edge router, and a **service** whose terminator
reaches the Jellyfin server (bind the server's host:port, or use a tunneler on the server's LAN):

```sh
ziti edge login https://<controller>:1280
ziti edge create service jellyfin                      # the service FinNative dials
ziti edge create service-policy jellyfin-dial Dial --identity-roles '#all' --service-roles '@jellyfin'
ziti edge create service-policy jellyfin-bind Bind --service-roles '@jellyfin' --identity-roles '#all'
# bind the service to the Jellyfin host:port (or run `ziti edge tunnel` on that LAN)
ziti edge create config jellyfin-host host.v1 '{"protocol":"tcp","hostname":"<jellyfin-host>","port":8096}'
ziti edge create config jellyfin-intercept intercept.v1 '{"protocols":["tcp"],"addresses":["jellyfin"],"ports":[{"low":8096,"high":8096}]}'
ziti edge update service jellyfin --configs jellyfin-intercept,jellyfin-host
```

(With a bind terminator on the server's LAN, skip the intercept config and point FinNative at the
service name directly.)

## 2. Build `libziti.a` for the TV (statically linked)

The SDK is **not** deployed as a shared library: nothing else on the TV uses libziti, so the app
links it statically, like its bundled FFmpeg/libass. `make ziti` runs `ci/build-ziti.sh`, which
fetches the pinned ziti-sdk-c source (entry `ziti-sdk` in `ci/dependencies.json`, sha256-verified
by `ci/deps.py`) and cross-builds it with the webOS NDK into `vendor/ziti-prefix/lib/libziti.a`;
the `pkg/plxnative` link line then pulls that archive in next to the Rust staticlib. Nothing is
added to DT_NEEDED.

```sh
make setup-env     # the webOS NDK, once
make ziti          # vendor/ziti-prefix/lib/libziti.a (ziti-sdk-c 1.23.0)
make               # pkg/plxnative now contains the SDK
```

The upstream [ziti-sdk-c releases](https://github.com/openziti/ziti-sdk-c/releases) also publish a
prebuilt `ziti-sdk-Linux-arm.zip`, but that build needs **OpenSSL 3 and glibc ≥ 2.34**, which webOS
does not ship — do not use it on the TV; the NDK build links against the TV's own sysroot instead.
The SDK is Apache-2.0 (see THIRD-PARTY-NOTICES.md). The exact API this app binds is the
high-level `Ziti_*` surface of `ziti/zitilib.h` (`Ziti_enroll_identity`, `Ziti_enroll_with_idp`,
`Ziti_load_context_with_timeout`, `Ziti_socket`/`Ziti_connect`, ...), see
`rust-modules/ziti/src/sdk.rs`.

## 3. Enroll the identity — JWT or external authenticator

Create the identity on the controller and pick an enrollment method:

```sh
ziti edge create identity device fin-tv --role-attributes tv \
  --external-id tv-001          # used with an external JWT signer (below)
```

### Option A: one-time enrollment JWT

```sh
ziti edge create identity device fin-tv --jwt-output /tmp/fin-tv.jwt   # or:
ziti edge enroll /tmp/fin-tv.jwt --out /tmp/finnative/ziti-identity.json
```

`fin-tv.jwt` is the one-time enrollment JWT; `Ziti_enroll_identity` (or the `ziti edge enroll` CLI)
trades it for the identity JSON. Copy the identity JSON to the TV's runtime dir as
`ziti-identity.json`.

### Option B: external authenticator (authentik)

Configure authentik as an **external JWT signer** on the controller (`ziti edge create
external-jwt-signer` with authentik's issuer and JWKS URL, `aud` matching the identity's
`external-id`), then enroll with a JWT authentik issues:

```sh
# the network JWT (bootstrap) plus the signer name drive the SDK's external flow:
ziti edge enroll --jwt <network.jwt> --idp authentik --out /tmp/finnative/ziti-identity.json
# or, for the interactive OIDC login, open the URL the CLI prints and finish in a browser.
```

FinNative supports the same two paths in `ziti.json`: `{"kind":"jwt", ...}` enrolls non-interactively
with the token; `{"kind":"external_signer", ...}` runs the signer's login flow
(`Ziti_enroll_with_idp` → `Ziti_enroll_login_url`/`Ziti_enroll_continue`, or
`Ziti_login_with_token` with a token the app already holds). Because the TV boot is headless, the
practical flow is to enroll **once** with the `ziti` CLI (or a one-shot token) and deploy the
resulting identity file; the app then reloads it on every start (`Ziti_load_context_with_timeout`).

## 4. Configure FinNative

Write `ziti.json` into the runtime dir (`/tmp/io.github.tiper.finnative/` for the stable install,
`/tmp/io.github.tiper.finnative.debug/` for debug). It is a secret (it carries the enrollment
token) — never commit it:

```json
{
  "identity_file": "/tmp/io.github.tiper.finnative/ziti-identity.json",
  "service": "jellyfin",
  "local_port": 18096,
  "enrollment": { "kind": "jwt", "token": "eyJhbGciOi..." }
}
```

- `service` — the Ziti service name from step 1.
- `local_port` — the forwarder's loopback port (0 = ephemeral).
- `enrollment` — `{"kind":"jwt","token":...}` or
  `{"kind":"external_signer","network_jwt":...,"signer":"authentik"}`.

To route one saved server specifically, its record also carries `"jellyfinZitiService": "jellyfin"`
(beside `jellyfinBase`); without it the global `ziti.json` service applies.

## 5. Verify

Start the app and watch the event log (`docs/agent-reference.md`): `ziti: reusing context ...`
means the runtime is up, and requests to `http://127.0.0.1:18096` are the ones traveling over the
overlay. From the TV (or the dev machine against the same service):

```sh
curl -s http://127.0.0.1:18096/System/Info/Public | head -c 200   # through FinNative's forwarder
```

If `ziti.json` is absent, the app logs nothing about Ziti and uses the server's own address — the
integration is strictly opt-in. (The SDK itself is always linked in; what opts in is the routing
configuration.)
