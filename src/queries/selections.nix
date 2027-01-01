# SPDX-License-Identifier: MIT
#
# `selection show`: the applied selections of the manifest at the attribute
# path, the default selections it gets per class with the level and
# file that added each, and what the configuration adds to the defaults
# of its descendants, through `caisson.forChildren`,
# `caisson.forNearestChildren`, and `caisson.forDirectChildren`. A file keeps the `project` caisson records beside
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
  # What the configuration adds, by class, to the default selections
  # that `caisson.<option>.extraDefaultModuleImports` reaches.
  addedThrough =
    option:
    builtins.mapAttrs (_: map fileOf) ((manifest.${option} or { }).extraDefaultModuleImports or { });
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
  addedForChildren = addedThrough "forChildren";
  addedForNearestChildren = addedThrough "forNearestChildren";
  addedForDirectChildren = addedThrough "forDirectChildren";
}
