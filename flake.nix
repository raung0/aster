{
  description = "aster — native fullscreen trackpad-first Jellyfin client";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixpkgs-26.11/nixexprs.tar.zst";

  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      mk = system:
        let
          pkgs = import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
          lib = pkgs.lib;
          linux = pkgs.stdenv.hostPlatform.isLinux;
          mpv = pkgs.mpv-unwrapped;
          # Winit and wgpu dynamically load these on Linux; link-time dependencies alone
          # are not sufficient when the libraries only exist in the Nix store.
          xlib = name: legacy:
            if builtins.hasAttr name pkgs then builtins.getAttr name pkgs
            else builtins.getAttr legacy pkgs.xorg;
          graphics = lib.optionals linux [
            pkgs.wayland
            pkgs.libxkbcommon
            pkgs.vulkan-loader
            pkgs.libglvnd
            (xlib "libx11" "libX11")
            (xlib "libxcursor" "libXcursor")
            (xlib "libxi" "libXi")
            (xlib "libxrandr" "libXrandr")
            (xlib "libxcb" "libxcb")
            (xlib "libxfixes" "libXfixes")
            (xlib "libxrender" "libXrender")
          ];
          libraryPath = lib.makeLibraryPath graphics;
          mpvLibrary = "${lib.getLib mpv}/lib/${if linux then "libmpv.so.2" else "libmpv.2.dylib"}";
          package = pkgs.rustPlatform.buildRustPackage {
            pname = "aster-jellyfin";
            version = "0.1.0";

            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ./assets ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
            buildInputs = [ mpv ] ++ graphics;
            doCheck = true;

            # The packaged executable finds libmpv without depending on global
            # loader paths, and retains the user's optional custom override.
            postFixup = ''
              wrapProgram "$out/bin/aster-jellyfin" \
                --set-default ASTER_MPV_LIBRARY "${mpvLibrary}" ${lib.optionalString linux ''--prefix LD_LIBRARY_PATH : "${libraryPath}"''}
            '';

            meta = {
              description = "Native trackpad-first fullscreen Jellyfin client";
              mainProgram = "aster-jellyfin";
              platforms = systems;
            };
          };
          webRust = pkgs.rust-bin.stable.latest.default.override {
            targets = [ "wasm32-unknown-unknown" ];
          };
          webPlatform = pkgs.makeRustPlatform { cargo = webRust; rustc = webRust; };
          wasm = pkgs.stdenvNoCC.mkDerivation {
            pname = "aster-web";
            version = "0.1.0";
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ./assets ./index.html ./Trunk.toml ];
            };
            cargoDeps = webPlatform.importCargoLock { lockFile = ./Cargo.lock; };
            nativeBuildInputs = [ webRust webPlatform.cargoSetupHook pkgs.wasm-bindgen-cli ];
            buildPhase = ''
              runHook preBuild
              cargo build --offline --locked --release --target wasm32-unknown-unknown --bin aster-web --features web
              runHook postBuild
            '';
            installPhase = ''
              runHook preInstall
              mkdir -p "$out"
              wasm-bindgen --target web --out-dir "$out" --out-name aster target/wasm32-unknown-unknown/release/aster-web.wasm
              substitute index.html "$out/index.html" \
                --replace-fail '<link data-trunk rel="copy-file" href="url.txt" />' "" \
                --replace-fail '<link data-trunk rel="rust" data-bin="aster-web" data-cargo-features="web">' '<script type="module">import init from "./aster.js"; await init();</script>'
              runHook postInstall
            '';
          };
          webShell = pkgs.mkShell {
            packages = [ webRust pkgs.trunk pkgs.wasm-bindgen-cli pkgs.python3 ];
          };
          shell = pkgs.mkShell {
            inputsFrom = [ package ];
            packages = [ pkgs.rustc pkgs.cargo pkgs.rustfmt pkgs.clippy pkgs.pkg-config pkgs.trunk ];
            # Configure dlopen for cargo run as well as the packaged executable.
            shellHook = ''
              export ASTER_MPV_LIBRARY="''${ASTER_MPV_LIBRARY:-${mpvLibrary}}"
              ${lib.optionalString linux ''
                export LD_LIBRARY_PATH="${libraryPath}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              ''}
            '';
          };
        in { inherit package shell wasm webShell; };
      bySystem = forAllSystems mk;
    in {
      packages = forAllSystems (system: {
        default = bySystem.${system}.package;
        aster-jellyfin = bySystem.${system}.package;
        wasm = bySystem.${system}.wasm;
      });
      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${bySystem.${system}.package}/bin/aster-jellyfin";
        };
      });
      devShells = forAllSystems (system: {
        default = bySystem.${system}.shell;
        wasm = bySystem.${system}.webShell;
      });
      checks = forAllSystems (system: {
        build-and-test = bySystem.${system}.package;
      });
    };
}
