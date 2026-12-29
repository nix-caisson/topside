# SPDX-License-Identifier: MIT
#
# `dependency list`: the pinned dependencies and the root of the lib
# manifest the manifest at the attribute path composes under. The lib
# manifest is the first lib of the manifest's chain (`libOf`): for the
# caisson top it is the head of its ancestors, which is also the first of its
# inputs.
p:
with p;
let
  l = libOf manifest;
in
{
  manifest = manifestPathOf manifest;
  name = l.name or null;
  # The root as mkLib records it, with `path`, the location of the tree,
  # as a string or null, and `storePath`, the store path in `outPath`.
  # `toJSON` prints a set that holds `outPath` as that path alone, so
  # the store path goes under another name.
  root =
    if builtins.isAttrs (l.root or null) then
      builtins.mapAttrs (_: plainOf 1) (
        builtins.removeAttrs l.root [
          "outPath"
          "path"
        ]
      )
      // {
        path = if (l.root.path or null) == null then null else toString l.root.path;
        storePath = toString (l.root.outPath or "");
      }
    else
      null;
  dependencies = builtins.mapAttrs (_: dependency: {
    pin = plainOf 3 (dependency.pin or { });
    upgrade = plainOf 3 (dependency.upgrade or null);
  }) (l.dependencies or { });
}
