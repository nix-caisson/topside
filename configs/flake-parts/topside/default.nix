# SPDX-License-Identifier: MIT
{ ... }:
{
  inputs,
  lib,
  ...
}:
let
  # The formatters, for `nix fmt` and for the formatting check alike.
  treefmt = {
    programs.nixfmt.enable = true;
    programs.rustfmt = {
      enable = true;
      edition = "2021";
    };
  };
in
{

  imports = [ inputs.flake-parts.flakeModules.partitions ];

  # The tool's package is packages/topside/package.nix. caisson places
  # it in the package sets as `pkgs.topside.topside`, publishes it as
  # `packages.<system>.topside`, and exports the overlay that places it
  # as `overlays.default`.

  # `nix run github:nix-caisson/topside` needs packages.default to
  # resolve, and this repository ships one program.
  perSystem =
    { config, ... }:
    {
      packages.default = config.packages.topside;
    };

  partitionedAttrs.checks = "checks";
  partitionedAttrs.formatter = "formatter";

  partitions.formatter = {
    extraInputs = lib.caisson.pins.flake-compat ../../../tests/dependencies;
    module =
      { inputs, ... }:
      {
        imports = [ inputs.treefmt-nix.flakeModule ];
        perSystem.treefmt = treefmt;
      };
  };

  partitions.checks = {
    extraInputs = lib.caisson.pins.flake-compat ../../../tests/dependencies;
    module =
      { inputs, self, ... }:
      {
        imports = [ inputs.treefmt-nix.flakeModule ];
        perSystem =
          { system, pkgs, ... }:
          let
            # A home-manager configuration with the home-manager module
            # of topside enabled, and `settings` merged into
            # `programs.topside`.
            homeWith =
              settings:
              inputs.home-manager.lib.homeManagerConfiguration {
                inherit pkgs;
                modules = [
                  (import ../../../modules/homeManager/topside { })
                  {
                    home.username = "alice";
                    home.homeDirectory = "/home/alice";
                    home.stateVersion = "25.05";
                    programs.topside = {
                      enable = true;
                      package = self.packages.${system}.topside;
                    }
                    // settings;
                  }
                ];
              };
            # One with an updater installed under the name hydra and the
            # shell alias cts, and one with the defaults.
            updater = pkgs.writeShellScriptBin "hydra-updater" "exit 1";
            home = homeWith {
              updaters.hydra = updater;
              shellAlias = "cts";
            };
            defaults = homeWith { };
            written = home.config.xdg.configFile."topside/updaters".text;
            expected = builtins.toJSON { hydra = "${updater}/bin/hydra-updater"; };
          in
          {
            # `checks.treefmt`, from the module: every Nix and Rust file
            # formatted.
            inherit treefmt;
            checks = {
              # Building the package runs `cargo test` in its check
              # phase.
              package = self.packages.${system}.topside;
              # `overlays.default` applied to a plain nixpkgs, the one
              # flake.lock pins, places the package as
              # `pkgs.topside.topside`, the derivation that
              # `packages.<system>.topside` publishes.
              overlay =
                let
                  overlaid = import self.inputs.nixpkgs {
                    inherit system;
                    overlays = [ self.overlays.default ];
                  };
                in
                assert overlaid.topside.topside.drvPath == self.packages.${system}.topside.drvPath;
                pkgs.writeText "overlay" "";
              # The home-manager module writes the updaters file topside
              # reads, installs the package, and adds the shell alias
              # that `shellAlias` names, and no alias by default.
              home-manager-module =
                assert written == expected;
                assert builtins.elem self.packages.${system}.topside home.config.home.packages;
                assert home.config.home.shellAliases.cts == "topside";
                assert defaults.config.home.shellAliases == { };
                pkgs.writeText "home-manager-module" written;
              # No Nix file refers to the source tree through `self`, as
              # `self.outPath` or `self + "/..."`.
              self-out-path =
                pkgs.runCommand "self-out-path"
                  {
                    nativeBuildInputs = [ pkgs.nix ];
                  }
                  ''
                    export HOME="$(realpath .)"
                    export NIX_REMOTE="local?root=$HOME/nix-root"
                    bash ${../../../tests/self-out-path.sh} ${../../../.}
                    touch $out
                  '';
            };
          };
      };
  };

}
