# SPDX-License-Identifier: MIT
#
# The top configuration of tests/checks, which tests/checks/default.nix
# evaluates. It declares the volatile category `online`, the stages
# `quick` and `online`, and these checks, each for the system the test runs on:
#
# - `cheap` and `unbuilt`, of the category `eval`, which write an empty
#   file;
# - `needs-feature`, of the category `eval`, whose derivation requires
#   the system feature `topside-absent-feature`, which no Nix has;
# - `broken`, of the category `build`, which fails;
# - `probe`, of the category `online`: a fixed-output derivation whose
#   output is the pass marker, a file holding `pass`, and whose name
#   carries the hash of the store path of the program it runs. The
#   program passes when the builder's `probe` variable is `pass`
#   (tests/checks/default.nix).
{ ... }:
{ lib, ... }:
let
  nonce = builtins.getEnv "TOPSIDE_CHECKS_NONCE";
  probe = builtins.getEnv "TOPSIDE_CHECKS_PROBE";
in
{
  caisson.checkCategories.online = {
    description = "A check that reaches a service outside the build.";
    volatile = true;
  };

  caisson.checkStages.quick = {
    description = "the checks that only evaluate";
    select = entry: entry.category == "eval";
  };

  caisson.checkStages.online = {
    description = "the checks that reach a service";
    select = entry: entry.volatile;
  };

  perSystem =
    { pkgs, ... }:
    let
      empty = name: pkgs.runCommand "topside-checks-${name}-${nonce}" { } "touch $out";

      # A volatile check: the program run inside a fixed-output
      # derivation whose output is a file holding `pass`, named with
      # the hash of the store path of the program, so that a pass is
      # kept until the program changes.
      passMarker =
        {
          name,
          program,
          env,
        }:
        let
          programHash = builtins.substring 0 32 (
            builtins.baseNameOf (builtins.unsafeDiscardStringContext (toString program))
          );
        in
        pkgs.runCommand "${name}-${programHash}" (
          env
          // {
            outputHashMode = "flat";
            outputHashAlgo = "sha256";
            outputHash = builtins.hashString "sha256" "pass\n";
          }
        ) "${program} && echo pass > $out";
    in
    {
      caisson.checks = {
        cheap = {
          derivation = empty "cheap";
          category = "eval";
          description = "an empty file builds";
        };
        unbuilt = {
          derivation = empty "unbuilt";
          category = "eval";
          description = "another empty file builds";
        };
        needs-feature = {
          derivation = pkgs.runCommand "topside-checks-needs-feature-${nonce}" {
            requiredSystemFeatures = [ "topside-absent-feature" ];
          } "touch $out";
          category = "eval";
          description = "an empty file builds on a machine with a feature no Nix has";
        };
        broken = {
          derivation = pkgs.runCommand "topside-checks-broken-${nonce}" { } "exit 1";
          category = "build";
          description = "a build that fails";
        };
        probe = {
          derivation = passMarker {
            name = "topside-checks-probe";
            program = pkgs.writeShellScript "topside-checks-probe-${nonce}" ''
              if [ "$probe" = pass ]; then
                echo "the probe passed"
              else
                echo "the probe failed" >&2
                exit 1
              fi
            '';
            env = { inherit probe; };
          };
          category = "online";
          description = "the probe passes";
        };
      };
    };
}
