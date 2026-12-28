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
            pname = "aster-app";
            version = "0.1.0";

            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./crates ./assets ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
            buildInputs = [ mpv ] ++ graphics;
            doCheck = true;

            # The packaged executable finds libmpv without depending on global
            # loader paths, and retains the user's optional custom override.
            postFixup = ''
              wrapProgram "$out/bin/aster-app" \
                --set-default ASTER_MPV_LIBRARY "${mpvLibrary}" ${lib.optionalString linux ''--prefix LD_LIBRARY_PATH : "${libraryPath}"''}
            '';

            meta = {
              description = "Native trackpad-first fullscreen Jellyfin client";
              mainProgram = "aster-app";
              platforms = systems;
            };
          };
          webRust = pkgs.rust-bin.stable.latest.default.override {
            targets = [ "wasm32-unknown-unknown" ];
          };
          webPlatform = pkgs.makeRustPlatform { cargo = webRust; rustc = webRust; };
          mkWasm = webos: pkgs.stdenvNoCC.mkDerivation {
            pname = if webos then "aster-webos-web" else "aster-web";
            version = "0.1.0";
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./crates ./assets ./index.html ./Trunk.toml ];
            };
            cargoDeps = webPlatform.importCargoLock { lockFile = ./Cargo.lock; };
            nativeBuildInputs = [ webRust webPlatform.cargoSetupHook pkgs.wasm-bindgen-cli ];
            buildPhase = ''
              runHook preBuild
              cargo build --offline --locked --release --target wasm32-unknown-unknown --package aster-web --bin aster-web ${lib.optionalString webos "--features webos"}
              runHook postBuild
            '';
            installPhase = ''
              runHook preInstall
              mkdir -p "$out"
              wasm-bindgen --target web --out-dir "$out" --out-name aster target/wasm32-unknown-unknown/release/aster-web.wasm
              substitute index.html "$out/index.html" \
                --replace-fail '<link data-trunk rel="copy-file" href="url.txt" />' "" \
                --replace-fail '<link data-trunk rel="rust" href="crates/aster-web/Cargo.toml" data-bin="aster-web">' '<script type="module">import init from "./aster.js"; await init();</script>'
              runHook postInstall
            '';
          };
          wasm = mkWasm false;
          webos = pkgs.runCommand "aster-webos-0.1.0.ipk" { nativeBuildInputs = [ pkgs.imagemagick pkgs.ares-cli ]; } ''
            app="$TMPDIR/app"
            mkdir -p "$app" "$TMPDIR/package"
            cp -r ${mkWasm true}/. "$app/"
            chmod -R u+w "$app"
            magick -size 80x80 xc:'#161321' -fill '#c0a3ff' -draw 'polygon 40,10 46,32 68,40 46,46 40,70 34,46 12,40 34,32' "$app/icon.png"
            magick "$app/icon.png" -resize 130x130 "$app/largeIcon.png"
            cat > "$app/webos.js" <<'EOF'
            (function () {
              var canvas = document.getElementById('aster');
              canvas.tabIndex = 0;
              canvas.focus();
              window.addEventListener('keydown', function (event) {
                if (event.keyCode !== 461 || event.repeat) return;
                event.preventDefault();
                event.stopPropagation();
                var target = document.activeElement;
                if (!target || target === document.body) target = canvas;
                target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }));
                target.dispatchEvent(new KeyboardEvent('keyup', { key: 'Escape', code: 'Escape', bubbles: true }));
              }, true);
            }());
            EOF
            substituteInPlace "$app/index.html" --replace-fail '</body>' '<script src="webos.js"></script></body>'
            cat > "$app/appinfo.json" <<'EOF'
            {
              "id": "org.aster.jellyfin",
              "version": "0.1.0",
              "vendor": "Aster",
              "type": "web",
              "main": "index.html",
              "title": "Aster",
              "icon": "icon.png",
              "largeIcon": "largeIcon.png",
              "disableBackHistoryAPI": true,
              "requiredACG": [],
              "resolution": "1920x1080"
            }
            EOF
            export HOME="$TMPDIR"
            ares-package -o "$TMPDIR/package" "$app"
            cp "$TMPDIR/package/org.aster.jellyfin_0.1.0_all.ipk" "$out"
          '';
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
        in { inherit package shell wasm webos webShell; };
      bySystem = forAllSystems mk;
    in {
      packages = forAllSystems (system: {
        default = bySystem.${system}.package;
        aster-app = bySystem.${system}.package;
        wasm = bySystem.${system}.wasm;
        webos = bySystem.${system}.webos;
      });
      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${bySystem.${system}.package}/bin/aster-app";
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
