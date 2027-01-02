# SPDX-License-Identifier: MIT
#
# A flakeless top configuration with no root, whose pins `pins.flake`
# takes from the inputs of the flake at @BASE@/path. A pin that
# `pins.flake` makes records no directory, and this directory holds no
# flake.lock, so topside refuses to move its pins. The script replaces
# @BASE@ with its temporary directory.
let
  flake = builtins.getFlake "path:@BASE@/path";
  inherit (flake.inputs) caisson;
  lib = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake flake.inputs;
    name = "upgrade-pins-flake";
    systems = [ "x86_64-linux" ];
    projects = _: { inherit caisson; };
    defaultEcosystemSrc = _: { nixpkgs-lib = caisson.inputs.nixpkgs-lib; };
  };
in
lib.caisson.structural.mkTopConfiguration { }
