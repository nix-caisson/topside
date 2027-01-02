# SPDX-License-Identifier: MIT
#
# The manifest of a top configuration, written by hand, whose child
# configurations throw when they are evaluated. Its record holds the
# declarations of its children (`childDeclarations`): a structural
# configuration with tags, a structural configuration with none, a
# NixOS configuration evaluated per system with its tags by system, a
# deferred configuration, which has no declaration, and a configuration
# evaluated per system whose manifest records no declaration.
# tests/golden.sh reads it with `--file` for `tag list`, which reads
# the declarations alone, so no child is evaluated.
let
  declaration = type: name: tags: {
    inherit type name tags;
    system = null;
    args = { };
  };
in
{
  _type = "caisson-manifest";
  type = "structural";
  name = "tags";
  parent = null;
  ancestors = [ ];
  nearest = { };
  inputs = [ ];
  childless = false;
  children = throw "tests/tags.nix: a child configuration was evaluated";
  childDeclarations = {
    structural = {
      web = declaration "structural" "web" [
        "public"
        "web"
      ];
      spare = declaration "structural" "spare" [ ];
    };
    nixos = {
      laptop = {
        aarch64-linux = declaration "nixos" "laptop" [ "portable" ];
        x86_64-linux = declaration "nixos" "laptop" [
          "office"
          "portable"
        ];
      };
      installer = null;
      builder.x86_64-linux = null;
    };
  };
}
