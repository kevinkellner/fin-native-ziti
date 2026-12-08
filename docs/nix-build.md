# Building with Nix

The repository ships a `flake.nix` at its root for the host side of the build — the pinned Rust
toolchain, the host unit suite and lint gate (`make check`), the desktop simulator — and, on the
systems the webOS NDK publishes a build for, the ARM/webOS product binary itself.

First lock the flake (the lockfile is generated on first use and is not committed):

```sh
nix flake lock
```

## Dev shell

```sh
nix develop
# inside the shell:
make check          # host unit suite + lint gate (the CI host gate)
make setup-env      # webosbrew NDK + the pinned rust (rustup reads rust-modules/rust-toolchain.toml)
make                # ARM/webOS product build -> pkg/plxnative
make sim            # desktop simulator
```

The dev shell provides the pinned Rust channel (via `rustup`, which installs the exact channel from
`rust-modules/rust-toolchain.toml` on first use), python3, cmake, pkg-config, gcc, SDL2/SDL2_ttf,
ffmpeg, openssh and sshpass — everything `docs/building.md` lists for the host tools.

## Packages and checks

```sh
nix build .#plxnative-sim     # the desktop simulator binary, host build, crates vendored from Cargo.lock
nix build .#plxnative-webos   # the ARM/webOS product binary (pkg/plxnative), cross-built in the sandbox
nix flake check               # runs `make check` in a networkless build (offline, lockfile-vendored)
```

`plxnative-webos` exists only on `aarch64-linux`, `aarch64-darwin` and `x86_64-darwin`: the webOS
NDK publishes exactly those three host builds and no linux-x86_64 one (CI cross-builds on
`ubuntu-24.04-arm` for the same reason). It fetches the pinned NDK, the pinned Rust release with its
armv7 std (via the `rust-overlay` input, which reads `rust-modules/rust-toolchain.toml`), and every
archive `ci/deps.py` pins in `ci/dependencies.json`, then runs `make pkg/plxnative` offline. The
ziti step gets its tlsuv source and its libuv/libsodium/llhttp/protobuf-c ARM prefix (versions from
ziti-sdk-c's own vcpkg baseline) through `ZITI_CMAKE_ARGS` in `ci/build-ziti.sh`, so its CMake needs
no network either.

The derivations register the toolchain under the pinned channel name by symlinking it into a
rustup home as `<channel>-<host>` — `cargo +<channel>` resolves the name against the host triple,
and `rustup toolchain link` cannot create an official-looking name (rustup ≥ 1.29 rejects it as a
custom name), so the symlink is made directly. cargo's crates come from
`rustPlatform.importCargoLock` over `rust-modules/Cargo.lock`, so the builds are offline.

### Proxy allowlist for the fetches

The fixed-output fetches go through the egress proxy at fetch time; allow:

- `https://static.rust-lang.org/` — the rust-overlay toolchain tarballs (rustc/cargo/rust-std/clippy/rustfmt)
- `https://github.com/` (incl. `codeload.github.com`, `raw.githubusercontent.com`, `api.github.com`) — the NDK, the `ci/dependencies.json` archives, tlsuv and the ziti C deps
- `https://ffmpeg.org/` — the ffmpeg release tarball (its only pinned source)
- `https://cache.nixos.org/` — nixpkgs itself

Nothing inside a build touches the network: crates are vendored from `Cargo.lock`, the deps cache
is pre-seeded, and the toolchain is linked, not installed. (`rustup toolchain install` is never run
inside a nix build; if you run it by hand outside one, it needs `https://static.rust-lang.org/`.)

## What Nix does not replace

- The **television** targets (`make deploy`, `make run`, `tests/run.py`): they need a configured
  TV (`.tv-host` / `~/.config/plxnative/tv-host`), which stays outside the sandbox.
- `make setup-env` remains the way to get the NDK for a plain `make` outside nix
  (`WEBOS_SDK=/path/to/native-toolchain` overrides its location).
