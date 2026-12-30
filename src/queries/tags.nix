# SPDX-License-Identifier: MIT
#
# `tag list`: the tags of each child configuration of the manifest at the
# attribute path, by integration and then name, read from the
# declarations the manifest records as `childDeclarations`. Reading a
# declaration evaluates no child. A child evaluated per system has its
# tags by system. A deferred child, which has no declaration, is
# `deferred`.
p:
with p;
let
  entryOf =
    declaration:
    if declaration == null then
      { deferred = true; }
    else if declaration ? tags then
      { inherit (declaration) tags; }
    else
      {
        systems = builtins.mapAttrs (
          _: evaluation: if evaluation == null then [ ] else evaluation.tags
        ) declaration;
      };
in
{
  manifest = manifestPathOf manifest;
  children = builtins.mapAttrs (_: builtins.mapAttrs (_: entryOf)) (
    manifest.childDeclarations or { }
  );
}
