# SPDX-License-Identifier: MIT
#
# The flakeless top configuration that tests/upgrade.sh moves the pins of, in
# a temporary copy: a structural configuration whose dependencies are
# the npins pins in npins/sources.json, which the script writes with
# npins against the local git repositories it creates as remotes. The
# script replaces @CAISSON@ with the reference of caisson the copy is
# evaluated with.
let
  caisson = builtins.getFlake "@CAISSON@";
  lib = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.npins ./npins;
    root = caisson.lib.caisson.roots.git ./.;
    name = "upgrade-npins";
    # alpha follows releases by default; beta moves natively.
    upgrades.alpha.updater = "release";
    systems = [ "x86_64-linux" ];
    projects = _: {
      inherit caisson;
    };
    defaultEcosystemSrc = _: { nixpkgs-lib = caisson.inputs.nixpkgs-lib; };
  };
in
lib.caisson.structural.mkTopConfiguration { }
