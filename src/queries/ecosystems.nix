# SPDX-License-Identifier: MIT
#
# `ecosystem list`: where each part of the stack of the manifest at the
# attribute path came from, with the pin of each source from the lib
# manifest.
p: with p; {
  manifest = manifestPathOf manifest;
  ecosystems = builtins.mapAttrs (
    _: e:
    plainOf 2 (builtins.removeAttrs e [ "libraries" ])
    // (if e ? libraries then { inherit (e) libraries; } else { })
  ) (manifest.ecosystems or { });
  pins = builtins.mapAttrs (_: source: {
    rev = plainOf 0 ((source.pin or { }).rev or null);
    url = plainOf 0 ((source.pin or { }).url or null);
    overridden = plainOf 0 ((source.pin or { }).overridden or false);
  }) ((libOf manifest).dependencies or { });
}
