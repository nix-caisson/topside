# SPDX-License-Identifier: MIT
#
# The bindings every topside query starts from. topside applies this
# file's function to the command's arguments and evaluates the body of
# the command's query
# with the result in scope:
#
#   root: let args = { … }; in with (<this file> args); let … in <body>
#
# `root` is what `nix eval` evaluated: the `caisson.manifest` output of a
# flake, or the value of a file. Everything here is builtins only, since
# the only libraries are those of the flake or file topside evaluates,
# and every binding forces only what the query's body uses of it.
args: rec {

  isManifest = v: builtins.isAttrs v && (v._type or null) == "caisson-manifest";

  # What a top configuration publishes, as a list of `{ path; value; }`, where `path`
  # is the flake output attribute path a value is published under. An
  # output holds a single value (`colmenaHive`), values by name
  # (`nixosConfigurations.<name>`), values by system and name
  # (`packages.<system>.<name>`), or a single value by system, so the
  # walk descends until `isLeaf` holds rather than to a fixed depth.
  publishedOf =
    isLeaf: record:
    let
      walk =
        path: v:
        if isLeaf v then
          [
            {
              inherit path;
              value = v;
            }
          ]
        else if builtins.isAttrs v then
          builtins.concatMap (name: walk (path ++ [ name ]) v.${name}) (builtins.attrNames v)
        else
          [ ];
    in
    walk [ ] record;

  # An entry of an export record: what caisson recorded when it
  # published a value under an output name, with the name path of the
  # configuration the value came from.
  isExportEntry = v: builtins.isAttrs v && builtins.isAttrs (v.from or null) && v.from ? namePath;

  # The `{ path; … }` items of `publishedOf` with those under
  # `configurations` first. caisson publishes each configuration it
  # exports under `configurations.<integration>.<name>`, and derives
  # the outputs that upstream tools use (`nixosConfigurations.<name>`)
  # from it, so a configuration is found by its name there before any
  # derived name.
  configurationsFirst =
    items:
    let
      inConfigurations = item: item.path != [ ] && builtins.head item.path == "configurations";
    in
    builtins.filter inConfigurations items ++ builtins.filter (item: !(inConfigurations item)) items;

  # The entries of an export record, each with its `path`, those under
  # `configurations` first. The entry of a derived output names its
  # value in `configurations` as `derivedFrom`.
  exportEntriesOf =
    record:
    configurationsFirst (
      map (published: published.value // { inherit (published) path; }) (publishedOf isExportEntry record)
    );

  # Whether a value is a lib that caisson composed: it holds the phase
  # manifests under `lib.caisson`.
  isLib = v: builtins.isAttrs v && builtins.isAttrs (v.caisson or null) && v.caisson ? libManifest;

  # The last phase manifest a lib filled in, taken from `lib.caisson`:
  # `libManifest`, then `pkgsManifest`, then `evalManifest`.
  phaseManifest =
    namespace:
    let
      filled = builtins.filter (m: m != null) [
        (namespace.libManifest or null)
        (namespace.pkgsManifest or null)
        (namespace.evalManifest or null)
      ];
    in
    if filled == [ ] then
      throw "topside: the lib holds no phase manifest"
    else
      builtins.elemAt filled (builtins.length filled - 1);

  # The manifest a value carries, as `manifestOf` finds it: the value
  # itself, `caisson.manifest`, `config.caisson.manifest`, or the phase
  # manifests of a lib or of a package set's `lib`.
  locate =
    v:
    if isManifest v then
      v
    else if builtins.isAttrs v && isManifest ((v.caisson or { }).manifest or null) then
      v.caisson.manifest
    else if builtins.isAttrs v && isManifest (((v.config or { }).caisson or { }).manifest or null) then
      v.config.caisson.manifest
    else if isLib v then
      phaseManifest v.caisson
    else if builtins.isAttrs v && isLib (v.lib or null) then
      phaseManifest v.lib.caisson
    else
      throw "topside: the value holds no caisson manifest: it is not a manifest, `caisson.manifest`, `config.caisson.manifest`, a library that caisson composed, or a package set whose `lib` is one";

  # A deferred configuration as its parent holds it under `children`:
  # the entry that `deferChild` of caisson-core makes, with `finalize`.
  isDeferred = v: builtins.isAttrs v && (v._type or null) == "caisson-deferred";

  # An arg a deferred configuration takes, a leaf of `argsNeeded`.
  isArg = v: builtins.isAttrs v && (v._type or null) == "caisson-arg";

  # The args topside has for each deferred configuration, by the JSON of
  # its attribute path. `args` merges the args topside cached and those
  # its discovery program printed, which win. `sources` has the shape of
  # `args`, with the sentence saying where a value came from in place of
  # each value.
  deferredArgs = if (args.deferredJson or "") == "" then { } else builtins.fromJSON args.deferredJson;

  # The sentences of `sources` at a place and under it, without repeats.
  sentencesOf =
    sources:
    if builtins.isString sources then
      [ sources ]
    else if builtins.isAttrs sources then
      builtins.foldl' (
        kept: sentence: if builtins.elem sentence kept then kept else kept ++ [ sentence ]
      ) [ ] (builtins.concatMap (name: sentencesOf sources.${name}) (builtins.attrNames sources))
    else
      [ ];

  # The `argsSource` of a deferred configuration topside finalizes: for
  # the path of an arg, the sentence `sources` holds for it. An arg
  # whose value merges values from more than one source gets each of
  # their sentences.
  argsSourceOf =
    sources: path:
    let
      here = builtins.foldl' (
        s: name: if builtins.isAttrs s && s ? ${name} then s.${name} else null
      ) sources path;
      sentences = sentencesOf here;
    in
    if sentences == [ ] then "not given by topside" else builtins.concatStringsSep "; " sentences;

  # What topside calls `finalize` with for the deferred entry at `path`.
  finalizeArgsAt =
    path:
    let
      known =
        deferredArgs.${builtins.toJSON path} or {
          args = { };
          sources = { };
        };
    in
    {
      inherit (known) args;
      argsSource = argsSourceOf known.sources;
    };

  # The name paths of the args of an `argsNeeded` that `keep` holds
  # for. A subtree that throws, such as one whose names depend on an arg
  # topside lacks, is left out.
  argPathsOf =
    keep: needed:
    let
      walk =
        path: v:
        let
          paths =
            if isArg v then
              (if keep v then [ path ] else [ ])
            else if builtins.isAttrs v then
              builtins.concatMap (name: walk (path ++ [ name ]) v.${name}) (builtins.attrNames v)
            else
              [ ];
          tried = builtins.tryEval (builtins.deepSeq paths paths);
        in
        if tried.success then tried.value else [ ];
    in
    walk [ ] needed;

  # A deferred entry is finalized when the walk goes through it or ends
  # at it, with the args topside has for it, so the walk always stands
  # on a manifest. A walk with `stop` set stops at the entry instead, so
  # topside gets the entry it needs args for before it
  # finalizes anything.
  resolve =
    stop: state:
    if state.stopped then
      state
    else if isDeferred state.value then
      if stop then
        state // { stopped = true; }
      else
        state // { value = state.value.finalize (finalizeArgsAt state.path); }
    else
      state;

  # A step of a walk, the attribute `segment` of the value it stands
  # on.
  stepInto =
    stop: what: start: state: segment:
    let
      here = resolve stop state;
    in
    if here.stopped then
      here
    else if builtins.isAttrs here.value && here.value ? ${segment} then
      {
        value = here.value.${segment};
        path = here.path ++ [ segment ];
        stopped = false;
      }
    else
      let
        shown = if here.path == [ ] then start else "`" + attrPathText here.path + "`";
        type = builtins.typeOf here.value;
      in
      if builtins.isAttrs here.value then
        throw "topside: ${what}: ${shown} has no attribute `${escapeName segment}`"
      else
        throw "topside: ${what}: ${shown} is ${
          if type == "null" then "null" else (if type == "int" then "an " else "a ") + type
        }, not an attribute set, so it has no attribute `${escapeName segment}`";

  # The walk from a state along attribute path segments.
  walkFrom =
    stop: what: start: state: segments:
    builtins.foldl' (stepInto stop what start) state segments;

  topState = top: {
    value = top;
    path = [ ];
    stopped = false;
  };

  # The value at an attribute path, with an error that says what was
  # not found (`what`) and where its lookup started (`start`). A
  # deferred configuration on the way, or at the end, is finalized.
  lookup =
    what: start: m: segments:
    (resolve false (walkFrom false what start (topState m) segments)).value;

  # The child named `name` of a manifest, of any integration, or
  # evaluated for a system under it: the segments that reach it.
  childSegmentsOf =
    m: name:
    let
      children = m.children or { };
      direct = builtins.concatMap (
        integration:
        if integration != "system" && (children.${integration} or { }) ? ${name} then
          [
            [
              "children"
              integration
              name
            ]
          ]
        else
          [ ]
      ) (builtins.attrNames children);
      bySystem = builtins.concatMap (
        system:
        map (
          segments:
          [
            "children"
            "system"
            system
          ]
          ++ segments
        ) (childSegmentsOf children.system.${system} name)
      ) (builtins.attrNames (children.system or { }));
    in
    direct ++ bySystem;

  # A path is resolved under the manifest of the top configuration. A path whose
  # first name is no field of that manifest is a name the top configuration
  # publishes, such as the `nixosConfigurations.laptop` that
  # `configuration tree` prints. Its entry in the export record of the top configuration names the configuration it came from by a name
  # path, and each `{ type; name; }` of that name path is
  # `children.<type>.<name>` in the manifest. The names after a
  # published name are the names of its child configurations, a name per
  # level of nesting. `deployment.web` is the configuration `web` that
  # the configuration published as `deployment` declares.
  at = top: segments: (resolve false (walkTo false top segments)).value;

  # The deferred entry the walk to an attribute path stops at, with
  # what topside needs of it; null when the walk passes none.
  deferredOnPath =
    top: segments:
    let
      state = resolve true (walkTo true top segments);
    in
    if state.stopped then entryInfo state.path state.value else null;

  # What topside needs of the deferred entry at `path`: where it
  # is, and what `args.deferredRead` names. `discovery` finalizes the
  # entry with the args topside has and evaluates the program that the
  # `discoverArgs` of its manifest gives for the system topside runs on,
  # or null. `cacheable` finalizes the entry and lists the args that the
  # `argsNeeded` of its manifest marks cacheable. Evaluating the program's
  # store path instantiates the program and what it is built from, so
  # only `discovery` evaluates it.
  entryInfo =
    path: entry:
    let
      read = args.deferredRead or "entry";
      manifest = entry.finalize (finalizeArgsAt path);
      program = manifest.discoverArgs { inherit (args) system; };
    in
    {
      inherit path;
      pathJson = builtins.toJSON path;
      type = entry.type or null;
      name = entry.name or null;
    }
    // (
      if read == "discovery" then
        {
          discover =
            if program == null then
              null
            else
              {
                drvPath = program.drvPath;
                program = program.meta.mainProgram or program.pname or program.name;
              };
        }
      else
        { }
    )
    // (
      if read == "cacheable" then
        { cacheable = argPathsOf (arg: arg.cacheable or false) (manifest.argsNeeded or { }); }
      else
        { }
    );

  # What `configuration tree` uses of a manifest for the line that lists it: its
  # type, name, and system, and the names of its children by integration.
  listingOf = m: {
    type = m.type or null;
    name = m.name or null;
    system = m.system or null;
    children = builtins.mapAttrs (_: builtins.attrNames) (m.children or { });
  };

  # The walk to an attribute path that `at` resolves.
  walkTo =
    stop: top: segments:
    let
      count = builtins.length segments;
      prefixOf = n: builtins.genList (i: builtins.elemAt segments i) n;
      allEntries = exportEntriesOf (top.exportRecord or { });
      entries = builtins.filter (
        entry:
        let
          n = builtins.length entry.path;
        in
        n <= count && prefixOf n == entry.path
      ) allEntries;
      # For a path that no published name starts: the number of leading
      # segments a published name has in common with the path, the
      # entries whose names share the longest such prefix, and their
      # names as the message lists them, at most `shownCount`.
      commonLength =
        entry:
        let
          bound = if builtins.length entry.path < count then builtins.length entry.path else count;
          go =
            i:
            if i < bound && builtins.elemAt entry.path i == builtins.elemAt segments i then go (i + 1) else i;
        in
        go 0;
      shared = builtins.foldl' (
        best: entry:
        let
          n = commonLength entry;
        in
        if n > best then n else best
      ) 0 allEntries;
      sharing =
        if shared == 0 then [ ] else builtins.filter (entry: commonLength entry == shared) allEntries;
      shownCount = 5;
      sharingNames = map (entry: attrPathText entry.path) sharing;
      shownNames =
        builtins.concatStringsSep ", " (
          builtins.genList (i: builtins.elemAt sharingNames i) (
            if builtins.length sharingNames < shownCount then builtins.length sharingNames else shownCount
          )
        )
        + (if builtins.length sharingNames > shownCount then ", …" else "");
      # The entry with the longest published name the path starts with.
      longest = builtins.foldl' (
        best: entry:
        if best == null || builtins.length entry.path > builtins.length best.path then entry else best
      ) null entries;
      manifestPathOfEntry =
        entry:
        builtins.concatMap (step: [
          "children"
          step.type
          step.name
        ]) entry.from.namePath;
      what = "the configuration published as `${args.manifestPathText}`";
      published = walkFrom stop what (givenText top) (topState top) (manifestPathOfEntry longest);
      rest = builtins.genList (i: builtins.elemAt segments (builtins.length longest.path + i)) (
        count - builtins.length longest.path
      );
      throughChildren = builtins.foldl' (
        state: name:
        let
          here = resolve stop state;
          found = childSegmentsOf here.value name;
        in
        if here.stopped then
          here
        else if !(isManifest here.value) then
          throw "topside: ${what}: `${attrPathText here.path}` is no manifest"
        else if found == [ ] then
          throw "topside: ${what}: `${attrPathText here.path}` holds no configuration named `${escapeName name}`"
        else if builtins.length found > 1 then
          throw "topside: ${what}: more than one configuration nested in `${attrPathText here.path}` is named `${escapeName name}`; give the attribute path of the configuration you mean: ${
            builtins.concatStringsSep ", " (map (s: attrPathText (here.path ++ s)) found)
          }"
        else
          walkFrom stop what (givenText top) here (builtins.head found)
      ) published rest;
    in
    if segments == [ ] || top ? ${builtins.head segments} then
      walkFrom stop "no manifest at the attribute path `${args.manifestPathText}`" (givenText top)
        (topState top)
        segments
    else if longest != null then
      throughChildren
    else if sharing == [ ] then
      throw "topside: no manifest at the attribute path `${args.manifestPathText}`: ${givenText top} has no attribute `${escapeName (builtins.head segments)}`, and it publishes nothing under that name"
    else
      throw "topside: no manifest at the attribute path `${args.manifestPathText}`: ${givenText top} has no attribute `${escapeName (builtins.head segments)}`, and no name it publishes starts the path. The names it publishes under `${attrPathText (prefixOf shared)}` are ${shownNames}.";

  manifestAt =
    m:
    if isManifest m then
      m
    else
      throw "topside: `${args.manifestPathText}` is not a manifest; the attribute path must reach a manifest under the manifest of the top configuration";

  # As `namePathOf` of caisson-core: the `{ type; name; }` of every
  # manifest from under the top configuration down to `manifest`. The top
  # configuration is the first manifest of the chain that is neither a lib nor a system.
  namePathOf =
    manifest:
    let
      chain = (manifest.ancestors or [ ]) ++ [ manifest ];
      isTop =
        member:
        !(builtins.elem (member.type or "lib") [
          "lib"
          "system"
        ]);
    in
    (builtins.foldl'
      (
        acc: member:
        if acc.found then
          acc
          // {
            segments = acc.segments ++ [
              {
                inherit (member) type name;
              }
            ];
          }
        else
          acc // { found = isTop member; }
      )
      {
        found = false;
        segments = [ ];
      }
      chain
    ).segments;

  # Where a manifest stands in its project: `kind` is `lib` for a
  # lib above the top configuration, `system` for a system above a top configuration
  # evaluated per system, `top` for the top configuration, and `path` for a
  # manifest under the top configuration, whose `path` is its attribute path
  # under the manifest of the top configuration. A package
  # config whose parent is a lib sits under `pkgSets`.
  absolutePathOf =
    m:
    let
      chain = (m.ancestors or [ ]) ++ [ m ];
      step =
        acc: member:
        let
          type = member.type or "lib";
        in
        if acc.kind == "top" || acc.kind == "path" then
          {
            kind = "path";
            path = acc.path ++ [
              "children"
              type
              member.name
            ];
          }
        else if type == "lib" then
          {
            kind = "lib";
            path = [ ];
          }
        else if type == "system" then
          {
            kind = "system";
            path = [ member.name ];
          }
        else if type == "nixpkgs" && acc.kind == "lib" then
          {
            kind = "path";
            path = [
              "pkgSets"
              member.name
            ];
          }
        else
          {
            kind = "top";
            path = [ ];
          };
    in
    builtins.foldl' step {
      kind = "lib";
      path = [ ];
    } chain
    // {
      type = m.type or "lib";
    };

  # Where a manifest stands relative to the manifest topside was given
  # (`args.topManifest`), so that topside takes back the path it prints:
  # an ancestor of it is `parent` once per level, the manifest itself is
  # the reference, and a manifest below it is its path below it. A
  # manifest beside it, such as a package config beside a top configuration
  # under their lib, keeps its path from the top configuration, which topside
  # resolves from there. The given manifest has the kind `lib`, `system`,
  # or `top`, by its type, and the empty path, and prints as the
  # reference.
  relativePathOf =
    m:
    let
      given = args.topManifest or null;
      absolute = absolutePathOf m;
      givenAncestors = given.ancestors or [ ];
      depth = builtins.length givenAncestors;
      own = builtins.length (m.ancestors or [ ]);
      ofGiven = absolutePathOf given;
      prefix = builtins.length ofGiven.path;
      same = a: b: a.kind == b.kind && a.path == b.path;
      isAncestor = own < depth && same absolute (absolutePathOf (builtins.elemAt givenAncestors own));
      isGiven = own == depth && same absolute ofGiven;
      isBelow =
        own > depth
        && ofGiven.kind == "path"
        && absolute.kind == "path"
        && builtins.length absolute.path > prefix
        && builtins.genList (i: builtins.elemAt absolute.path i) prefix == ofGiven.path;
    in
    if given == null then
      absolute
    else if isAncestor then
      {
        kind = "path";
        path = builtins.genList (_: "parent") (depth - own);
        inherit (absolute) type;
      }
    else if isGiven then
      {
        kind =
          if absolute.type == "lib" then
            "lib"
          else if absolute.type == "system" then
            "system"
          else
            "top";
        path = [ ];
        inherit (absolute) type;
      }
    else if isBelow then
      absolute
      // {
        path = builtins.genList (i: builtins.elemAt absolute.path (prefix + i)) (
          builtins.length absolute.path - prefix
        );
      }
    else
      absolute;

  # Where a manifest stands relative to the manifest topside was given
  # (`relativePathOf`), with `at`, where it stands in its project
  # (`absolutePathOf`), which names it in short.
  manifestPathOf =
    m:
    relativePathOf m
    // {
      at = {
        inherit (absolutePathOf m) kind path;
      };
    };

  # The manifest topside was given, as the resolution errors name it.
  givenText =
    m:
    let
      at = absolutePathOf m;
    in
    if at.kind == "top" then
      "the manifest of the top configuration"
    else if at.type == "lib" then
      "the lib manifest"
    else
      "the ${m.type} manifest `${toString m.name}`";

  # The lib manifest of a manifest: the first lib of its chain. A
  # manifest whose chain holds no lib, such as one written by hand, gets
  # an empty set, which names no dependencies and no projects.
  libOf =
    m:
    let
      libs = builtins.filter (a: (a.type or "lib") == "lib") ((m.ancestors or [ ]) ++ [ m ]);
    in
    if libs == [ ] then { } else builtins.head libs;

  storeRoot =
    s:
    let
      matched = builtins.match "(${builtins.storeDir}/[^/]+).*" s;
    in
    if matched == null then null else builtins.head matched;

  # The store paths of the projects a file may lie in, by name: the
  # root of the top configuration, its pinned dependencies, and the inputs of the projects it
  # lists. A file under one of them prints as `<name>: <file>`. An entry
  # whose name and prefix repeat an earlier entry is dropped.
  projectsOf =
    m:
    let
      l = libOf m;
      entry = name: path: {
        inherit name;
        prefix = storeRoot (toString path);
      };
      dependencyEntries = builtins.attrValues (
        builtins.mapAttrs (name: dependency: entry name (dependency.outPath or "")) (l.dependencies or { })
      );
      projectInputs = builtins.concatLists (
        builtins.attrValues (
          builtins.mapAttrs (
            _: project:
            builtins.attrValues (
              builtins.mapAttrs (name: input: entry name (input.outPath or "")) (project.inputs or { })
            )
          ) (l.projects or { })
        )
      );
      rootEntry =
        if (l.root or null) != null && (l.root.outPath or null) != null then
          [ (entry (l.name or "top configuration") l.root.outPath) ]
        else
          [ ];
    in
    builtins.foldl' (acc: e: if builtins.elem e acc then acc else acc ++ [ e ]) [ ] (
      builtins.filter (e: e.prefix != null) (rootEntry ++ dependencyEntries ++ projectInputs)
    );

  # A name as an attribute path segment, as `nix::escape_identifier`
  # writes it: bare when it is an identifier, and otherwise a string
  # literal with `$` escaped.
  escapeName =
    name:
    if
      builtins.match "[a-zA-Z_][a-zA-Z0-9_'-]*" name != null
      && !builtins.elem name [
        "assert"
        "else"
        "if"
        "in"
        "inherit"
        "let"
        "or"
        "rec"
        "then"
        "with"
      ]
    then
      name
    else
      builtins.replaceStrings [ "$" ] [ "\\$" ] (builtins.toJSON name);

  # Segments as an attribute path, each quoted where it needs to be,
  # as `nix::attr_path` writes them.
  attrPathText = segments: builtins.concatStringsSep "." (map escapeName segments);

  # A value as plain data, `depth` levels deep and at most `width` names
  # or elements wide, with what JSON cannot hold marked for the printer.
  plainOf =
    depth: v:
    let
      width = 40;
      t = builtins.tryEval (builtins.typeOf v);
      take = n: list: builtins.genList (i: builtins.elemAt list i) n;
    in
    if !t.success then
      { __topside = "error"; }
    else if t.value == "lambda" then
      { __topside = "lambda"; }
    else if t.value == "path" then
      {
        __topside = "path";
        path = toString v;
      }
    else if t.value == "set" then
      let
        isDrv = builtins.tryEval ((v.type or null) == "derivation");
      in
      if isDrv.success && isDrv.value then
        {
          __topside = "derivation";
          name =
            let
              n = builtins.tryEval (v.name or "?");
            in
            if n.success then n.value else "?";
        }
      else if v ? __functor then
        { __topside = "lambda"; }
      else if isManifest v then
        {
          __topside = "manifest";
          manifest = manifestPathOf v;
        }
      else if depth <= 0 then
        { __topside = "cut"; }
      else
        let
          names = builtins.attrNames v;
          kept = if builtins.length names > width then take width names else names;
        in
        builtins.listToAttrs (
          map (name: {
            inherit name;
            value = plainOf (depth - 1) v.${name};
          }) kept
        )
        // (
          if builtins.length names > width then { __topsideMore = builtins.length names - width; } else { }
        )
    else if t.value == "list" then
      if depth <= 0 then
        { __topside = "cut"; }
      else
        let
          n = builtins.length v;
        in
        map (plainOf (depth - 1)) (if n > width then take width v else v)
        ++ (if n > width then [ { __topside = "cut"; } ] else [ ])
    else
      v;

  # A short account of any field of a manifest, for `manifest show`.
  summaryOf =
    v:
    let
      t = builtins.tryEval (builtins.typeOf v);
      item =
        e:
        if isManifest e then
          {
            manifest = manifestPathOf e;
            childless = e.childless or null;
          }
        else if builtins.isString e then
          e
        else
          { kind = builtins.typeOf e; };
    in
    if !t.success then
      { kind = "error"; }
    else if isManifest v then
      {
        kind = "manifest";
        manifest = manifestPathOf v;
        childless = v.childless or null;
      }
    else if t.value == "lambda" then
      { kind = "lambda"; }
    else if t.value == "set" then
      if v ? __functor then
        { kind = "lambda"; }
      else
        {
          kind = "set";
          names = builtins.attrNames v;
        }
    else if t.value == "list" then
      {
        kind = "list";
        items = map item v;
      }
    else if t.value == "path" then
      {
        kind = "scalar";
        value = toString v;
      }
    else
      {
        kind = "scalar";
        value = v;
      };

  # An event of `history show` as plain data: a lib layer event also holds the
  # stages it composed, which are left out.
  eventOf = e: {
    operation = e.operation or null;
    key = e.key or null;
    origin = e.origin or null;
    manifest = e.manifest or [ ];
    type = e.type or null;
    index = e.index or null;
  };

  isOption = v: builtins.isAttrs v && (v._type or null) == "option";

  textOf =
    v:
    if builtins.isAttrs v && (v._type or null) == "literalExpression" then
      { literal = v.text; }
    else if builtins.isAttrs v && (v._type or null) == "literalMD" then
      { markdown = v.text; }
    else if builtins.isAttrs v && (v._type or null) == "mdDoc" then
      { markdown = v.text; }
    else
      { value = plainOf 3 v; };

  descriptionOf =
    o:
    let
      d = o.description or null;
    in
    if builtins.isString d then
      d
    else if builtins.isAttrs d && d ? text then
      d.text
    else
      null;

  typeOf =
    o:
    let
      r = builtins.tryEval (o.type.description or o.type.name or "unspecified");
    in
    if r.success then r.value else "unspecified";

  declarationsOf =
    o:
    let
      positions = builtins.tryEval (
        o.declarationPositions or (map (file: {
          file = toString file;
          line = null;
          column = null;
        }) (o.declarations or [ ]))
      );
    in
    if positions.success then
      map (p: {
        file = toString p.file;
        line = p.line or null;
        column = p.column or null;
      }) positions.value
    else
      [ ];

  # The declaration events of a manifest, from its history.
  declarationEventsOf =
    m:
    let
      path = namePathOf m;
      type = m.type or "lib";
    in
    map eventOf (
      builtins.filter (
        e: (e.operation or null) == "declaration" && (e.manifest or [ ]) == path && (e.type or null) == type
      ) (m.history or [ ])
    );

  # `value`, or the refusal that the manifest `m` records, raised. A
  # refused configuration takes its record from an evaluation of
  # caisson's options alone, so a query of that record fails instead.
  unlessRefused =
    m: value:
    if (m.refusal or null) != null then
      throw "topside: caisson refuses the configuration at `${args.manifestPathText}`: ${m.refusal}"
    else
      value;

  # For each module of the import graph of a manifest that is keyed as
  # a declaration event is keyed (`caisson.<…>`), its key and the files
  # that it and its imports hold. A manifest with no graph, or whose
  # graph throws, gives none.
  holdersOf =
    m:
    let
      graph = m.graph or ((m.value or { }).graph or null);
      nodesOf = n: [ n ] ++ builtins.concatMap nodesOf (n.imports or [ ]);
      filesOf = n: [ (toString n.file) ] ++ builtins.concatMap filesOf (n.imports or [ ]);
      isEventKey = n: builtins.isString (n.key or null) && builtins.substring 0 8 n.key == "caisson.";
      holders =
        if graph == null then
          [ ]
        else
          map (n: {
            inherit (n) key;
            files = filesOf n;
          }) (builtins.filter isEventKey (builtins.concatMap nodesOf graph));
      forced = builtins.tryEval (builtins.deepSeq holders holders);
    in
    if forced.success then forced.value else [ ];
}
