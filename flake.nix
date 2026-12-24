# SPDX-License-Identifier: MIT
{

  description = "Inspect a flake that uses caisson from the terminal";

  inputs = {
    caisson.url = "github:nix-caisson/caisson";
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The library comes from nix-community/nixpkgs.lib, a repository
    # that mirrors the lib directory of nixpkgs. The package sets take nixpkgs.
    nixpkgs-lib.url = "github:nix-community/nixpkgs.lib";
    flake-parts.url = "github:hercules-ci/flake-parts";
    flake-parts.inputs.nixpkgs-lib.follows = "nixpkgs-lib";
  };

  outputs =
    inputs@{ caisson, ... }:
    let
      lib = caisson.lib.caisson.mkLib {
        inherit (caisson.lib.caisson.pins.flake inputs) dependencies root;
        name = "topside";
        systems = [
          "x86_64-linux"
          "aarch64-linux"
          "aarch64-darwin"
        ];
        projects = dependencies: {
          inherit (dependencies) caisson;
        };

        # modules/ holds the home-manager module,
        # modules/homeManager/topside.
        inherit (caisson.lib.caisson.conventions ./.)
          configs
          modules
          pkgSets
          pkgOverlays
          ;
      };
    in
    lib.caisson.flake-parts.mkTopConfiguration { };

}
