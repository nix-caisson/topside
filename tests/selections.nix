# SPDX-License-Identifier: MIT
#
# The manifest of a top configuration, written by hand, for `selection show`:
# the NixOS configuration `laptop`, whose selection records name the
# file that added each default. A file is recorded with the project
# that holds it, with a null project for a file in no project caisson
# knows, and without a project, as a caisson that records none writes
# it. tests/golden.sh reads it with `--file`, so it needs no inputs.
let
  manifest = attrs: { _type = "caisson-manifest"; } // attrs;

  top = manifest {
    type = "structural";
    name = "selections";
    parent = null;
    ancestors = [ ];
    childless = false;
    children.nixos.laptop = laptop;
  };

  # The level of a default the top configuration added: the empty name path.
  level = [ ];

  laptop = manifest {
    type = "nixos";
    name = "laptop";
    ancestors = [ top ];
    childless = false;
    children = { };
    moduleImports = {
      act = "default";
      position = null;
      selected = [
        "modules.nixos.caisson/default"
        "modules.nixos.homelab/base"
        "modules.nixos.extra"
      ];
      default = [
        {
          key = "modules.nixos.caisson/default";
          level = null;
          file = null;
        }
        {
          key = "modules.nixos.homelab/base";
          inherit level;
          file = "configs/base.nix";
          project = "homelab";
        }
        {
          key = "modules.nixos.extra";
          inherit level;
          file = "/etc/extra.nix";
          project = null;
        }
      ];
    };
    defaultModuleImports = {
      nixos = [
        {
          inherit level;
          file = "configs/base.nix";
          project = "homelab";
        }
        {
          inherit level;
          file = "/etc/extra.nix";
          project = null;
        }
        {
          inherit level;
          file = "modules/nixos/default/caisson";
        }
      ];
    };
    forChildren.extraDefaultModuleImports = {
      homeManager = [
        {
          file = "modules/nixos/default/caisson";
          project = "caisson";
        }
        {
          file = "/etc/extra.nix";
          project = null;
        }
        {
          file = "configs/users.nix";
        }
      ];
    };
  };
in
top
