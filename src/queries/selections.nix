# SPDX-License-Identifier: MIT
#
# `selection show`: the applied selections of the manifest at the attribute
# path, the default selections it gets per class with the level, the
# file, and the `nearest` and `direct` flags of each, and what the configuration adds to the defaults
# of its descendants, through `caisson.forChildren`,
# `caisson.forNearestChildren`, and `caisson.forDirectChildren`. A file keeps the `project` caisson records beside
# it, and has no `project` where caisson records none. For a refused
# configuration it fails with the refusal (`unlessRefused`).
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
  # through `caisson.<option>.extraDefaultModuleImports`.
  addedThrough =
    option:
    builtins.mapAttrs (_: map fileOf) ((manifest.${option} or { }).extraDefaultModuleImports or { });
in
unlessRefused manifest {
  manifest = manifestPathOf manifest;
  moduleImports = manifest.moduleImports or null;
  libOverlayImports = plainOf 4 (manifest.libOverlayImports or null);
  defaultModuleImports = builtins.mapAttrs (
    _:
    map (
      entry:
      {
        level = entry.level or null;
        nearest = entry.nearest or false;
        direct = entry.direct or false;
      }
      // fileOf entry
    )
  ) (manifest.defaultModuleImports or { });
  addedForChildren = addedThrough "forChildren";
  addedForNearestChildren = addedThrough "forNearestChildren";
  addedForDirectChildren = addedThrough "forDirectChildren";
}
