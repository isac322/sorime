{
  description = "Live voice dictation for KDE Plasma on Wayland";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = nixpkgs.lib.genAttrs systems (
        system:
        let
          inherit (nixpkgs.legacyPackages.${system}) callPackage lib;
        in
        {
          # Built from these sources.
          default = callPackage ./nix/package.nix { };
        }
        # Downloaded from the newest release. Only the branch `release` has its hashes.
        // lib.optionalAttrs (lib.pathExists ./nix/SHA256SUMS) {
          prebuilt = callPackage ./nix/prebuilt.nix { };
        }
      );
    };
}
