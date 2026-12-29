# SPDX-License-Identifier: MIT
#
# `ecosystem list`: where each part of the stack of the manifest at the
# attribute path came from, with the pin of each source from the lib
# manifest.
p: with p; {
  manifest = manifestPathOf manifest;
  ecosystems = builtins.mapAttrs (_: plainOf 2) (manifest.ecosystems or { });
  pins = builtins.mapAttrs (_: source: {
    rev = (source.pin or { }).rev or null;
    url = (source.pin or { }).url or null;
    overridden = (source.pin or { }).overridden or false;
  }) ((libOf manifest).dependencies or { });
}
