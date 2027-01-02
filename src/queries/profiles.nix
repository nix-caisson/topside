# SPDX-License-Identifier: MIT
#
# `profile list`: the Nix profiles of the configuration at the attribute
# path, taken from the profile adapter its integration records on the
# manifest, `activation.profileAdapter`. The adapter is a function of
# the manifest. It returns the program that activates the
# configuration, and for each profile its path, the store path it holds
# once the configuration is applied, and what sets it. A profile that
# a switch sets is part of the system of the nearest NixOS, nix-darwin,
# or system-manager configuration above the configuration. The query
# names that configuration in the field `systemConfiguration`, which
# the JSON output publishes. For a refused configuration it fails with
# the refusal (`unlessRefused`).
p:
with p;
let
  m = manifest;
  adapterOf = (m.activation or { }).profileAdapter or null;
  adapter =
    if adapterOf == null then
      throw "topside: `${args.manifestPathText}` records no profile adapter; its integration does not say where its profiles are"
    else
      adapterOf m;
  systemConfigurations = builtins.filter (
    a:
    builtins.elem (a.type or null) [
      "nixos"
      "nix-darwin"
      "system-manager"
    ]
  ) (m.ancestors or [ ]);
in
unlessRefused m {
  manifest = manifestPathOf m;
  activate = toString adapter.activate;
  systemConfiguration =
    if systemConfigurations == [ ] then
      null
    else
      manifestPathOf (builtins.elemAt systemConfigurations (builtins.length systemConfigurations - 1));
  profiles = builtins.mapAttrs (_: profile: {
    inherit (profile) path setBy;
    holds = toString profile.holds;
  }) adapter.profiles;
}
