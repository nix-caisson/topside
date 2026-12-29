# SPDX-License-Identifier: MIT
#
# `selection show`: the applied selections of the manifest at the attribute
# path, the default selections it gets per class with the level and
# file that added each, and what the configuration adds to the defaults
# of its descendants.
p: with p; {
  manifest = manifestPathOf manifest;
  moduleImports = manifest.moduleImports or null;
  libOverlayImports = plainOf 4 (manifest.libOverlayImports or null);
  defaultModuleImports = builtins.mapAttrs (
    _:
    map (entry: {
      level = entry.level or null;
      file = entry.file or null;
    })
  ) (manifest.defaultModuleImports or { });
  addedForChildren = builtins.mapAttrs (
    _:
    map (entry: {
      file = entry.file or null;
    })
  ) ((manifest.forChildren or { }).extraDefaultModuleImports or { });
}
