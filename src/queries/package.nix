# SPDX-License-Identifier: MIT
#
# `package show`: a package of the package set at the attribute path, evaluated
# twice. The traced set of the same package config (`traced` on the
# manifest of the config) gives the chain of steps that made the package
# (`lib.caisson.nixpkgs.traceChainOf`), and the set itself gives the
# `drvPath` the chain must agree with. For a refused package set it
# fails with the refusal (`unlessRefused`).
p:
with p;
let
  set = manifest;
  config = set.parent or (throw "topside: `${args.manifestPathText}` has no package config above it");
  traced =
    (((config.traced
      or (throw "topside: the package config `${config.name}` keeps no traced sets; the caisson it was built with records no package traces")
    ).children.nixpkgs
    ).${set.name}
      or (throw "topside: the package config `${config.name}` keeps no traced set for ${set.name}")
    ).value;
  inTraced = lookup "unknown attribute path `${args.pathText}`" "the traced set" traced args.path;
  inSet = lookup "unknown attribute path `${args.pathText}`" "the set" set.value args.path;
  drvPathOf =
    v:
    let
      r = builtins.tryEval (v.drvPath or null);
    in
    if r.success then r.value else null;
  traceChainOf =
    traced.lib.caisson.nixpkgs.traceChainOf
      or (throw "topside: the traced set holds no `lib.caisson.nixpkgs.traceChainOf`");
in
unlessRefused set {
  manifest = manifestPathOf set;
  name = inSet.name or null;
  drvPath = drvPathOf inSet;
  tracedDrvPath = drvPathOf inTraced;
  chain = traceChainOf inTraced;
  projects = projectsOf set;
}
