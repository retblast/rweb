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
        libx11
        libxcb
        libxkbcommon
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
    in
    {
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
