# SPDX-License-Identifier: MIT
#
# `tag list`: the tags of each child configuration of the manifest that
# the attribute path names, by integration and then name, taken from the
# declarations the manifest records as `childDeclarations`. Forcing a
# declaration evaluates no child. A child evaluated per system has its
# tags by system. A child whose manifest records no declaration, such
# as a deferred child, has `declared = false`, and a system with no
# declaration has null tags.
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
in
{
  manifest = manifestPathOf manifest;
  children = builtins.mapAttrs (_: builtins.mapAttrs (_: entryOf)) (
    manifest.childDeclarations or { }
  );
}
