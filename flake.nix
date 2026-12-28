{
  description = "rweb native Wayland web browser powered by GPUI, Meniscus, and Ladybird";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6";

  outputs =
    { self, nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      inherit (pkgs) lib;
      libraries = with pkgs; [
        fontconfig
        freetype
        libdrm
        libgcc
        libglvnd
        libx11
        libxcb
        libxkbcommon
        mesa
        openssl
        vulkan-loader
        wayland
        ladybird
      ];
      tools = with pkgs; [
        clang
        pkg-config
      ];
      fonts = pkgs.makeFontsConf {
        fontDirectories = with pkgs; [
          cantarell-fonts
          dejavu_fonts
          noto-fonts-cjk-sans
          noto-fonts-color-emoji
        ];
      };
      browser = pkgs.rustPlatform.buildRustPackage {
        pname = "rweb";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./build.rs
            ./src
          ];
        };
        strictDeps = true;
        cargoLock = {
          lockFile = ./Cargo.lock;
          outputHashes = {
            "gpui-0.3.0" = "sha256-CY5iTFFadryoOYvDTTVCRu+0sdYcdabCq/DCZQO3YtA=";
            "meniscus-core-0.3.0" = "sha256-KjErOdH7UcE8Pwv9yBVYApzP6Cvk3rn4q+Qz8hgX5i0=";
            "naga-31.0.1" = "sha256-36bQyHuERQ5PB8V6osOC7w5vs4AjkfGbY1eoJ91dBLA=";
            "zed-font-kit-0.14.1-zed" = "sha256-KXygi0olNQi5yM8eaJVykNDtbPMDjT+cWPBF8UrtXR4=";
            "wasm_thread-0.3.3" = "sha256-+lRLCIk0S6Y5ORYjDKsYYHia2FtoSoh+rWkQh7mnPBE=";
          };
        };
        LADYBIRD_PREFIX = "${pkgs.ladybird}";
        RWEB_GL_LIB_PATH = lib.makeLibraryPath [
          pkgs.libglvnd
          pkgs.mesa
          pkgs.vulkan-loader
        ];
        nativeBuildInputs = tools ++ [
          pkgs.autoPatchelfHook
          pkgs.makeWrapper
        ];
        buildInputs = libraries;
        runtimeDependencies = map lib.getLib libraries;
        preCheck = ''
          export HOME="$TMPDIR/home"
          mkdir -p "$HOME"
          export FONTCONFIG_FILE=${fonts}
        '';
        postInstall = ''
          mkdir -p "$out/share/applications"
          cat > "$out/share/applications/rweb.desktop" <<EOF
          [Desktop Entry]
          Type=Application
          Name=rweb
          GenericName=Web Browser
          Exec=$out/bin/rweb %U
          Icon=web-browser
          Categories=Network;WebBrowser;
          MimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;
          Terminal=false
          EOF
          wrapProgram "$out/bin/rweb" \
            --set-default LADYBIRD_PREFIX "${pkgs.ladybird}" \
            --prefix LD_LIBRARY_PATH : "${
              lib.makeLibraryPath [
                pkgs.libglvnd
                pkgs.mesa
                pkgs.vulkan-loader
              ]
            }" \
            --run 'if [[ -z "$FONTCONFIG_FILE" && ! -r /etc/fonts/fonts.conf ]]; then export FONTCONFIG_FILE=${fonts}; fi'
        '';
        meta = {
          description = "Native Wayland web browser powered by GPUI, Meniscus, and Ladybird";
          mainProgram = "rweb";
        };
      };
    in
    {
      packages.${system}.default = browser;
      overlays.default = final: prev: { rweb = self.packages.${system}.default; };
      apps.${system}.default = {
        type = "app";
        program = lib.getExe browser;
        meta.description = "Native Wayland web browser";
      };

      devShells.${system}.default = pkgs.mkShell {
        strictDeps = true;
        packages =
          tools
          ++ (with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            git
            fontconfig.bin
            dbus
            libnotify
            ladybird
          ]);
        buildInputs = libraries;
        LADYBIRD_PREFIX = "${pkgs.ladybird}";
        RWEB_GL_LIB_PATH = lib.makeLibraryPath [
          pkgs.libglvnd
          pkgs.mesa
          pkgs.vulkan-loader
        ];
        LD_LIBRARY_PATH = lib.makeLibraryPath libraries;
        FONTCONFIG_FILE = fonts;
      };

      checks.${system}.formatting =
        pkgs.runCommand "rweb-format"
          {
            nativeBuildInputs = with pkgs; [
              cargo
              rustfmt
            ];
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                ./Cargo.toml
                ./build.rs
                ./src
              ];
            };
          }
          ''
            cd "$src"
            cargo fmt --all -- --check
            touch "$out"
          '';
    };
}
