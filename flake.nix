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
        projects = {
          inherit caisson;
        };

        configs = lib: lib.caisson.mkModules ./configs;

        # The home-manager module, modules/homeManager/topside.
        modules = lib: lib.caisson.mkModules ./modules;

        pkgSets = lib: lib.caisson.nixpkgs.mkConfigurations { };

        pkgOverlays = lib: lib.caisson.mkPkgOverlays ./pkg-overlays;
      };
    in
    lib.caisson.flake-parts.mkTopConfiguration { };

}
