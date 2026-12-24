# SPDX-License-Identifier: MIT
#
# The caisson top tests/check.sh runs `topside check` on: a structural
# caisson top, read with `--file`, whose configuration,
# configs/structural/topside-checks, declares cheap checks that build in
# seconds. It is read with `--impure`, as `--file` reads, because the
# checks depend on these environment variables, which the test sets:
#
# - TOPSIDE_CHECKS_NONCE is part of the name of every check, and of the
#   program of the volatile check, so that each run of the test starts
#   from checks no store holds yet;
# - TOPSIDE_CHECKS_PROBE stands for what the volatile check reaches
#   outside the build: the check passes when it is `pass` and fails
#   otherwise. It is handed to the builder of the check, not written into
#   its program, so the name of the pass marker, which carries the hash
#   of the program, stays the same whatever it holds.
#
# caisson, nixpkgs and the rest come from the lock of tests/fixture.
let
  fixture = builtins.getFlake "path:${toString ../fixture}";
  caisson = fixture.inputs.caisson;
  pins = caisson.lib.caisson.pins;
  lib = caisson.lib.caisson.mkLib {
    inherit (pins.flake-compat ../fixture) dependencies;
    root = pins.gitRoot ../..;
    name = "topside-checks";
    systems = [ builtins.currentSystem ];
    projects = {
      inherit caisson;
    };
    configs = lib: lib.caisson.mkModules ./configs;
    pkgSets = lib: lib.caisson.nixpkgs.mkConfigurations { };
  };
in
# The configuration registered under the name the composition declares,
# configs/structural/topside-checks.
lib.caisson.structural.mkTopConfiguration { }
