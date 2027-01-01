# SPDX-License-Identifier: MIT
#
# Three top configurations written by hand, for the check records `check
# list` and `check build` read that tests/checks does not hold.
# tests/golden.sh reads each with `--file` and `--attr`, so they need
# no inputs. Their checks are for x86_64-linux.
#
#   refused               the check `misdeclared`, of the volatile
#                         category `online`, whose `volatile` field
#                         throws, as caisson refuses it for a check whose
#                         derivation is not a fixed-output derivation,
#                         beside the check `fine`. The stage `online`
#                         selects by `volatile`, and the stage `quick` by
#                         the category `build`.
#   category-record       categories in `checkCategoryRecord`, the
#                         categories declared for the checks the top
#                         configuration gathers: `build`, which the top
#                         configuration declares, and `lab` and `idle`, which a
#                         nested configuration declares. The check
#                         `lab-check` names `lab`, and no check names
#                         `idle`.
#   declared-categories   the top configuration of `category-record` without
#                         `checkCategoryRecord`, as an older caisson
#                         writes it: its categories are those of
#                         `checkCategories`.
#
# The derivation of each check stands for one whose output is in the
# store: its derivation and its output are a file the evaluation
# writes, so `check build --no-run` finds the check present and runs no
# build.
let
  system = "x86_64-linux";
  drv =
    name:
    let
      file = builtins.toFile name "";
    in
    {
      type = "derivation";
      drvPath = file;
      outPath = file;
      outputs = [ "out" ];
      out.outPath = file;
    };
  code = line: [
    {
      project = "checks";
      file = toString ./check-records.nix;
      inherit line;
    }
  ];
  entry =
    name: fields:
    {
      inherit name system;
      from = {
        namePath = [ ];
        check = name;
      };
      description = "the check ${name}";
      code = code 1;
      top = null;
      volatile = false;
      requiredFeatures = [ ];
    }
    // fields;
  top =
    name: fields:
    {
      _type = "caisson-manifest";
      type = "structural";
      inherit name;
      parent = null;
      ancestors = [ ];
      nearest = { };
      inputs = [ ];
      childless = false;
      children = { };
    }
    // fields;
  build = {
    description = "The artifact builds.";
    volatile = false;
  };
  categoryTop =
    fields:
    top "categories" (
      {
        checkCategories = { inherit build; };
        checkStages = { };
        checkRecord.${system}.lab-check = entry "lab-check" { category = "lab"; };
        outputs.checks.${system}.lab-check = drv "lab-check";
      }
      // fields
    );
in
{
  refused = top "refused" {
    checkCategories = {
      inherit build;
      online = {
        description = "A check that calls a service outside the build.";
        volatile = true;
      };
    };
    checkStages = {
      quick = {
        description = "the checks that build";
        select = entry: entry.category == "build";
      };
      online = {
        description = "the checks that call a service";
        select = entry: entry.volatile;
      };
    };
    checkRecord.${system} = {
      fine = entry "fine" { category = "build"; };
      misdeclared = entry "misdeclared" {
        category = "online";
        description = "a volatile check that is not a fixed-output derivation";
        volatile = throw ''
          caisson: the check `misdeclared` of the top configuration,
          declared at checks: /repo/tests/check-records.nix:1, is of the volatile category
          `online`, and its derivation is not a fixed-output derivation.
        '';
      };
    };
    outputs.checks.${system} = {
      fine = drv "fine";
      misdeclared = drv "misdeclared";
    };
  };
  category-record = categoryTop {
    checkCategoryRecord = {
      inherit build;
      lab = {
        description = "Declared by a nested configuration.";
        volatile = false;
      };
      idle = {
        description = "Declared by a nested configuration, named by no check.";
        volatile = false;
      };
    };
  };
  declared-categories = categoryTop { };
}
