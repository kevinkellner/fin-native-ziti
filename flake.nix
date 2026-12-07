{
  description = "FinNative (plxnative) — a native Jellyfin client for LG webOS TVs. Nix dev shell, host checks and the desktop simulator; the ARM/webOS product build uses the webosbrew NDK via `make setup-env` (see docs/nix-build.md).";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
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
      # build cannot rely on the file alone: this links nixpkgs' rustc/cargo/clippy/rustfmt into
      # a directory rustup can register under that channel name with `rustup toolchain link`.
      rustChannel =
        pkgs:
        let
          line = builtins.head (
            builtins.filter (l: builtins.match "channel[[:space:]]*=.*" l != null) (
              builtins.split "\n" (builtins.readFile ./rust-modules/rust-toolchain.toml)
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
      # A rustup home with the pinned channel linked to the nixpkgs toolchain, for networkless
      # `cargo +<channel>` invocations inside derivations.
      rustupHome =
        pkgs:
        pkgs.runCommand "rustup-home" { } ''
          export RUSTUP_HOME="$out"
          mkdir -p "$out"
          ${pkgs.rustup}/bin/rustup toolchain link ${rustChannel pkgs} ${rustToolchainHome pkgs}
        '';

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

      packages = forAllSystems (pkgs: {
        # The desktop simulator (`make sim`'s binary), built for the host with vendored crates.
        plxnative-sim = pkgs.stdenv.mkDerivation {
          pname = "plxnative-sim";
          version = "0.2.1";
          src = ./rust-modules;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.rustup ];
          buildInputs = with pkgs; [
            SDL2
            SDL2_ttf
            ffmpeg
          ];
          buildPhase = ''
            runHook preBuild
            export RUSTUP_HOME=${rustupHome pkgs}
            export CARGO_HOME=${vendoredCargoHome pkgs}
            export PATH="${pkgs.rustup}/bin:$PATH"
            cd platform-desktop
            cargo +${rustChannel pkgs} build --release --offline --bin plxnative-sim
            runHook postBuild
          '';
          installPhase = ''
            mkdir -p "$out/bin"
            install -m755 target/release/plxnative-sim "$out/bin/plxnative-sim"
          '';
        };
        default = self.packages.${pkgs.system}.plxnative-sim;
      });

      checks = forAllSystems (pkgs: {
        # The host gate (`make check`) in a networkless build: same cargo, offline, lockfile-
        # vendored. PLX_CHECK_LOCK=off because a nix build holds no competing local check.
        default = pkgs.stdenv.mkDerivation {
          pname = "fin-native-check";
          version = "0.2.1";
          src = ./.;
          nativeBuildInputs = (hostPackages pkgs) ++ [ pkgs.rustup ];
          buildPhase = ''
            runHook preBuild
            export RUSTUP_HOME=${rustupHome pkgs}
            export CARGO_HOME=${vendoredCargoHome pkgs}
            export PATH="${pkgs.rustup}/bin:$PATH"
            export PLX_CHECK_LOCK=off
            export PLX_DISK_BUDGET_DONE=1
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
