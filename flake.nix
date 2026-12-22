{
  description = "Haptics Extended - OSC-driven haptics for VRChat, with a standalone ESP firmware";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        rec {
          hapticsextended = pkgs.callPackage ./nix/package.nix { };
          default = hapticsextended;
        }
      );

      # NixOS module providing services.hapticsextended.
      nixosModules.hapticsextended = import ./nix/module.nix self;
      nixosModules.default = self.nixosModules.hapticsextended;

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ self.packages.${system}.hapticsextended ];
            packages = with pkgs; [
              nodejs
              pnpm
              cargo
              rustc
              rust-analyzer
              cargo-tauri
              platformio-core # for firmware/
            ];
          };
        }
      );

      formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt-rfc-style);
    };
}
