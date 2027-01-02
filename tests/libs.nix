# SPDX-License-Identifier: MIT
#
# Composed libraries that tests/golden.sh reads as top configurations with
# `--file` and `--attr`. Each is built from the caisson the fixture
# flake in tests/fixture locks.
#
#   plain       a library with the fixture flake's dependencies.
#   pin-error   a library whose dependencies come from
#               `lib.caisson.pins.flake` called without `self`, so
#               each dependency's pin throws when it is read.
#   pkgs        the package set that the package config `default` of
#               `plain` builds for x86_64-linux, whose package config
#               and lib are above it.
let
  fixture = builtins.getFlake ("path:" + toString ./fixture);
  inherit (fixture.inputs) caisson;
in
rec {
  plain = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake (fixture.inputs // { self = fixture; });
    name = "plain";
    systems = [ "x86_64-linux" ];
  };
  pin-error = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake (builtins.removeAttrs fixture.inputs [ "self" ]);
    name = "pin-error";
    systems = [ "x86_64-linux" ];
  };
  pkgs = plain.caisson-core.libManifest.pkgSets.default.children.nixpkgs.x86_64-linux.value;
}
