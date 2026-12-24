# SPDX-License-Identifier: MIT
#
# The pins of the checks and formatter partitions, read with
# `lib.caisson.pins.flake-compat`. Nothing evaluates the outputs of this
# flake.
{
  inputs.caisson.url = "github:nix-caisson/caisson";
  inputs.flake-parts.url = "github:hercules-ci/flake-parts";
  inputs.flake-parts.inputs.nixpkgs-lib.follows = "nixpkgs";
  # Same channel as the main flake, so partition evaluations agree with
  # the exported package set.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # The check of the home-manager module evaluates a home-manager
  # configuration.
  inputs.home-manager.url = "github:nix-community/home-manager";
  inputs.home-manager.inputs.nixpkgs.follows = "nixpkgs";
  inputs.treefmt-nix.url = "github:numtide/treefmt-nix";
  inputs.treefmt-nix.inputs.nixpkgs.follows = "nixpkgs";
  outputs = { ... }: { };
}
