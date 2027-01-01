# SPDX-License-Identifier: MIT
#
# The manifest of a top configuration, written by hand, for `profiles`: the NixOS
# configuration `laptop` with the home-manager configurations `alice`
# and `bob` nested in `laptop`, each with a profile adapter in the shape the
# home-manager integration of caisson records. A switch to `laptop`
# sets the packages of `alice`, and the activation of `bob` sets his. `laptop`
# records no profile adapter. tests/golden.sh reads it with `--file`,
# so it needs no inputs.
let
  manifest = attrs: { _type = "caisson-manifest"; } // attrs;

  top = manifest {
    type = "structural";
    name = "profiles";
    parent = null;
    ancestors = [ ];
    childless = false;
    children.nixos.laptop = laptop;
  };

  # The result of the childless evaluation of `laptop`, as the
  # ancestors of `alice` and `bob` hold it.
  laptopChildless = manifest {
    type = "nixos";
    name = "laptop";
    ancestors = [ top ];
    childless = true;
  };

  laptop = laptopChildless // {
    childless = false;
    activation = { };
    children.system.x86_64-linux = system;
  };

  system = manifest {
    type = "system";
    name = "x86_64-linux";
    ancestors = [
      top
      laptopChildless
    ];
    children.home-manager = {
      alice = homeManagerConfiguration "alice" "systemConfiguration" "/etc/profiles/per-user/alice";
      bob = homeManagerConfiguration "bob" "activation" "/home/bob/.nix-profile";
    };
  };

  # A home-manager configuration whose packages profile is at
  # `packagesPath` and is set by `packagesSetBy`. The store paths are
  # made up.
  homeManagerConfiguration =
    name: packagesSetBy: packagesPath:
    let
      generation = "/nix/store/0000000000000000000000000000000${
        if name == "alice" then "a" else "b"
      }-home-manager-generation";
    in
    manifest {
      type = "home-manager";
      inherit name;
      system = "x86_64-linux";
      ancestors = [
        top
        laptopChildless
        system
      ];
      childless = false;
      children = { };
      activation.profileAdapter = _manifest: {
        activate = "${generation}/activate";
        profiles = {
          generations = {
            path = "\${XDG_STATE_HOME:-$HOME/.local/state}/nix/profiles/home-manager";
            holds = generation;
            setBy = "activation";
          };
          packages = {
            path = packagesPath;
            holds = "/nix/store/1111111111111111111111111111111${
              if name == "alice" then "a" else "b"
            }-home-manager-path";
            setBy = packagesSetBy;
          };
        };
      };
    };
in
top
