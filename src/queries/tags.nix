# SPDX-License-Identifier: MIT
#
# `tag list`: the tags of each child configuration of the manifest that
# the attribute path names, by integration and then name, taken from the
# declarations the manifest records as `childDeclarations`. Forcing a
# declaration evaluates no child. A child evaluated per system has its
# tags by system. A child declared as a deferred configuration, and a
# child whose manifest records no declaration, has `declared = false`,
# and a system with no declaration has null tags. For a path that names
# a system, the declarations are those of the configuration the system
# stands under, for that system.
p:
with p;
let
  entryOf =
    declaration:
    if declaration == null then
      { declared = false; }
    else if declaration ? tags then
      { inherit (declaration) tags; }
    else
      {
        systems = builtins.mapAttrs (
          _: evaluation: if evaluation == null then null else evaluation.tags
        ) declaration;
      };
  # A system holds no declarations: its children are declared by the
  # configuration it stands under, by system.
  declarations =
    if (manifest.type or null) == "system" then
      builtins.mapAttrs (
        integration:
        builtins.mapAttrs (
          name: _:
          let
            declared = manifest.directParent.childDeclarations.${integration}.${name} or null;
          in
          if declared == null || declared ? tags then declared else declared.${manifest.system} or null
        )
      ) (manifest.children or { })
    else
      manifest.childDeclarations or { };
in
{
  manifest = manifestPathOf manifest;
  children = builtins.mapAttrs (_: builtins.mapAttrs (_: entryOf)) declarations;
}
