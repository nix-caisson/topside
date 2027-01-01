# SPDX-License-Identifier: MIT
#
# Two top configurations written by hand. They hold dependencies that
# `dependency list` prints and that the fixture flake does not hold.
# tests/golden.sh reads each with `--file` and `--attr`, so they need
# no inputs.
#
#   pinless            a flake input beside two dependencies without a
#                      `pin`, a path and a string that names a store
#                      path. No pin system moves those two. Its root
#                      records the location of the tree, this
#                      directory, as well as the store copy.
#   npins-overridden   npins pins, two of them replaced by
#                      NPINS_OVERRIDE_<name>, which caisson records with
#                      `overridden = true` and no `rev` or `narHash`.
#                      The name of one of the two holds a byte npins
#                      writes as `_` in the name of the variable. Its
#                      root records no location.
let
  store = "/nix/store/00000000000000000000000000000000-source";
  root = path: {
    inherit path;
    outPath = store;
    dirty = false;
    rev = null;
    shortRev = null;
    revCount = null;
    dirtyRev = null;
    dirtyShortRev = null;
    lastModified = null;
    lastModifiedDate = null;
    narHash = null;
    submodules = null;
  };
  native = {
    updater = "native";
    args = { };
    position = null;
  };
  npinsFiles = {
    refs = "npins/sources.json";
    revisions = "npins/sources.json";
  };
  top = name: lib: {
    _type = "caisson-manifest";
    type = "structural";
    inherit name;
    parent = null;
    ancestors = [ lib ];
    nearest = { };
    inputs = [ lib ];
    childless = false;
    children = { };
  };
  lib = name: rootPath: dependencies: {
    _type = "caisson-manifest";
    type = "lib";
    inherit name dependencies;
    root = root rootPath;
    children = { };
  };
in
{
  pinless = top "pinless" (
    lib "pinless" ./. {
      nixpkgs = {
        outPath = store;
        pin = {
          system = "flake";
          files = {
            refs = "flake.nix";
            revisions = "flake.lock";
          };
          overridden = false;
          url = "github:NixOS/nixpkgs/nixos-unstable";
          follows = null;
          rev = "0000000000000000000000000000000000000000";
          narHash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
        upgrade = native;
      };
      extra = ./.;
      tree = store;
    }
  );
  npins-overridden = top "npins-overridden" (
    lib "npins-overridden" null {
      caisson = {
        outPath = ./.;
        pin = {
          system = "npins";
          files = npinsFiles;
          overridden = true;
          url = "https://github.com/nix-caisson/caisson.git";
          hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
        upgrade = native;
      };
      "nixpkgs.lib" = {
        outPath = ./.;
        pin = {
          system = "npins";
          files = npinsFiles;
          overridden = true;
          url = "https://github.com/nix-community/nixpkgs.lib.git";
          hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
        upgrade = native;
      };
      nixpkgs = {
        outPath = store;
        pin = {
          system = "npins";
          files = npinsFiles;
          overridden = false;
          url = "https://github.com/NixOS/nixpkgs.git";
          hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
          rev = "0000000000000000000000000000000000000000";
          narHash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        };
        upgrade = native;
      };
    }
  );
}
