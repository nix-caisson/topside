# SPDX-License-Identifier: MIT
#
# The flake caisson top that tests/upgrade.sh moves the pins of, in a
# temporary copy. The script replaces @BASE@ with the directory that
# holds the local git repositories it creates as remotes, and @CAISSON@
# with the reference of caisson the copy is evaluated with.
#
#   alpha   pinned to a tag, moved by the tag updater
#   beta    follows the branch main, moved natively
#   gamma   pinned to a tag whose url is written a second time below,
#           so the flake writer refuses to set it
#   extra   a path, a dependency without a pin, which no pin system
#           moves; the script creates the directory
{
  description = "A flake caisson top whose pins topside upgrade moves";

  inputs = {
    caisson.url = "@CAISSON@";
    alpha.url = "git+file://@BASE@/alpha?ref=v1.0.0";
    alpha.flake = false;
    beta.url = "git+file://@BASE@/beta";
    beta.flake = false;
    gamma.url = "git+file://@BASE@/gamma?ref=v1.0.0";
    gamma.flake = false;
  };

  # The url of gamma, written again: "git+file://@BASE@/gamma?ref=v1.0.0"

  outputs =
    inputs@{ caisson, ... }:
    let
      lib = caisson.lib.caisson.mkLib {
        dependencies = caisson.lib.caisson.pins.flake inputs // {
          extra = ./extra;
        };
        root = caisson.lib.caisson.roots.flake inputs ./.;
        name = "upgrade-flake";
        # alpha moves by the tag updater by default; the other
        # dependencies move natively.
        upgrades.alpha = {
          updater = "tag";
          args.pattern = "^v[0-9]+\\.[0-9]+\\.[0-9]+$";
        };
        systems = [ "x86_64-linux" ];
        projects = dependencies: {
          inherit (dependencies) caisson;
        };
        defaultEcosystemSrc = _: { nixpkgs-lib = caisson.inputs.nixpkgs-lib; };
      };
    in
    lib.caisson.structural.mkTopConfiguration { };
}
