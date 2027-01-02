# SPDX-License-Identifier: MIT
#
# `manifest show`: every field of the manifest at the attribute path,
# each cut to a short account. A field holding manifests gives their
# attribute paths, which the text output prints as short names. A
# function prints as `«lambda»`, and the fields another command prints
# in full print as their names or counts.
p:
with p;
let
  m = manifest;
  manifestPaths = map manifestPathOf;
  namesOf = v: if builtins.isAttrs v then builtins.attrNames v else builtins.typeOf v;
  ownPath = namePathOf m;
  ownType = m.type or "lib";
  ancestorKeys = map (a: {
    type = a.type or "lib";
    path = namePathOf a;
  }) (m.ancestors or [ ]);
  special = {
    parent = v: if v == null then null else manifestPathOf v;
    ancestors = manifestPaths;
    nearest = builtins.mapAttrs (_: manifestPathOf);
    inputs = map (i: {
      manifest = manifestPathOf i;
      childless = i.childless or null;
    });
    childlessManifest = v: {
      manifest = manifestPathOf v;
      childless = v.childless or null;
    };
    children = builtins.mapAttrs (_: builtins.mapAttrs (_: manifestPathOf));
    exports = v: map (published: published.path) (configurationsFirst (publishedOf isManifest v));
    exportRecord =
      v:
      map (entry: {
        inherit (entry) path from;
        derivedFrom = entry.derivedFrom or null;
      }) (exportEntriesOf v);
    # The checks by system, counted: `check list` lists them.
    checkRecord = builtins.mapAttrs (_: namesOf);
    root =
      v:
      if builtins.isAttrs v then
        builtins.mapAttrs (_: plainOf 1) (builtins.removeAttrs v [ "outPath" ])
        // {
          # Not `outPath`, which `toJSON` would print in place of the set.
          path = toString (v.outPath or "");
        }
      else
        plainOf 1 v;
    dependencies = builtins.mapAttrs (
      _: source: {
        overridden = plainOf 0 ((source.pin or { }).overridden or false);
      }
    );
    projects = namesOf;
    ecosystems = builtins.mapAttrs (_: e: { inherit (e) from source; });
    libOverlays = namesOf;
    pkgOverlays = v: if builtins.isList v then v else namesOf v;
    modules = builtins.mapAttrs (_: namesOf);
    configs = builtins.mapAttrs (_: namesOf);
    pkgSets = namesOf;
    pkgSet = v: v;
    moduleImports = v: { inherit (v) act selected; };
    defaultModuleImports = builtins.mapAttrs (_: builtins.length);
    namespaces = v: {
      caisson = builtins.length (builtins.attrNames (v.caisson or { }));
      caisson-core = builtins.length (v.caisson-core or [ ]);
    };
    entries = v: v;
    systems = v: v;
    # The events of the configuration, those it inherits, and those the
    # configurations nested in it add, which end the history.
    history =
      events:
      let
        total = builtins.length events;
        own = builtins.length (
          builtins.filter (e: (e.manifest or [ ]) == ownPath && (e.type or null) == ownType) events
        );
        inherited = builtins.length (
          builtins.filter (
            e:
            builtins.elem {
              type = e.type or null;
              path = e.manifest or [ ];
            } ancestorKeys
          ) events
        );
      in
      {
        inherit total own inherited;
        nested = total - own - inherited;
      };
    value = summaryOf;
    outputs = namesOf;
    # The args the configuration takes, by name path, each with whether a
    # tool may cache it.
    argsNeeded =
      v:
      map (path: {
        inherit path;
        cacheable = (builtins.foldl' (n: name: n.${name}) v path).cacheable or false;
      }) (argPathsOf (_: true) v);
    # Where each arg the configuration takes came from. The record holds
    # no value of an arg.
    argsSource =
      v:
      map (path: {
        inherit path;
        source = v path;
      }) (argPathsOf (_: true) (m.argsNeeded or { }));
  };
in
{
  manifest = manifestPathOf m;
  # Every manifest carries `argsNeeded`, empty for a configuration that
  # takes no args, so the record shows it only where it lists some.
  fields =
    builtins.mapAttrs
      (name: v: {
        special = special ? ${name};
        summary = (special.${name} or summaryOf) v;
      })
      (
        builtins.removeAttrs m (
          [ "_type" ] ++ (if (m.argsNeeded or { }) == { } then [ "argsNeeded" ] else [ ])
        )
      );
}
