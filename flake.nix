{
  description = "Ambient edge lighting for Linux desktops that follows your music";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
    in
    {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "penumbra";
          inherit version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = with pkgs; [
            pkg-config
            rustPlatform.bindgenHook
            wrapGAppsHook4
            cmake
            gnumake
            patchelf
          ];

          # cmake is only for aws-lc-sys. Penumbra has no CMake project.
          dontUseCmakeConfigure = true;

          # nixpkgs asks aws-lc-sys for a system copy, which is not packaged here. Build it from source.
          preBuild = ''
            unset AWS_LC_SYS_USE_SYSTEM
          '';

          # Keep this list in step with the AUR `depends`.
          buildInputs = with pkgs; [
            wayland
            libxkbcommon
            pipewire
            libpulseaudio
            gtk4
            libadwaita
            linux-pam
            vulkan-loader
            xorg.libxcb
            xorg.libX11
          ];

          # The tests need a session bus and a GPU. The CI jobs run them.
          doCheck = false;

          postInstall = ''
            # `cargo build --workspace` also builds the xtask helper. Use it, then drop it.
            $out/bin/xtask dist-assets --out target/dist-assets
            rm $out/bin/xtask
            make install-assets SHELL=${pkgs.bash}/bin/bash DESTDIR=$out PREFIX=
            substituteInPlace $out/lib/systemd/user/penumbra.service \
              --replace-fail /usr/bin/penumbrad $out/bin/penumbrad
            substituteInPlace $out/share/dbus-1/services/dev.upayan.Penumbra.service \
              --replace-fail /usr/bin/penumbrad $out/bin/penumbrad
          '';

          # The programs load these libraries at run time.
          postFixup = ''
            for bin in penumbrad penumbra-cover penumbra-lock; do
              patchelf --add-rpath ${pkgs.lib.makeLibraryPath [
                pkgs.wayland pkgs.libxkbcommon pkgs.vulkan-loader pkgs.xorg.libX11 pkgs.xorg.libxcb
              ]} $out/bin/$bin
            done
          '';

          meta = {
            description = "Ambient edge lighting for Linux desktops that follows your music";
            homepage = "https://github.com/upayanmazumder/penumbra";
            license = with pkgs.lib.licenses; [ mit asl20 ];
            mainProgram = "penumbrad";
            platforms = systems;
          };
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.system}.default ];
          packages = with pkgs; [ cargo rustc clippy rustfmt rust-analyzer cargo-deny ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
            wayland libxkbcommon vulkan-loader pipewire libpulseaudio
          ]);
        };
      });
    };
}
