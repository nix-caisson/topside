# SPDX-License-Identifier: MIT
#
# `pkgset list`: the package configs visible at the manifest at the attribute
# path, with their systems and overlays, and the package config the
# manifest runs on (`pkgSet`).
p: with p; {
  manifest = manifestPathOf manifest;
  pkgSet = manifest.pkgSet or null;
  pkgSets = builtins.mapAttrs (
    _: config:
    if isManifest config then
      {
        manifest = manifestPathOf config;
        systems = config.systems or [ ];
        overlays = plainOf 2 (config.pkgOverlays or [ ]);
      }
    else
      {
        manifest = null;
        systems = [ ];
        overlays = [ ];
      }
  ) (manifest.pkgSets or { });
}
