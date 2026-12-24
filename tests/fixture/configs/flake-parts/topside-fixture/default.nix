# SPDX-License-Identifier: MIT
#
# The configuration of the flake: the NixOS configuration `laptop`, found by
# its name among the registered configurations, on the package config
# `other`, and the stage `evaluation`, which selects the checks of the
# category `eval`.
{ ... }:
{ lib, ... }:
{
  caisson.nixos.configurations.laptop = lib.caisson.nixos.mkConfiguration {
    defaultPkgs = pkgSets: pkgSets.other;
  };

  caisson.checkStages.evaluation = {
    description = "the checks that only evaluate";
    select = entry: entry.category == "eval";
  };
}
