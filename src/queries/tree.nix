# SPDX-License-Identifier: MIT
#
# `configuration tree`: the manifests nested in the manifest at the attribute path, by
# integration and then name, each with its type, name, and system, the
# package configs beside the top configuration, and the export record of the
# top configuration, which gives the output name each configuration is
# published under. Only names and the plain fields of each child are forced.
#
# A deferred configuration is a node with `deferred` set, what topside
# needs of it (`entryInfo`), and no children: topside finalizes
# it in a separate evaluation. A manifest whose listing throws, as a
# manifest that needs an arg topside lacks does, is a node with `stopped` set and
# no children, so only that branch stops. Its type and name are taken
# from its attribute path. A manifest that records a refusal
# (`refusal`) is a node with `stopped` set, its type, name, and
# system, and no children.
p:
with p;
let
  nodeOf =
    path: m:
    let
      deferred = builtins.tryEval (isDeferred m);
      listing = builtins.tryEval (
        let
          l = listingOf m;
        in
        builtins.deepSeq l l
      );
      refusal = builtins.tryEval (m.refusal or null);
      fromPath =
        n: if builtins.length path >= n then builtins.elemAt path (builtins.length path - n) else null;
    in
    if deferred.success && deferred.value then
      {
        inherit path;
        type = m.type or null;
        name = m.name or null;
        system = null;
        children = [ ];
        deferred = entryInfo path m;
      }
    else if deferred.success && listing.success && refusal.success && refusal.value != null then
      {
        inherit path;
        inherit (listing.value) type name system;
        children = [ ];
        stopped = true;
      }
    else if deferred.success && listing.success then
      {
        inherit path;
        inherit (listing.value) type name system;
        children = childrenOf path m;
      }
    else
      {
        inherit path;
        type = fromPath 2;
        name = fromPath 1;
        system = null;
        children = [ ];
        stopped = true;
      };
  childrenOf =
    path: m:
    builtins.concatMap (
      integration:
      map (
        name:
        nodeOf (
          path
          ++ [
            "children"
            integration
            name
          ]
        ) m.children.${integration}.${name}
      ) (builtins.attrNames m.children.${integration})
    ) (builtins.attrNames (m.children or { }));
in
{
  manifest = manifestPathOf manifest;
  # The manifest at the attribute path is no branch: when its listing
  # throws, or it records a refusal, the error is the error of the
  # evaluation. Its nodes carry
  # manifest paths, also when the attribute path starts with a
  # published name, so the published names and `--paths` use them.
  # A root that is a deferred configuration, whose walk has finalized
  # it, carries `deferred` as a deferred child does.
  root =
    let
      at = manifestPathOf manifest;
      node = nodeOf (if at.kind == "path" then at.path else args.manifestPath) manifest;
      deferred = if args.manifestPath == [ ] then null else deferredOnPath top args.manifestPath;
      endsAtDeferred = at.kind == "path" && deferred != null && deferred.path == at.path;
      settled =
        if node.stopped or false then
          builtins.deepSeq (listingOf manifest) (unlessRefused manifest node)
        else
          node;
    in
    if endsAtDeferred then settled // { inherit deferred; } else settled;
  pkgSets =
    if args.manifestPath == [ ] then
      builtins.mapAttrs (name: config: {
        systems = config.systems or [ ];
        sets = builtins.attrNames ((config.children or { }).nixpkgs or { });
      }) (manifest.pkgSets or { })
    else
      { };
  exportRecord = map (entry: {
    inherit (entry) path from;
    derivedFrom = entry.derivedFrom or null;
  }) (exportEntriesOf (top.exportRecord or { }));
}
