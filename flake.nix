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
    inputs@{ self, caisson, ... }:
    let
      lib = caisson.lib.caisson.mkLib {
        dependencies = caisson.lib.caisson.pins.flake inputs;
        root = caisson.lib.caisson.roots.flake self ./.;
        name = "topside";
        systems = [
          "x86_64-linux"
          "aarch64-linux"
          "aarch64-darwin"
        ];
        projects = dependencies: {
          inherit (dependencies) caisson;
        };

        # The registrations, read from the directories under the root's
        # path. modules/ holds the home-manager module,
        # modules/homeManager/topside.
        conventions = caisson.lib.caisson.conventions;
      };
    in
    lib.caisson.flake-parts.mkTopConfiguration { };

}
