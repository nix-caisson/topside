# SPDX-License-Identifier: MIT
#
# `namespace show`: the names of `lib.caisson` and `lib.caisson-core` in the
# lib the manifest at the attribute path runs on, as its record holds
# them. A manifest that records no namespaces is refused.
p: with p; {
  manifest = manifestPathOf manifest;
  namespaces =
    manifest.namespaces
      or (throw "topside: the manifest at `${args.manifestPathText}` (${manifest.type or "no type"}) records no namespaces; module configurations, package sets, and the lib record them");
}
