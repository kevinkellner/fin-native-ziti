{
  description = "FinNative (plxnative) — a native Jellyfin client for LG webOS TVs. Nix dev shell, host checks, the desktop simulator, and (where the webOS NDK publishes a host build) the ARM/webOS product binary (see docs/nix-build.md).";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # Provides the exact pinned Rust release (rust-modules/rust-toolchain.toml) including the
    # prebuilt armv7-unknown-linux-gnueabi std the webOS cross-build links, which nixpkgs' own
    # rustc does not ship. Its tarballs come from static.rust-lang.org at fetch time.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { self, nixpkgs, rust-overlay }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        "x86_64-darwin"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs { inherit system; }));

      # The Rust toolchain is pinned by rust-modules/rust-toolchain.toml (the ONE pin the
      # Makefile and CI also read). The Makefile invokes `cargo +<channel>` explicitly, so a nix
      # build cannot rely on the file alone: the toolchain is registered under that channel name
      # in a rustup home (see rustupHomeFor below).
      rustChannel =
        pkgs:
        let
          line = builtins.head (
            builtins.filter (l: builtins.match "channel[[:space:]]*=.*" l != null) (
              # builtins.split interleaves the separator match after every line — an empty
              # list when the pattern has no capture groups — so keep only the string lines.
              builtins.filter builtins.isString (
                builtins.split "\n" (builtins.readFile ./rust-modules/rust-toolchain.toml)
              )
            )
          );
          m = builtins.match ".*channel[[:space:]]*=[[:space:]]*\"([^\"]+)\".*" line;
        in
        builtins.head m;
      rustToolchainHome =
        pkgs:
        pkgs.runCommand "rust-toolchain-home" { } ''
          mkdir -p "$out/bin"
          ln -s ${pkgs.rustc}/bin/rustc "$out/bin/rustc"
          ln -s ${pkgs.cargo}/bin/cargo "$out/bin/cargo"
          ln -s ${pkgs.clippy}/bin/clippy-driver "$out/bin/clippy-driver"
          ln -s ${pkgs.rustfmt}/bin/rustfmt "$out/bin/rustfmt"
          ln -s ${pkgs.rustc}/lib "$out/lib"
        '';
      # A rustup home with the pinned channel linked to the given toolchain, for networkless
      # `cargo +<channel>` invocations inside derivations. `cargo +<channel>` resolves the name
      # against the host triple, so the toolchain directory must be named `<channel>-<host>`;
      # `rustup toolchain link` cannot create that (it rejects official-looking names as custom),
      # so the symlink is made directly.
      rustupHomeFor =
        pkgs: toolchain:
        pkgs.runCommand "rustup-home" { } ''
          mkdir -p "$out/toolchains"
          ln -s ${toolchain} "$out/toolchains/${rustChannel pkgs}-${pkgs.stdenv.hostPlatform.config}"
        '';
      rustupHome = pkgs: rustupHomeFor pkgs (rustToolchainHome pkgs);
      # The exact pinned toolchain (channel + armv7 std) from rust-modules/rust-toolchain.toml,
      # via rust-overlay — the webOS cross-build needs the armv7 rust-std, which nixpkgs' rustc
      # does not ship.
      pinnedRust =
        pkgs:
        (import nixpkgs {
          inherit (pkgs) system;
          overlays = [ rust-overlay.overlays.default ];
        }).rust-bin.fromRustupToolchainFile
          ./rust-modules/rust-toolchain.toml;

      # ci/dependencies.json is the ONE place the pinned downloads live; read it so the flake
      # fetches exactly the pinned bytes (URL + sha256) instead of duplicating them here.
      depsManifest = builtins.fromJSON (builtins.readFile ./ci/dependencies.json);
      depEntry = id: builtins.head (builtins.filter (e: e.id == id) depsManifest);
      # The webOS NDK publishes exactly three host builds (see the Makefile's setup-env); there
      # is no linux-x86_64 asset, so the webOS package exists only on these systems.
      webosNdkAssetKey = {
        "aarch64-linux" = "linux-aarch64";
        "aarch64-darwin" = "darwin-arm64";
        "x86_64-darwin" = "darwin-x86_64";
      };
      webosNdk =
        pkgs:
        if !builtins.hasAttr pkgs.system webosNdkAssetKey then
          null
        else
          let
            asset = (depEntry "webos-ndk").assets.${webosNdkAssetKey.${pkgs.system}};
          in
          pkgs.fetchurl {
            inherit (asset) url sha256;
            name = asset.name;
          };
      # The archives ci/deps.py fetches for the ARM build, laid out exactly where deps.py's
      # cache_dir() looks, so every `deps.py fetch` is a cache hit and never touches the network.
      armDepIds = [
        "ffmpeg"
        "ziti-sdk"
        "sentry-native"
        "libass"
        "freetype"
        "fribidi"
        "harfbuzz"
        "libunibreak"
        "nanosvg"
      ];
      depsCache =
        pkgs:
        let
          assetsOf = dep: if dep ? assets then dep.assets else { archive = { name = dep.archive; inherit (dep) url sha256; }; };
          destOf = dep: asset:
            if dep ? assets then "${dep.id}-${builtins.substring 0 12 dep.version}/${asset.name}" else asset.name;
          lines = pkgs.lib.concatMap (
            dep:
            pkgs.lib.mapAttrsToList (
              _key: asset:
              "install -Dm644 ${
                pkgs.fetchurl {
                  inherit (asset) url sha256;
                  name = asset.name;
                }
              } \"$out/${destOf dep asset}\""
            ) (assetsOf dep)
          ) (map depEntry armDepIds);
        in
        pkgs.runCommand "fin-native-deps-cache" { } ''
          mkdir -p "$out"
          ${pkgs.lib.concatStringsSep "\n" lines}
        '';
      # ziti-sdk-c's CMake git-clones tlsuv at configure time and looks up libuv, libsodium,
      # llhttp and protobuf-c through pkg-config / find_package. The versions below are the ones
      # the pinned ziti-sdk-c's own vcpkg baseline (vcpkg.json) pins; fetching them here keeps the
      # sandbox build offline (tlsuv is handed to CMake via FETCHCONTENT_SOURCE_DIR_TLSUV).
      tlsuvSrc = pkgs: pkgs.fetchzip {
        url = "https://codeload.github.com/openziti/tlsuv/tar.gz/refs/tags/v0.46.4";
        sha256 = "sha256-VS4L/pN8JUyiryl/QE+XmuF1BOBMPd+2fHLH/8MFZto=";
      };
      zitiCDepTarballs = pkgs: {
        libuv = pkgs.fetchurl {
          url = "https://codeload.github.com/libuv/libuv/tar.gz/refs/tags/v1.53.0";
          sha256 = "sha256-J58/Z6JLuZIf6ZnKbNXjMvrejVFYc++boFS3DnCjHZ4=";
          name = "libuv-1.53.0.tar.gz";
        };
        libsodium = pkgs.fetchurl {
          url = "https://codeload.github.com/jedisct1/libsodium/tar.gz/refs/tags/1.0.22";
          sha256 = "sha256-cp79t1viKr7T7zGCRnSXavQwCPkAutm1ds5BLW9lkXU=";
          name = "libsodium-1.0.22.tar.gz";
        };
        llhttp = pkgs.fetchurl {
          url = "https://codeload.github.com/nodejs/llhttp/tar.gz/refs/tags/v9.4.3";
          sha256 = "sha256-04l+xiY7oe7RPsw31U6cQta7bwTHhSSQvIp+9TJsU+E=";
          name = "llhttp-9.4.3.tar.gz";
        };
        protobuf-c = pkgs.fetchurl {
          url = "https://codeload.github.com/protobuf-c/protobuf-c/tar.gz/refs/tags/v1.5.2";
          sha256 = "sha256-zqRu6qGcUpJJOLWCxdEopu07b7Wz9Gd0dqF4HMBuA/M=";
          name = "protobuf-c-1.5.2.tar.gz";
        };
      };

      # Everything the host side of the Makefile needs: the host unit suite + lint gate
      # (`make check`), the desktop simulator (`make sim`, links SDL2/SDL2_ttf/ffmpeg through
      # pkg-config), and the TV tools.
      hostPackages = pkgs: with pkgs; [
        bashInteractive
        git
        gnumake
        python3
        pkg-config
        cmake
        gcc
        openssh
        sshpass
        SDL2
        SDL2_ttf
        ffmpeg
      ];
      # A cargo home whose config.toml redirects crates-io to the lockfile-vendored sources, so
      # `make check` / `cargo test` work in a networkless nix build.
      vendoredCargoHome = pkgs: pkgs.runCommand "fin-native-cargo-home" { } ''
        mkdir -p "$out"
        cat > "$out/config.toml" <<'EOF'
        [source.crates-io]
        replace-with = "vendored-sources"
        [source.vendored-sources]
        directory = "${pkgs.rustPlatform.importCargoLock { lockFile = ./rust-modules/Cargo.lock; }}"
        [net]
        offline = true
        EOF
      '';
    in
    {
      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = (hostPackages pkgs) ++ [ pkgs.rustup ];
          shellHook = ''
            echo "fin-native: rust is pinned by rust-modules/rust-toolchain.toml;"
            echo "             rustup installs that channel on first cargo run in rust-modules/."
            echo "             ARM/webOS product build: make setup-env (webosbrew NDK), then make."
          '';
        };
      });

      packages = forAllSystems (
        pkgs:
        {
          # The desktop simulator (`make sim`'s binary), built for the host with vendored crates.
          plxnative-sim = pkgs.stdenv.mkDerivation {
          pname = "plxnative-sim";
          version = "0.2.1";
          # The whole repo: the crates' build scripts read ../locales and ../assets from the
          # workspace root, not just rust-modules/.
          src = ./.;
          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.rustup
            pkgs.python3
          ];
          buildInputs = with pkgs; [
            SDL2
            SDL2_ttf
            ffmpeg
            libGL
          ];
          buildPhase = ''
            runHook preBuild
            export RUSTUP_HOME=${rustupHome pkgs}
            export CARGO_HOME=${vendoredCargoHome pkgs}
            export PATH="${pkgs.rustup}/bin:$PATH"
            # build scripts stage nanosvg through ci/deps.py: seed its cache so that is offline
            export PLX_DEPS_CACHE=${depsCache pkgs}
            cargo +${rustChannel pkgs} build --release --offline --manifest-path rust-modules/Cargo.toml --features sim -p plx_platform_desktop --bin plxnative-sim
            runHook postBuild
          '';
          installPhase = ''
            mkdir -p "$out/bin"
            install -m755 rust-modules/target/release/plxnative-sim "$out/bin/plxnative-sim"
          '';
        };
          default = self.packages.${pkgs.system}.plxnative-sim;
        }
        # The ARM/webOS product binary (`make pkg/plxnative`), cross-built inside the sandbox:
        # the pinned webOS NDK, the pinned Rust release with its armv7 std, and every ci/deps.py
        # archive pre-seeded, so the build needs no network. Only on systems the NDK publishes
        # a build for (there is no linux-x86_64 asset — CI uses ubuntu-24.04-arm for the same
        # reason).
        // nixpkgs.lib.optionalAttrs (webosNdk pkgs != null) {
          plxnative-webos = pkgs.stdenv.mkDerivation {
            pname = "plxnative-webos";
            version = "0.2.1";
            src = ./.;
            nativeBuildInputs = (hostPackages pkgs) ++ [
              pkgs.rustup
              pkgs.cmake
              pkgs.autoconf
              pkgs.automake
              pkgs.libtool
              pkgs.nasm
              pkgs.yasm
              pkgs.curl
              pkgs.gnutar
              pkgs.bzip2
            ];
            buildPhase = ''
              runHook preBuild
              export HOME=$PWD/home
              mkdir -p "$HOME"
              # The pinned webOS NDK, relocated to its sandbox path.
              mkdir -p ndk
              tar xjf ${webosNdk pkgs} -C ndk
              export WEBOS_SDK=$PWD/ndk/arm-webos-linux-gnueabi_sdk-buildroot
              (cd "$WEBOS_SDK" && ./relocate-sdk.sh)
              # The pinned Rust release (with the armv7 std) under the channel name the
              # Makefile passes as `cargo +<channel>`, and lockfile-vendored crates.
              export RUSTUP_HOME=${rustupHomeFor pkgs (pinnedRust pkgs)}
              export CARGO_HOME=${vendoredCargoHome pkgs}
              export PATH="${pkgs.rustup}/bin:$PATH"
              # ci/deps.py cache: every pinned archive, so no fetch touches the network.
              export PLX_DEPS_CACHE=${depsCache pkgs}
              export PLX_CHECK_LOCK=off
              export PLX_DISK_BUDGET_DONE=1
              # ziti-sdk-c's CMake git-clones tlsuv and pkg-config/find_package's libuv,
              # libsodium, llhttp and protobuf-c: hand it the fetched tlsuv source and an ARM
              # prefix with those four (versions from ziti's vcpkg baseline), built with the NDK.
              zitiDeps=$PWD/ziti-deps
              mkdir -p "$zitiDeps" build
              NDKCC=$WEBOS_SDK/bin/arm-webos-linux-gnueabi-gcc
              SYSROOT=$WEBOS_SDK/arm-webos-linux-gnueabi/sysroot
              mkdir -p build/libuv build/libsodium build/llhttp build/protobuf-c
              tar xzf ${(zitiCDepTarballs pkgs).libuv} -C build/libuv --strip-components=1
              tar xzf ${(zitiCDepTarballs pkgs).libsodium} -C build/libsodium --strip-components=1
              tar xzf ${(zitiCDepTarballs pkgs).llhttp} -C build/llhttp --strip-components=1
              tar xzf ${(zitiCDepTarballs pkgs).protobuf-c} -C build/protobuf-c --strip-components=1
              cmake -S build/libuv -B build/libuv-b \
                -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=arm \
                -DCMAKE_C_COMPILER=$NDKCC -DCMAKE_SYSROOT=$SYSROOT \
                -DCMAKE_INSTALL_PREFIX="$zitiDeps" -DBUILD_SHARED_LIBS=OFF \
                -DLIBUV_BUILD_TESTS=OFF -DLIBUV_BUILD_BENCHMARKS=OFF -DLIBUV_BUILD_EXAMPLES=OFF
              cmake --build build/libuv-b -j"$(nproc)" && cmake --install build/libuv-b
              cmake -S build/llhttp -B build/llhttp-b \
                -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=arm \
                -DCMAKE_C_COMPILER=$NDKCC -DCMAKE_SYSROOT=$SYSROOT \
                -DCMAKE_INSTALL_PREFIX="$zitiDeps" -DBUILD_SHARED_LIBS=OFF \
                -DLLHTTP_BUILD_TESTS=OFF -DLLHTTP_BUILD_UTILS=OFF
              cmake --build build/llhttp-b -j"$(nproc)" && cmake --install build/llhttp-b
              (cd build/libsodium && ./configure --host=arm-webos-linux-gnueabi \
                --prefix="$zitiDeps" --disable-shared --enable-static CC=$NDKCC)
              make -C build/libsodium -j"$(nproc)" && make -C build/libsodium install
              (cd build/protobuf-c && ./configure --host=arm-webos-linux-gnueabi \
                --prefix="$zitiDeps" --disable-shared --enable-static CC=$NDKCC)
              make -C build/protobuf-c -j"$(nproc)" && make -C build/protobuf-c install
              export PKG_CONFIG_PATH=$zitiDeps/lib/pkgconfig
              export ZITI_CMAKE_ARGS="-DFETCHCONTENT_SOURCE_DIR_TLSUV=${tlsuvSrc pkgs} -DCMAKE_PREFIX_PATH=$zitiDeps"
              make pkg/plxnative WEBOS_SDK="$WEBOS_SDK" -j"$(nproc)"
              runHook postBuild
            '';
            installPhase = ''
              mkdir -p "$out/bin"
              install -m755 pkg/plxnative "$out/bin/plxnative"
            '';
          };
        }
      );

      checks = forAllSystems (pkgs: {
        # The host gate (`make check`) in a networkless build: same cargo, offline, lockfile-
        # vendored. PLX_CHECK_LOCK=off because a nix build holds no competing local check.
        default = pkgs.stdenv.mkDerivation {
          pname = "fin-native-check";
          version = "0.2.1";
          src = ./.;
          nativeBuildInputs = (hostPackages pkgs) ++ [
            pkgs.rustup
            pkgs.libGL
          ];
          buildPhase = ''
            runHook preBuild
            export RUSTUP_HOME=${rustupHome pkgs}
            export CARGO_HOME=${vendoredCargoHome pkgs}
            export PATH="${pkgs.rustup}/bin:$PATH"
            export PLX_CHECK_LOCK=off
            export PLX_DISK_BUDGET_DONE=1
            # build scripts stage nanosvg through ci/deps.py: seed its cache so that is offline
            export PLX_DEPS_CACHE=${depsCache pkgs}
            make -s check-unlocked
            runHook postBuild
          '';
          installPhase = ''
            mkdir -p "$out"
            echo "make check passed" > "$out/result"
          '';
        };
      });
    };
}
