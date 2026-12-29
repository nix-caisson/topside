# SPDX-License-Identifier: MIT
#
# `ancestor list`: the chain from the root down to the parent, and the
# nearest ancestor of each integration, as the record holds them.
p: with p; {
  manifest = manifestPathOf manifest;
  ancestors = map manifestPathOf (manifest.ancestors or [ ]);
  nearest = builtins.mapAttrs (_: manifestPathOf) (manifest.nearest or { });
}
