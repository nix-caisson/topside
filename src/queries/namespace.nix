# SPDX-License-Identifier: MIT
#
# `namespace show`: the names of `lib.caisson` and `lib.caisson-core` in the
# lib the manifest at the attribute path runs on, as its record holds
# them.
p: with p; {
  manifest = manifestPathOf manifest;
  namespaces = manifest.namespaces or null;
}
