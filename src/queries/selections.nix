# SPDX-License-Identifier: MIT
#
# `selections`: the applied selections of the manifest at the attribute
# path, the default selections it gets per class with the level and
# file that added each, and what the manifest adds to the defaults of
# the configurations declared inside it.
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
