# SPDX-License-Identifier: MIT
#
# The home-manager module of topside installs the tool and writes the
# updaters file, $XDG_CONFIG_HOME/topside/updaters, from
# `programs.topside.updaters`. The file is a JSON object from each
# updater name to the main program of its package, which `topside
# dependency upgrade` resolves a name against before the updaters it ships. When
# `programs.topside.shellAlias` names an alias, the module adds it to
# `home.shellAliases` as a short name for `topside`.
{ ... }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.topside;
in
{
  options.programs.topside = {
    enable = lib.mkEnableOption "topside, which inspects a top configuration and moves its pinned dependencies";

    package = lib.mkPackageOption pkgs "topside" { };

    updaters = lib.mkOption {
      type = lib.types.attrsOf lib.types.package;
      default = { };
      example = lib.literalExpression "{ hydra = pkgs.callPackage ./hydra-updater { }; }";
      description = ''
        The updaters `topside dependency upgrade` runs by name, each a package
        whose main program follows the updater contract: it reads a JSON
        request on standard input and writes the ref and revision it
        chose as JSON. A name here replaces an updater topside ships
        under the same name. The map is written to
        {file}`$XDG_CONFIG_HOME/topside/updaters`.
      '';
    };

    shellAlias = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "cts";
      description = ''
        A shell alias for `topside` in interactive shells, added to
        {option}`home.shellAliases`. Null adds no alias. The alias
        `"ts"` shadows the `ts` command of moreutils in interactive
        shells.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = !(cfg.updaters ? native);
        message = "programs.topside.updaters.native cannot be set: native names the pin system's updater, which runs no program.";
      }
    ];
    home.packages = [ cfg.package ];
    xdg.configFile."topside/updaters".text = builtins.toJSON (
      builtins.mapAttrs (_: lib.getExe) cfg.updaters
    );
    home.shellAliases = lib.mkIf (cfg.shellAlias != null) {
      ${cfg.shellAlias} = "topside";
    };
  };
}
