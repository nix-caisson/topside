# SPDX-License-Identifier: MIT
#
# A structural top configuration that tests/golden.sh evaluates with
# `--file`, built from the caisson the fixture flake in tests/fixture
# locks. It declares the checks `ok`, which builds an empty file, and
# `broken-eval`, whose derivation throws when it is evaluated, as a
# package that does not evaluate does, both of the category `eval`.
# caisson forces every derivation of a configuration when one is
# forced, so the entry of each check throws when it is forced in full,
# and `check list` shows each, and the check `registries`, as refused.
let
  fixture = builtins.getFlake ("path:" + toString ./fixture);
  inherit (fixture.inputs) caisson;
  lib = caisson.lib.caisson.mkLib {
    dependencies = caisson.lib.caisson.pins.flake (fixture.inputs // { self = fixture; });
    name = "refused-derivation";
    systems = [ "x86_64-linux" ];
  };
in
lib.caisson.structural.mkTopConfiguration {
  moduleImports = _lib: [ ];
  configModule =
    { ... }:
    {
      caisson.checkStages.quick = {
        description = "the eval checks";
        select = entry: entry.category == "eval";
      };
      perSystem =
        { pkgs, ... }:
        {
          caisson.checks = {
            ok = {
              derivation = pkgs.runCommand "refused-derivation-ok" { } "touch $out";
              category = "eval";
              description = "an empty file builds";
            };
            broken-eval = {
              derivation = throw "refused-derivation: the package does not evaluate";
              category = "eval";
              description = "a package that does not evaluate";
            };
          };
        };
    };
}
