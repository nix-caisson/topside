# SPDX-License-Identifier: MIT
#
# The flake topside's golden tests read: a flake-parts caisson top holding the
# NixOS configuration `laptop`, with the home-manager configuration
# `alice` nested in `laptop`, and the package configs `default` and `other`.
# `laptop` is constructed with `defaultPkgs` selecting `other`, so it
# runs on `other`, and so does `alice`, which selects no set.
{
  description = "A flake that uses caisson, for topside's golden tests";

  inputs = {
    caisson.url = "github:nix-caisson/caisson";
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    nixpkgs-lib.url = "github:nix-community/nixpkgs.lib";
    flake-parts.url = "github:hercules-ci/flake-parts";
    flake-parts.inputs.nixpkgs-lib.follows = "nixpkgs-lib";
    home-manager.url = "github:nix-community/home-manager";
    home-manager.inputs.nixpkgs.follows = "nixpkgs";
    # The dependency the golden case of an overridden dependency
    # replaces with the flake in tests/override-spare. The names of the
    # dependencies fit on the `dependencies` line of `manifest show`
    # with caisson marked as overridden, so the golden tests print that
    # line whole on caisson main too.
    spare.url = "github:nix-systems/default";
  };

  outputs =
    inputs@{ caisson, ... }:
    let
      lib = caisson.lib.caisson.mkLib {
        dependencies = caisson.lib.caisson.pins.flake inputs;
        root = caisson.lib.caisson.roots.flake inputs ./.;
        name = "topside-fixture";
        # home-manager moves to its newest release branch by default;
        # the other dependencies move natively.
        upgrades.home-manager = {
          updater = "tag";
          args.pattern = "^release-[0-9]{2}\\.[0-9]{2}$";
        };
        systems = [ "x86_64-linux" ];
        projects = dependencies: {
          inherit (dependencies) caisson;
        };
        # NixOS comes from the nixpkgs dependency; the library,
        # flake-parts and home-manager come from the dependencies of
        # those names.
        defaultEcosystemSrc = dependencies: { nixos = dependencies.nixpkgs; };
      };
    in
    lib.caisson.flake-parts.mkTopConfiguration { };
}
