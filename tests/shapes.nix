# SPDX-License-Identifier: MIT
#
# The manifest of a caisson top, written by hand, for the shapes an export record takes.
# An output holds a single value (`colmenaHive`), values by name
# (`nixosConfigurations.<name>`), values by system and name
# (`packages.<system>.<name>`), or a single value by system
# (`legacyPackages.<system>`). It also holds an option tree with
# declarations that throw, and the names of `lib.caisson` and
# `lib.caisson-core`. tests/golden.sh reads it with `--file`, so it
# needs no inputs.
let
  segment = type: name: { inherit type name; };
  entry = namePath: {
    from = { inherit namePath; };
    notes = [ "named from the configuration it came from" ];
    code = [ ];
  };
  leaf = type: name: {
    _type = "caisson-manifest";
    inherit type name;
    children = { };
  };
in
{
  _type = "caisson-manifest";
  type = "structural";
  name = "shapes";
  parent = null;
  ancestors = [ ];
  nearest = { };
  inputs = [ ];
  childless = false;
  children = { };
  # The names of `lib.caisson` and `lib.caisson-core`: namespaces with
  # their names, a namespace with none, and values that are not
  # attribute sets, which caisson records as null.
  namespaces = {
    caisson = {
      caisson-colmena = [
        "hiveOf"
        "mkConfiguration"
      ];
      evalDataDirs = [ ];
      nixos = [
        "mkConfiguration"
        "mkModule"
        "types"
      ];
      conventions = null;
      elide = null;
    };
    caisson-core = [
      "attrsets"
      "compose"
      "lists"
    ];
  };
  exportRecord = {
    colmenaHive = entry [ (segment "caisson-colmena" "default") ];
    nixosConfigurations.laptop = entry [ (segment "nixos" "laptop") ];
    packages.x86_64-linux.tool = entry [
      (segment "system" "x86_64-linux")
      (segment "flake-parts" "tool")
    ];
    legacyPackages.x86_64-linux = entry [
      (segment "system" "x86_64-linux")
      (segment "nixpkgs" "default")
    ];
  };
  # An option tree in which a module made a malformed declaration: the
  # names `_type` and `contents` throw when they are read, as they do
  # when a module declares `options` as an override. The options beside
  # them are still listed.
  value.options = {
    _type = throw "An option declaration for `_type' has type `string' rather than an attribute set.";
    contents = throw "An option declaration for `contents' is malformed.";
    services.good.enable = {
      _type = "option";
      loc = [
        "services"
        "good"
        "enable"
      ];
      type = {
        description = "boolean";
        getSubOptions = _: { };
      };
      description = "Whether to enable the good service.";
      declarationPositions = [ ];
    };
  };
  exports = {
    colmenaHive = leaf "caisson-colmena" "default";
    nixosConfigurations.laptop = leaf "nixos" "laptop";
    packages.x86_64-linux.tool = leaf "flake-parts" "tool";
    legacyPackages.x86_64-linux = leaf "nixpkgs" "default";
  };
}
