# Building with Nix

The repository ships a `flake.nix` at its root for the host side of the build — the pinned Rust
toolchain, the host unit suite and lint gate (`make check`), and the desktop simulator. The
ARM/webOS product build itself needs the webosbrew NDK, which is not packaged in nixpkgs; inside a
nix shell you install it once with `make setup-env` as usual (or point `WEBOS_SDK=` at one you
already have).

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
nix build .#plxnative-sim   # the desktop simulator binary, host build, crates vendored from Cargo.lock
nix flake check             # runs `make check` in a networkless build (offline, lockfile-vendored)
```

The derivations link the nixpkgs rust toolchain under the pinned channel name with
`rustup toolchain link`, because the Makefile invokes `cargo +<channel>` explicitly; cargo's crates
come from `rustPlatform.importCargoLock` over `rust-modules/Cargo.lock`, so both build offline.

## What Nix does not replace

- The **webOS NDK** (`make setup-env`, or `WEBOS_SDK=/path/to/native-toolchain`): the ARM
  cross-build links against the TV's own sysroot, which only the webosbrew buildroot provides.
- The **television** targets (`make deploy`, `make run`, `tests/run.py`): they need a configured
  TV (`.tv-host` / `~/.config/plxnative/tv-host`), which stays outside the sandbox.
- The OpenZiti SDK for the Ziti integration ([openziti.md](openziti.md)) is linked statically:
  `make ziti` cross-builds `vendor/ziti-prefix/lib/libziti.a` with the webOS NDK and the ARM build
  links it into the binary, so it is not a nix input either.
