# SPDX-License-Identifier: MIT
#
# `checks` and `check`: the check record of the caisson top for the
# system `args.checkSystem`, each entry with the stages that select it,
# and the categories and stages the caisson top declares. A stage
# selects a check when its `select` returns true for the entry of the
# check record.
#
# `args.checkRead` says how much of each entry is read:
#
# - `record`: every field `checks` prints;
# - `selection`: the name, the category, `volatile` and the stages,
#   which is what `check` selects by, so no derivation is evaluated;
# - `derivations`: for the checks named in `args.checkNames`, every
#   field, and what `check` builds: the store path of the derivation of
#   the check, `caisson.manifest.outputs.checks.<system>.<name>`, the
#   store paths of its outputs, and, for a check whose category is
#   volatile, `inputs`, the installables of its inputs, read from the
#   string context of the attributes the derivation was made from.
p:
with p;
let
  record = manifest.checkRecord or null;
  system = args.checkSystem;
  read = args.checkRead;
  declaredStages = manifest.checkStages or { };
  stageNames = builtins.attrNames declaredStages;
  entries = if record == null then { } else record.${system} or { };
  derivations = (manifest.outputs or { }).checks.${system} or { };

  # The installables that build what a derivation reads: an output of a
  # derivation as `<drv>^<output>,…`, a derivation used whole as
  # `<drv>^*`. Sources are in the store already and need no build.
  inputsOf =
    name: derivation:
    let
      attrs =
        derivation.drvAttrs
          or (throw "topside: the volatile check `${name}` has no `drvAttrs`, so topside cannot read its inputs to build them first");
      context = builtins.getContext (builtins.toJSON attrs);
    in
    builtins.concatMap (
      path:
      let
        entry = context.${path};
      in
      if entry.allOutputs or false then
        [ "${path}^*" ]
      else if (entry.outputs or [ ]) != [ ] then
        [ "${path}^${builtins.concatStringsSep "," entry.outputs}" ]
      else
        [ ]
    ) (builtins.attrNames context);

  derivationOf =
    name: entry:
    let
      derivation =
        derivations.${name}
          or (throw "topside: the check record lists `${name}` for ${system}, and `outputs.checks.${system}` of the manifest of the caisson top has no derivation of that name");
    in
    {
      drvPath = builtins.unsafeDiscardStringContext derivation.drvPath;
      outputs = builtins.map (output: builtins.unsafeDiscardStringContext derivation.${output}.outPath) (
        derivation.outputs or [ "out" ]
      );
      inputs = if entry.volatile then inputsOf name derivation else null;
    };

  selectionOf = name: entry: {
    inherit name;
    inherit (entry) category volatile;
    stages = builtins.filter (stage: declaredStages.${stage}.select entry) stageNames;
  };

  recordOf =
    name: entry:
    selectionOf name entry
    // {
      inherit (entry) description requiredFeatures code;
      namePath = entry.from.namePath;
      top =
        if entry.top == null then
          null
        else
          {
            inherit (entry.top) name check;
          };
    };

  shown =
    if read == "derivations" then
      builtins.map (name: recordOf name entries.${name} // derivationOf name entries.${name}) (
        builtins.filter (name: builtins.elem name args.checkNames) (builtins.attrNames entries)
      )
    else
      builtins.attrValues (
        builtins.mapAttrs (if read == "record" then recordOf else selectionOf) entries
      );
in
if (args.manifestPath or [ ]) != [ ] then
  throw "topside: checks are recorded at the caisson top; run the verb without an attribute path"
else
  {
    manifest = manifestPathOf manifest;
    inherit system;
    # Whether the caisson top records checks: the manifest a caisson
    # older than the check record writes has no `checkRecord`.
    recorded = record != null;
    systems = if record == null then [ ] else builtins.attrNames record;
    checks = shown;
    categories = builtins.mapAttrs (_: category: {
      inherit (category) description volatile;
    }) (manifest.checkCategories or { });
    stages = builtins.mapAttrs (_: stage: { inherit (stage) description; }) declaredStages;
  }
