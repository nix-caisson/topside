# SPDX-License-Identifier: MIT
#
# `selection show`: the applied selections of the manifest at the attribute
# path, the default selections it gets per class with the level and
# file that added each, and what the configuration adds to the defaults
# of its descendants. A file keeps the `project` caisson records beside
# it, and has no `project` where caisson records none.
p:
with p;
let
  fileOf =
    entry:
    {
      file = entry.file or null;
    }
    // (if entry ? project then { inherit (entry) project; } else { });
in
{
  manifest = manifestPathOf manifest;
  moduleImports = manifest.moduleImports or null;
  libOverlayImports = plainOf 4 (manifest.libOverlayImports or null);
  defaultModuleImports = builtins.mapAttrs (
    _:
    map (
      entry:
      {
        level = entry.level or null;
      }
      // fileOf entry
    )
  ) (manifest.defaultModuleImports or { });
  addedForChildren = builtins.mapAttrs (_: map fileOf) (
    (manifest.forChildren or { }).extraDefaultModuleImports or { }
  );
}
