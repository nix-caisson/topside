# SPDX-License-Identifier: MIT
#
# A structural top configuration that tests/golden.sh evaluates with
# `--file`, built from the caisson the fixture flake in tests/fixture
# locks. It holds the structural configuration `rack` and the NixOS
# configuration `box`, which has no `nixos` ecosystem source, so caisson
# refuses it.
let
  fixture = builtins.getFlake ("path:" + toString ./fixture);
  inherit (fixture.inputs) caisson;
  lib = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake (fixture.inputs // { self = fixture; });
    name = "refused";
    systems = [ "x86_64-linux" ];
  };
in
lib.caisson.structural.mkTopConfiguration {
  moduleImports = _lib: [ ];
  configModule =
    { lib, ... }:
    {
      caisson.children.structural.rack = lib.caisson.structural.mkConfiguration {
        moduleImports = _lib: [ ];
        configModule = { };
      };
      caisson.children.nixos.box = lib.caisson.nixos.mkConfiguration {
        ecosystemSrc = _dependencies: null;
        configModule = { };
      };
    };
}
