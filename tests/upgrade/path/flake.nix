# SPDX-License-Identifier: MIT
#
# A flake top configuration whose one pinned dependency is a `path`
# input, which Nix locks with a `narHash` and no revision. The script
# replaces @BASE@ with the directory that holds the local directory the
# input names, and @CAISSON@ with the reference of caisson the copy is
# evaluated with.
#
#   local   a path, moved natively when its files change
{
  description = "A flake top configuration with a path input";

  inputs = {
    caisson.url = "@CAISSON@";
    local.url = "path:@BASE@/local";
    local.flake = false;
  };

  outputs =
    inputs@{ caisson, ... }:
    let
      lib = caisson.lib.caisson.mkLib {
        dependencies = caisson.lib.caisson.pins.flake inputs;
        root = caisson.lib.caisson.roots.flake inputs ./.;
        name = "upgrade-path";
        systems = [ "x86_64-linux" ];
        defaultEcosystemSrc = _: { nixpkgs-lib = caisson.inputs.nixpkgs-lib; };
      };
    in
    lib.caisson.structural.mkTopConfiguration { };
}
