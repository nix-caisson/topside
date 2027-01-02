# SPDX-License-Identifier: MIT
#
# `option list`: the options of the evaluation result at the attribute path whose
# path holds `args.needle` (and with `args.describe`, whose description
# does), each with its type and the positions that declare it. It walks the option
# tree as the manual does, into submodules through their declarations,
# skipping invisible options and not descending into shallow ones, and
# forces no option value. For a refused configuration it fails with the
# refusal (`unlessRefused`).
p:
with p;
let
  matches =
    text: text != null && (args.needle == "" || builtins.match ".*${args.needleRegex}.*" text != null);
  # A node that throws when forced, such as an option tree some module
  # declares with a malformed declaration, is passed over, so one bad
  # declaration leaves the rest of the tree listed.
  walk =
    node:
    let
      kind = builtins.tryEval (
        if isOption node then
          "option"
        else if builtins.isAttrs node then
          "set"
        else
          "other"
      );
    in
    if !kind.success then
      [ ]
    else if kind.value == "option" then
      let
        visible = node.visible or true;
        name = builtins.concatStringsSep "." node.loc;
        hit = matches name || (args.describe && matches (descriptionOf node));
        sub = builtins.tryEval (if visible == "shallow" then { } else node.type.getSubOptions node.loc);
      in
      if visible == false then
        [ ]
      else
        (
          if hit then
            [
              {
                loc = node.loc;
                type = typeOf node;
                declarations = declarationsOf node;
              }
            ]
          else
            [ ]
        )
        ++ (
          if sub.success && builtins.isAttrs sub.value then
            walkSet (builtins.removeAttrs sub.value [ "_module" ])
          else
            [ ]
        )
    else if kind.value == "set" then
      walkSet node
    else
      [ ];
  # The options under a set of them, each name walked separately. The
  # root of an option tree is such a set and not an option, so it is
  # walked from its names: forcing it whole would force a declaration
  # under `_type` that a module may have made.
  walkSet = node: builtins.concatMap (name: walk node.${name}) (builtins.attrNames node);
  options =
    (manifest.value or { }).options
      or (throw "topside: `${args.manifestPathText}` is no module system evaluation result; its value has no options");
in
unlessRefused manifest {
  manifest = manifestPathOf manifest;
  options = walkSet (builtins.removeAttrs options [ "_module" ]);
  events = declarationEventsOf manifest;
  holders = holdersOf manifest;
  projects = projectsOf manifest;
}
