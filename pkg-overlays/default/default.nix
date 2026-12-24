# SPDX-License-Identifier: MIT
#
# The default package overlay: topside under `pkgs.topside`
# (packages/default.nix lists it). A consumer that lists this flake in
# `projects` holds it as `topside/default`, which its package sets apply
# by default. The scope name is bound here, so the package lands under
# `pkgs.topside` in any consumer.
{ closure-lib, ... }:
{
  overlay = closure-lib.caisson.nixpkgs.mkPackagesOverlay (
    { callPackage, ... }: import ./packages { inherit callPackage; }
  ) "topside";
}
