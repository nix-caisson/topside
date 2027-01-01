# SPDX-License-Identifier: MIT
#
# The manifest of a top configuration, written by hand, holding a deferred configuration, for
# the walk through deferred configurations and for `tree`. The deferred
# configurations follow the protocol of caisson-core: `deferChild` makes
# the entry a parent holds, whose `finalize { args, argsSource }`
# returns the manifest, and `fillArgs` fills the args against the
# `argsNeeded` of that manifest.
#
# The top configuration holds the composite `deployment`, a deferred configuration
# published as `configurations.composite.deployment` and in the output
# `deployment` derived from it. It waits for the args `system`, which is
# cacheable, `outputs.web.address`, which is not, and
# `outputs.web.port`, which is. Its discovery program prints each of them,
# the port from $FIXTURE_PORT when that is set. Finalized, it gives its
# members `db` and `web` their part of its args and holds their
# manifests: `db` holds the NixOS configuration `db`, evaluated for the
# system, and `web` names its NixOS configuration after the address and
# the port, so without the address it is blocked on it.
#
# tests/golden.sh reads it with `--file`. The discovery program is
# built from the nixpkgs that tests/fixture pins.
let
  fixture = builtins.getFlake "path:${toString ./fixture}";
  pkgs = fixture.inputs.nixpkgs.legacyPackages.${builtins.currentSystem};
  segment = type: name: { inherit type name; };
  entry = namePath: {
    from = { inherit namePath; };
    notes = [ ];
    code = [ ];
  };
  # A child manifest of the last of `above`, the manifests from
  # the top configuration down to its parent.
  manifest =
    above: fields:
    {
      _type = "caisson-manifest";
      parent = if above == [ ] then null else builtins.elemAt above (builtins.length above - 1);
      ancestors = above;
      nearest = { };
      inputs = [ ];
      childless = false;
      children = { };
      argsNeeded = { };
      discoverArgs = { system }: null;
    }
    // fields;
  childless =
    m:
    m
    // {
      childless = true;
      children = { };
    };

  # The functions of caisson-core that make and finalize a deferred
  # configuration, written out: `mkArg`, `isArg`, `fillArgs`,
  # `mkDeferredConfiguration`, and `deferChild`.
  mkArg =
    {
      cacheable ? false,
      type ? null,
      description ? null,
    }:
    {
      _type = "caisson-arg";
      inherit cacheable type description;
    };
  isArg = value: builtins.isAttrs value && (value._type or null) == "caisson-arg";
  fillArgs =
    let
      walk =
        path: needed: given:
        given
        // builtins.mapAttrs (
          name: value:
          if isArg value then
            given.${name}
              or (builtins.throw "caisson-deferred: needs ${builtins.concatStringsSep "." (path ++ [ name ])}")
          else if builtins.isAttrs value then
            walk (path ++ [ name ]) value (given.${name} or { })
          else
            value
        ) needed;
    in
    walk [ ];
  mkDeferredConfiguration =
    {
      type,
      class ? null,
      record ? { },
      configuration,
    }:
    {
      _type = "caisson-deferred-configuration";
      inherit
        type
        class
        record
        configuration
        ;
    };
  deferChild =
    { name, parent }:
    child:
    child.record
    // {
      _type = "caisson-deferred";
      inherit name parent;
      inherit (child) type class;
      finalize =
        { args, argsSource }:
        let
          manifest = child.configuration {
            inherit name parent;
            args = fillArgs manifest.argsNeeded args;
          };
        in
        manifest // { inherit argsSource; };
    };

  top = manifest [ ] {
    type = "structural";
    name = "deferred";
    children.composite.deployment = deferChild {
      name = "deployment";
      parent = childless top;
    } composite;
    exportRecord = {
      configurations.composite.deployment = entry [ (segment "composite" "deployment") ];
      deployment = {
        from.namePath = [ (segment "composite" "deployment") ];
        derivedFrom = [
          "configurations"
          "composite"
          "deployment"
        ];
      };
    };
  };

  composite = mkDeferredConfiguration {
    type = "composite";
    configuration =
      {
        name,
        parent,
        args,
      }:
      let
        self = manifest [ top ] {
          type = "composite";
          inherit name;
          argsNeeded = {
            system = mkArg { cacheable = true; };
            outputs = builtins.mapAttrs (_: m: m.argsNeeded.outputs) finalized;
          };
          # `pkgs` is the package set for the system nix evaluates this
          # file on, the same system topside runs on and passes as
          # `system`.
          discoverArgs =
            { system }:
            pkgs.writeShellScriptBin "discover" ''
              echo '{ "system": "${system}", "outputs": { "web": { "address": "10.0.0.5", "port": '"''${FIXTURE_PORT:-80}"' } } }'
            '';
          children.resource = finalized;
        };
        # The members by name, each a function from its args to its
        # children, by integration and then name, as the fields of
        # their manifests.
        members = {
          db =
            memberArgs:
            let
              inherit (memberArgs) system;
            in
            {
              system.${system} = {
                type = "system";
                name = system;
                inherit system;
                children.nixos.db = {
                  type = "nixos";
                  name = "db";
                  inherit system;
                };
              };
            };
          web =
            memberArgs:
            let
              name = "web-${memberArgs.outputs.address}-${toString memberArgs.outputs.port}";
            in
            {
              nixos.${name} = {
                type = "nixos";
                inherit name;
              };
            };
        };
        # Each member finalized with its part of the composite's args.
        finalized = builtins.mapAttrs (
          member: childrenOf:
          (deferChild {
            name = member;
            parent = childless self;
          } (resource childrenOf)).finalize
            {
              args = {
                inherit (args) system;
                outputs = args.outputs.${member};
              };
              argsSource = _: "the composite `${name}`";
            }
        ) members;
        resource =
          childrenOf:
          mkDeferredConfiguration {
            type = "resource";
            configuration =
              {
                name,
                parent,
                args,
              }:
              let
                here = manifest [ top self ] {
                  type = "resource";
                  inherit name;
                  argsNeeded = {
                    system = mkArg { cacheable = true; };
                    outputs =
                      if name == "web" then
                        {
                          address = mkArg { };
                          port = mkArg { cacheable = true; };
                        }
                      else
                        { };
                  };
                  children = manifestsOf [ top self here ] (childrenOf args);
                };
              in
              here;
          };
        # The child manifests of the last of `above`, made from
        # the fields of `children`, by integration and then name.
        manifestsOf =
          above: children:
          builtins.mapAttrs (
            _:
            builtins.mapAttrs (
              _: fields:
              let
                m = manifest above (
                  fields
                  // {
                    children = manifestsOf (above ++ [ m ]) (fields.children or { });
                  }
                );
              in
              m
            )
          ) children;
      in
      self;
  };
in
top
