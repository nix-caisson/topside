# SPDX-License-Identifier: MIT
#
# `check list` and `check build`: the check record of the top configuration for the
# system `args.checkSystem`, each entry with the stages that select it,
# the categories declared for its checks, and the stages the top configuration
# declares. A stage selects a check when its `select` returns true for
# the entry of the check record.
#
# `args.checkRead` says how much of each entry is evaluated:
#
# - `record`: every field `check list` prints;
# - `selection`: the name, the category, `volatile`, and the stages,
#   which is what `check build` selects by, so no derivation is evaluated;
# - `derivations`: for the checks named in `args.checkNames`, every
#   field, and what `check build` builds: the store path of the derivation of
#   the check, `caisson.manifest.outputs.checks.<system>.<name>`, the
#   store paths of its outputs, and, for a check whose category is
#   volatile, `inputs`, the installables of its inputs, taken from the
#   string context of the attributes the derivation was made from; each
#   entry guarded as `guarded` guards it, so an entry or a derivation
#   that throws is marked `refused`;
# - `refusal`: the entry of the check named in `args.checkNames`, forced
#   in full and unguarded, so that the evaluation fails with the message
#   of the refusal that `guarded` caught.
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
          or (throw "topside: the check record lists `${name}` for ${system}, and `outputs.checks.${system}` of the manifest of the top configuration has no derivation of that name");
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

  # The value of `x` forced in full, or null when forcing it throws.
  orNull =
    x:
    let
      tried = builtins.tryEval (builtins.deepSeq x x);
    in
    if tried.success then tried.value else null;

  # An entry evaluated with `readEntry` (`recordOf` or `selectionOf`),
  # guarded so that a check whose entry throws when a field is forced
  # leaves the other checks usable. caisson refuses some fields of a
  # misdeclared check when they are forced, such as `volatile` for a
  # check of a volatile category whose derivation is not a fixed-output
  # derivation. An entry that evaluates in full has `refused = null` and
  # `undecidedStages = [ ]`. Otherwise `refused` is true, each field
  # that throws is null, `stages` holds the stages whose `select`
  # returns true for the entry, and `undecidedStages` the stages whose
  # `select` throws for it. topside reads the message of the refusal
  # in a separate evaluation, with `args.checkRead` set to `refusal`.
  guarded =
    readEntry: name: entry:
    let
      full = readEntry name entry;
      tried = builtins.tryEval (builtins.deepSeq full full);
      selects = builtins.map (stage: {
        inherit stage;
        tried = builtins.tryEval (declaredStages.${stage}.select entry == true);
      }) stageNames;
      partial = builtins.mapAttrs (_: orNull) full // {
        inherit name;
        stages = builtins.map (s: s.stage) (builtins.filter (s: s.tried.success && s.tried.value) selects);
        refused = true;
        undecidedStages = builtins.map (s: s.stage) (builtins.filter (s: !s.tried.success) selects);
      };
    in
    if tried.success then
      tried.value
      // {
        refused = null;
        undecidedStages = [ ];
      }
    else
      partial;

  shown =
    if read == "derivations" then
      builtins.map (
        name: guarded (name: entry: recordOf name entry // derivationOf name entry) name entries.${name}
      ) (builtins.filter (name: builtins.elem name args.checkNames) (builtins.attrNames entries))
    else
      builtins.attrValues (
        builtins.mapAttrs (guarded (if read == "record" then recordOf else selectionOf)) entries
      );

  # The categories of the checks the top configuration gathers. A category
  # declared by the top configuration or by any configuration nested in it
  # other than a deferred configuration or a configuration nested in a
  # deferred configuration is declared for
  # every check the top configuration gathers. The manifest of
  # the top configuration holds that union in `checkCategoryRecord`. A
  # manifest without that field, from an older caisson, gives
  # `checkCategories` in its place, the categories the top configuration declares.
  declaredCategories =
    if manifest ? checkCategoryRecord then
      manifest.checkCategoryRecord
    else
      manifest.checkCategories or { };

  # The first refusal of the entry of `name` when it is forced in full,
  # unguarded, which fails the evaluation with the message of the
  # refusal.
  refusal =
    let
      name = builtins.head args.checkNames;
    in
    builtins.deepSeq (
      recordOf name entries.${name} // derivationOf name entries.${name}
    ) "topside: the entry of `${name}` evaluates in full";
in
if (args.manifestPath or [ ]) != [ ] then
  throw "topside: checks are recorded at the top configuration; run the command without an attribute path"
else if read == "refusal" then
  refusal
else
  {
    manifest = manifestPathOf manifest;
    inherit system;
    # Whether the top configuration records checks, in `checkRecord`.
    recorded = record != null;
    systems = if record == null then [ ] else builtins.attrNames record;
    checks = shown;
    categories = builtins.mapAttrs (_: category: {
      inherit (category) description volatile;
    }) declaredCategories;
    stages = builtins.mapAttrs (_: stage: { inherit (stage) description; }) declaredStages;
  }
