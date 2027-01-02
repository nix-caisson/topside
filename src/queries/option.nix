# SPDX-License-Identifier: MIT
#
# `option show`: an option of the evaluation result at the attribute path, its
# documentation, its merged value, where it is declared and where it is
# defined, and the lib's names for the priorities. A path through a
# submodule option of a set of submodules (`users.users.alice.home`)
# leads to the option its submodule declares. The definitions of that
# instance of the submodule are not on the declaration, so they are
# left out and the value is taken from `config` by the path. For a
# refused configuration it fails with the refusal (`unlessRefused`).
p:
with p;
let
  value = manifest.value or (throw "topside: `${args.manifestPathText}` has no value");
  options =
    value.options
      or (throw "topside: `${args.manifestPathText}` is no module system evaluation result; its value has no options");
  unknown = throw "topside: unknown option `${args.pathText}` in `${args.manifestPathText}`";
  find =
    node: segments: crossed:
    if segments == [ ] then
      if isOption node then
        {
          option = node;
          inherit crossed;
        }
      else
        throw "topside: `${args.pathText}` is a set of options rather than an option; `option list` lists them"
    else
      let
        segment = builtins.head segments;
        rest = builtins.tail segments;
      in
      if isOption node then
        let
          sub = node.type.getSubOptions node.loc;
        in
        if sub ? ${segment} then
          find sub.${segment} rest (crossed ++ [ node.loc ])
        else if rest != [ ] && sub ? ${builtins.head rest} then
          find sub.${builtins.head rest} (builtins.tail rest) (crossed ++ [ node.loc ])
        else
          unknown
      else if builtins.isAttrs node && node ? ${segment} then
        find node.${segment} rest crossed
      else
        unknown;
  found = find (builtins.removeAttrs options [ "_module" ]) args.path [ ];
  o = found.option;
  crossed = found.crossed != [ ];
  lib = ((value._module or { }).specialArgs or { }).lib or null;
  priorityOf =
    name: f:
    let
      r = builtins.tryEval (f null).priority;
    in
    if f != null && r.success then
      [
        {
          inherit name;
          priority = r.value;
        }
      ]
    else
      [ ];
  defaultPriority =
    let
      r = builtins.tryEval (lib.modules.defaultOverridePriority or lib.defaultOverridePriority or null);
    in
    if r.success && r.value != null then
      [
        {
          name = "defaultOverridePriority";
          priority = r.value;
        }
      ]
    else
      [ ];
  priorityNames =
    if lib == null then
      [ ]
    else
      defaultPriority
      ++ priorityOf "mkDefault" (lib.mkDefault or null)
      ++ priorityOf "mkForce" (lib.mkForce or null)
      ++ priorityOf "mkOptionDefault" (lib.mkOptionDefault or null)
      ++ priorityOf "mkVMOverride" (lib.mkVMOverride or null)
      ++ priorityOf "mkImageMediaOverride" (lib.mkImageMediaOverride or null);
  merged =
    if crossed then
      builtins.tryEval (lookup "unknown option `${args.pathText}`" "`config`" value.config args.path)
    else if !(o.isDefined or true) then
      {
        success = false;
        value = null;
      }
    else
      builtins.tryEval o.value;
in
unlessRefused manifest {
  manifest = manifestPathOf manifest;
  loc = o.loc;
  path = args.path;
  crossed = found.crossed;
  type = typeOf o;
  default =
    if o ? defaultText then
      textOf o.defaultText
    else if o ? default then
      { value = plainOf 3 o.default; }
    else
      null;
  example = if o ? example then textOf o.example else null;
  description = descriptionOf o;
  isDefined = if crossed then null else o.isDefined or null;
  value = if merged.success then plainOf 4 merged.value else null;
  declarations = declarationsOf o;
  definitions =
    if crossed then
      null
    else
      map (definition: {
        file = toString definition.file;
        value = plainOf 3 definition.value;
      }) (o.definitionsWithLocations or [ ]);
  highestPrio = if crossed then null else o.highestPrio or null;
  inherit priorityNames;
  events = declarationEventsOf manifest;
  holders = holdersOf manifest;
  projects = projectsOf manifest;
}
