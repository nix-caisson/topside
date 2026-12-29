# SPDX-License-Identifier: MIT
#
# `value show`: a path under the `value` of the manifest at the attribute
# path, returned as it is, for `nix eval --json` to print.
p:
with p;
lookup "unknown path `${args.pathText}`" "`value`" (manifest.value
  or (throw "topside: `${args.manifestPathText}` has no value")
) args.path
