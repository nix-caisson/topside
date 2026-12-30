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
        dependencies = caisson.lib.caisson.pins.flake inputs;
        # The root of the flake. mkLib reads the registrations from the
        # directories under it: modules/ holds the home-manager module,
        # modules/homeManager/topside, and packages/ the package.
        root = caisson.lib.caisson.roots.flake inputs ./.;
        # The crate at the root of the repository, which
        # packages/topside/package.nix builds.
        sourceDirs = lib: { rust-crates.topside = lib.caisson.mkSourceDir ./.; };
        name = "topside";
        systems = [
          "x86_64-linux"
          "aarch64-linux"
          "aarch64-darwin"
        ];
        projects = dependencies: {
          inherit (dependencies) caisson;
        };
      };
    in
    lib.caisson.flake-parts.mkTopConfiguration { };

}
