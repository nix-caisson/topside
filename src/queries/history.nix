# SPDX-License-Identifier: MIT
#
# `history show`: the events of the history of the manifest at the attribute
# path as plain data, with the name path and type of the manifest and
# of each of its ancestors, from which topside cuts the blocks it prints.
# For a refused configuration it fails with the refusal (`unlessRefused`).
p:
with p;
let
  keyOf = m: {
    manifest = manifestPathOf m;
    type = m.type or "lib";
    namePath = namePathOf m;
  };
in
unlessRefused manifest {
  self = keyOf manifest;
  ancestors = map keyOf (manifest.ancestors or [ ]);
  events = map eventOf (manifest.history or [ ]);
}
