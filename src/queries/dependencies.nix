# SPDX-License-Identifier: MIT
#
# `dependencies`: the pinned dependencies and the root of the lib
# manifest the manifest at the attribute path composes under. The lib
# manifest is the first lib of the chain of the manifest (`libOf`): for the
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
  root =
    if builtins.isAttrs (l.root or null) then
      builtins.mapAttrs (_: plainOf 1) (builtins.removeAttrs l.root [ "outPath" ])
      // {
        # Not `outPath`, which `toJSON` would print in place of the set.
        path = toString (l.root.outPath or "");
      }
    else
      null;
  dependencies = builtins.mapAttrs (_: dependency: {
    pin = plainOf 3 (dependency.pin or { });
    upgrade = plainOf 3 (dependency.upgrade or null);
  }) (l.dependencies or { });
}
