# SPDX-License-Identifier: MIT
#
# Composed libraries that tests/golden.sh reads as caisson tops with
# `--file` and `--attr`. Each is built from the caisson the fixture
# flake in tests/fixture locks.
#
#   plain       a library with the dependencies of the fixture flake.
#   pin-error   a library whose dependencies come from
#               `lib.caisson.pins.flake` called without `self`, so the
#               pin of each dependency throws when it is read.
let
  fixture = builtins.getFlake ("path:" + toString ./fixture);
  inherit (fixture.inputs) caisson;
in
{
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
}
