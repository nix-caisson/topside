# SPDX-License-Identifier: MIT
#
# A flakeless top configuration whose pins tests/upgrade.sh moves in a
# temporary copy. Its dependencies are the inputs that the flake.lock in
# the directory above pins, read with `pins.flake-compat`. Its root is
# that directory, a git working tree. The file lies in a
# subdirectory of the root, so the pin files are found from the root
# and not from the directory of the file. The script replaces @CAISSON@
# with the reference of caisson the copy is evaluated with.
let
  caisson = builtins.getFlake "@CAISSON@";
  lib = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake-compat ../.;
    root = caisson.lib.caisson.roots.git ../.;
    name = "upgrade-flake-compat";
    systems = [ "x86_64-linux" ];
    projects = _: {
      inherit caisson;
    };
    defaultEcosystemSrc = _: { nixpkgs-lib = caisson.inputs.nixpkgs-lib; };
  };
in
lib.caisson.structural.mkTopConfiguration { }
