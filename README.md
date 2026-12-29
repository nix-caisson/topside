# topside

topside prints the records of a caisson top in the terminal. The
records are the facts that caisson writes into the manifest of each
configuration it builds, described under [The manifest and its
records](#the-manifest-and-its-records). A project
that uses [caisson](https://github.com/nix-caisson/caisson) evaluates
its outermost configuration with `mkTopConfiguration` in its
`flake.nix` or `default.nix`, and caisson calls that configuration the
caisson top ([Getting
started](https://nix-caisson.github.io/getting-started.html)). The
caisson top publishes a manifest for each library, package set, and
configuration it builds. topside reads that manifest with `nix eval
--json` and prints what the manifest already says. The `package` verb
also evaluates a second, traced copy of a package set, described under
[package](#package). `check` builds the checks the manifest lists,
with `nix build`, and `upgrade` moves the pinned dependencies with the
tools of their pin systems, `nix flake` and npins.

## The manifest and its records

A manifest is an attribute set that records where a library, package
set, or configuration came from, what it selected, what it registered,
and what it published. The manifest of the caisson top holds the
manifests of the configurations nested in the caisson top under
`children`, so
topside can read the manifest of any configuration from the manifest
of the caisson top. The verbs call the fields of a manifest its record.
The manifest of the caisson top also holds records that collect
facts from the whole project:

- The export record, `exportRecord`, lists each output name the
  caisson top publishes, such as `nixosConfigurations.laptop`, with the
  manifest of the configuration it came from and the positions of the
  code that named it.
- The check record, `checkRecord`, lists for each system the checks
  that the caisson top gathers from its configurations, with the
  category and description of each check and the positions of the code
  that declared it.

A project calls `mkLib` in its `flake.nix` or `default.nix` to compose
its library. The call declares the dependencies of the project, its
source tree, and its package configs ([Getting
started](https://nix-caisson.github.io/getting-started.html)). A
package config declares a nixpkgs package set, with its overlays and
nixpkgs configuration, and gives a set for each system. The call
declares each package config as `pkgSets.<name>` ([Package sets and
other
projects](https://nix-caisson.github.io/guides/package-sets-and-projects.html)).
The
library is composed by
[caisson-core](https://github.com/nix-caisson/caisson-core), the
library that also defines manifests and how configurations nest. The
functions of caisson-core are under `lib.caisson-core`.

topside is a Rust program with no dependencies. It runs `nix` for
every read, with the `nix-command` and `flakes` experimental features
turned on for each call. `upgrade` runs
`npins` for npins pins; the package appends the `nix` and `npins` of
its nixpkgs to the `PATH`, so the versions on the caller's `PATH` come
first.

## Running topside

From the directory of a caisson top, or any directory inside it, with
flakes enabled:

```console
$ nix run github:nix-caisson/topside -- tree
```

Without flakes, `callPackage` builds the package from
`pkg-overlays/default/packages/topside/default.nix`. With topside pinned
by npins:

```nix
let
  sources = import ./npins;
  pkgs = import sources.nixpkgs { };
in
pkgs.callPackage "${sources.topside}/pkg-overlays/default/packages/topside" { }
```

`--flake <ref>` reads the `caisson.manifest` output of a flake.
`--file <path>` evaluates a Nix file and finds the manifest its value
carries: the value itself, its `caisson.manifest`, its
`config.caisson.manifest`, or, for a library that caisson composed or
a package set with such a library as its `lib`, the manifest under the
`caisson-core` attribute of the library. caisson-core fills in that
manifest in stages as it builds the library, as `libManifest`,
`pkgsManifest`, and `evalManifest`, and topside reads the last of
these that is filled in. With neither
flag, the caisson top is the flake in the nearest directory upward that holds a
`flake.nix`, and where no directory does, the `default.nix` of the current
directory. `--attr <path>` selects an attribute of the file first.
`--override-input <input> <ref>` is passed to nix and may be repeated, as
`nixos-rebuild` passes it. `--json` prints the data a verb read as JSON
instead of text.

`topside --help` lists the verbs, and `topside <verb> --help` describes
that verb.

## Attribute paths

A verb reads a manifest, named by its attribute path under the manifest
of the caisson top. The path follows `caisson.manifest` in the expression: `topside history
children.system.x86_64-linux.children.nixos.laptop` reads
`.#caisson.manifest.children.system.x86_64-linux.children.nixos.laptop`.
A configuration evaluated per system is nested in its system, so a NixOS
configuration of a flake-parts caisson top lives under
`children.system.<system>`.
The manifest of a package config lives under `pkgSets.<name>`, and its
set for a system under `pkgSets.<name>.children.nixpkgs.<system>`. A name the caisson
top publishes, as `tree` prints it, is an attribute path too:
`nixosConfigurations.laptop` reaches the configuration published under
that name, through the export record of the caisson top. The names after a published
name are the names of the child configurations of the published
configuration, a name per level of nesting, with a system not counting
as a level. `deployment.web` is the configuration `web` that the
configuration published as `deployment` declares.
`tree` prints such a name for a configuration that is not published
itself. A path whose first name is a field of the manifest of the caisson
top is read as a manifest path. No path, or `.`, is the caisson top.

## Deferred configurations

A deferred configuration waits for args, values a deployment tool
supplies after the flake is evaluated. Its parent holds it as an entry,
and the child configurations of a deferred configuration are left
unevaluated when the flake is evaluated.
topside finalizes it by calling the entry's `finalize` with the args it
has, when a verb's attribute path goes through it, and `tree` finalizes
each deferred configuration it lists. The manifest `finalize` returns
says which args the configuration needs in `argsNeeded`. Like any
manifest, it holds the child configurations of the configuration: a
finalized configuration gives its children their part of its args.

topside merges the args it cached earlier with the args the discovery
program of the configuration prints when `--discover-deferred` asks for
them, which win over the cached ones.
caisson-core fills each arg topside lacks with
an error that names the arg, so an evaluation that needs it stops and
topside says which arg it waits for.

`--discover-deferred` runs the discovery program that the manifest's
`discoverArgs` gives for the system topside runs on, in the directory of
the caisson top. The program may reach the state of the deployment and the
network. topside keeps the args the configuration marks cacheable in a
file only you can read, under `$XDG_CACHE_HOME/topside/deferred`, and
passes the args to `nix eval` inline, so none of them goes into the Nix
store. topside prints where the args came from and when the cached ones
were found, and does not print their values. `record` of a finalized
configuration lists the args it needs and where each came from.

The output is Nix syntax. A name that is not an identifier is quoted the
way `lib.strings.escapeNixIdentifier` quotes it, so every attribute path
topside prints can be given back to it. The caisson top prints as the flake reference Nix
locked it to, such as `git+file:///home/me/tree?rev=3f9c…`, or as the
flags that named the file, such as `--file ./default.nix`. A file prints
as the project that holds it and the file within that project,
`nixpkgs: nixos/modules/module-list.nix`. A parenthesis beside a column
is an annotation and not data.

## The verbs

The examples below are the output for the fixture flake in
`tests/fixture`, a flake-parts caisson top holding the NixOS configuration
`laptop`, with the home-manager configuration `alice` nested in
`laptop`. They use
these names:

```console
$ laptop=children.system.x86_64-linux.children.nixos.laptop
$ alice=$laptop.children.system.x86_64-linux.children.home-manager.alice
```

### tree

`tree [<path>] [--paths]` lists the package configs and their systems,
then the configurations nested in the configuration whose manifest is
at the attribute path, as a tree. An integration is the part of
caisson that evaluates a kind of configuration, such as `nixos` or
`home-manager`. The first line of the output names the caisson top
and, in parentheses, its integration. A caisson top that is a
flake-parts configuration shows `flake-parts`. A caisson top of
caisson's `structural` integration shows `structural`. The
`structural` integration is for configurations that declare other
configurations and publish them, and a project without a flake uses
it for its caisson top. Each line under `configurations` holds the
integration, the name, the system the configuration is evaluated for, and the name it
is published under. `--paths` ends each
line with the attribute path of the manifest, which the other verbs
take.

```
$ topside --flake . tree
git+file:///home/me/tree  (flake-parts)   topside-fixture

package configs
  default   x86_64-linux
  other     x86_64-linux

configurations
  nixos            laptop   x86_64-linux   nixosConfigurations.laptop
    home-manager   alice    x86_64-linux   homeConfigurations."alice@laptop"
```

A deferred configuration ends its line with where its args came from,
and the lines of its child configurations follow. A configuration whose
evaluation needs an arg topside lacks is marked as blocked on that arg,
and a configuration that fails otherwise is marked as failed, and the branches
beside it are listed. For the deferred configuration in
`tests/deferred.nix`, after `--discover-deferred` cached the args it
marks cacheable:

```
$ topside --file tests/deferred.nix tree
--file tests/deferred.nix  (structural)   deferred

configurations
  composite    deployment                  deployment       (deferred: args cached 2026-10-27 05:41 UTC)
    resource   db                          deployment.db
      nixos    db           x86_64-linux   deployment.db.db
    resource   web                         deployment.web   (blocked on outputs.web.address)
```

### record

`record [<path>]` prints the manifest's full attribute path once, then
every field of its record on a separate line. Manifests in a field are
named in short, by their integration and name, the system they are evaluated for
and the configuration they sit inside. A field that another verb prints
in full is cut to its names or a count and marked with that verb.

```
$ topside --flake . record $laptop
nixos laptop (x86_64-linux)
  path                   children.system.x86_64-linux.children.nixos.laptop
  type                   nixos
  name                   laptop
  parent                 system x86_64-linux
  ancestors              lib  caisson top (flake-parts)  system x86_64-linux   (ancestors)
  pkgSet                 pkgSets.other, selected by nixos laptop (x86_64-linux)   (pkgsets)
  history                6 events here after 143 inherited, 151 in the list   (history)
```

### ancestors

`ancestors [<path>]` prints the chain from the caisson top down to the parent,
and the nearest ancestor of each integration.

```
$ topside --flake . ancestors $alice
  ancestors, from the caisson top
    lib           git+file:///home/me/tree
    flake-parts   git+file:///home/me/tree
    system        children.system.x86_64-linux
    nixos         children.system.x86_64-linux.children.nixos.laptop
```

### dependencies

`dependencies [<path>]` prints the pin system and its files, the root,
and each pinned dependency with its default updater, url, revision,
and narHash. The root is the source tree of the project, as a root
reader of caisson gives it, such as `roots.flake inputs ./.` in a
flake. The call to `mkLib` declares the dependencies and
the root, and its argument `upgrades.<name>` can name a default
updater for a dependency. Such a default is followed by its arguments
and the project, file, and line number that declared it. A dependency that
`--override-input` replaced is marked as
overridden.

```
$ topside --flake . dependencies
pins from flake   (refs in flake.nix, revisions in flake.lock)
root   topside-fixture   /nix/store/…-source   no revision
  home-manager   tag      github:nix-community/home-manager     rev a26f7158…   narHash sha256-p/e3…   (pattern "^release-[0-9]{2}\\.[0-9]{2}$"; default declared in topside-fixture: flake.nix line 30)
  nixpkgs        native   github:NixOS/nixpkgs/nixos-unstable   rev 20b1ddd1…   narHash sha256-B44W…
```

### exports

`exports [<path>]` prints the export record: each published name, the
manifest it came from, the notes the integrations wrote, and the
positions of the code that named it. A position prints as
`<project>: <file>:<line>`, with the project that the manifest records
for the file. A position whose project is null prints its file alone.
For a manifest from a caisson that records no project, topside finds
the project of a file in the Nix store from the store paths of the
root, the dependencies, and the inputs of the listed projects.

```
$ topside --flake . exports
homeConfigurations."alice@laptop"   from children.system.x86_64-linux.children.nixos.laptop.children.system.x86_64-linux.children.home-manager.alice
  named alice@laptop from its name and the name of the NixOS configuration it is under
  code: caisson: lib-overlays/home-manager/default.nix:842
```

### history

`history [<path>]` prints the events of the manifest's history: the
operation, the key in the syntax of what it names, and the origin. Each
block is headed by its manifest in short, as `record` names manifests.
`--ancestors` prints the blocks of the ancestors first, from the
caisson top down. `--recursive` adds the blocks of the manifests of the
configurations nested in the configuration, at any depth. `--operation
<registry|layer|declaration>` keeps the events of the operation given.

```
$ topside --flake . history $laptop
nixos laptop (x86_64-linux)
  declaration
    nixos                             nixpkgs: nixos/modules/module-list.nix   (one unit)
    modules.nixos."caisson/default"   caisson                                  (class default)
    «inline 4»                        topside-fixture: tests/fixture/configs/nixos/laptop
```

A `declaration` event records a module that the evaluation received.
`(one unit)` marks the module list of an ecosystem, here the NixOS
module list of nixpkgs, which is recorded as a single event and not as
an event per module. `(class default)` marks a module registered under
the name `default` for its module class, which a configuration gets
when it selects no other modules.

### selections

`selections [<path>]` prints which registered modules the configuration
was evaluated with. A configuration selects modules from the registry
with the `moduleImports` argument of its constructor. A configuration
that passes no `moduleImports` gets the default selection: the modules
registered under the name `default` for its class, followed by the
modules that the configurations above it add for their descendants
([Modules and default
selections](https://nix-caisson.github.io/guides/modules.html)). The
verb prints the applied `moduleImports` and whether it is the default
selection, the default selection appended to, or a replacement. It
then prints the default selection, with the configuration and file
that added each entry, and what the configuration adds to the
defaults of its descendants.

```
$ topside --flake . selections $alice
  moduleImports   default   modules.homeManager."caisson/default" modules.homeManager.nixos-parent
  default selection here
    modules.homeManager.nixos-parent   from children.system.x86_64-linux.children.nixos.laptop   modules/nixos/default/caisson
```

### ecosystems

`ecosystems [<path>]` lists the source of each ecosystem that the
configuration is built from, such as nixpkgs, NixOS, home-manager, and
the nixpkgs library, with the pinned revision of the source and how
the source was chosen ([Ecosystem
sources](https://nix-caisson.github.io/concepts/ecosystem-sources.html)).

```
$ topside --flake . ecosystems $laptop
  nixos         nixpkgs       rev 20b1ddd1…   root default, defaultEcosystemSrc.nixos
  nixpkgs-lib   nixpkgs-lib   rev b91d4f1b…   the dependency of that name
```

### pkgsets

`pkgsets [<path>]` prints the package configs that the configuration
at the path can read, with their systems and overlays. It also prints
the package config whose package set the configuration runs on, and
the configuration that selected that package config.

```
$ topside --flake . pkgsets $alice
  pkgSets.default   systems x86_64-linux   overlays default
  pkgSets.other     systems x86_64-linux   overlays default   selected by children.system.x86_64-linux.children.nixos.laptop
```

### namespace

`namespace [<path>]` prints the names of `lib.caisson` and
`lib.caisson-core` in the lib the manifest runs on. The record holds the
names alone, so nothing past them is evaluated.

```
$ topside --flake . namespace $laptop
  lib.caisson.nixos   compose  configurationsModule  exportsTo  mkConfiguration  …
```

### value

`value <path> <value path>` prints a path under the manifest's `value` as
`nix eval --json` prints it. The value of a module system evaluation result holds
`config` and `options`, and the value of a package set is the set.

```
$ topside --flake . value $laptop config.networking.hostName
"laptop"
$ topside --flake . value pkgSets.default.children.nixpkgs.x86_64-linux hello.version
"2.12.3"
```

### options

`options <path> [<substring>]` lists the options whose path holds the
substring, each with its type, the file and line number that declare it,
and the declaration event whose module, with its imports, holds that
file. `--describe`
matches descriptions too. The search reads names, types, and declarations
and forces no option value.

```
$ topside --flake . options $laptop openssh
services.openssh.enable   boolean   nixpkgs: nixos/modules/services/networking/ssh/sshd.nix:247   nixos   (one unit)
```

### option

`option <path> <option path>` prints an option: its type, default,
example, and description, its merged value, where it is declared and where
it is defined. The highest priority is printed with the name the lib
of the evaluation result gives it.

```
$ topside --flake . option $laptop services.openssh.enable
services.openssh.enable  in children.system.x86_64-linux.children.nixos.laptop
  type       boolean
  default    false
  value      true
  declared
    nixpkgs: nixos/modules/services/networking/ssh/sshd.nix:247:7   nixos   (one unit)
  defined, highest priority 100 (defaultOverridePriority)
    true   topside-fixture: tests/fixture/configs/nixos/laptop   «inline 4»
```

### package

`package pkgSets.<config>.children.nixpkgs.<system> <package>` prints
how the package at the attribute path `<package>` of a set was made:
the steps from the last override down to the `callPackage`, the names
each step touched and its position, and at the bottom the function's
file, the set it resolved from, and the arguments it took from the
set. A package config keeps a second, traced copy of each of its sets,
`traced` on the manifest of the package config. The traced copy
records the `callPackage` and override steps that made each package,
and topside reads the chain from it. topside compares the package's
`drvPath` in the set and in its traced copy, and refuses to print a
chain when they differ.

```
$ topside --flake . package pkgSets.default.children.nixpkgs.x86_64-linux hello
hello  in pkgSets.default.children.nixpkgs.x86_64-linux
  made by
    overrideAttrs   topside-fixture: tests/fixture/pkg-overlays/default/default.nix:10   doCheck
    callPackage     nixpkgs: pkgs/by-name/he/hello/package.nix   in pkgSets.default.children.nixpkgs.x86_64-linux
      from the set   callPackage fetchurl gettext gnulib hello lib stdenv testers versionCheckHook
      passed         (none)
```

### profiles

`profiles [<path>]` prints the Nix profiles of a configuration. The
integration of a configuration can record a profile adapter on the
manifest as `activation.profileAdapter`. The profile adapter is a
function of the manifest that returns the program that activates the
configuration and, for each Nix profile the configuration sets, the
path of the profile, the store path it holds, and whether the
activation or a switch sets it. caisson's home-manager integration
records a profile adapter for each home-manager configuration. The
verb prints the program that activates the configuration, and for each
profile what
sets it, its path, and the store path it holds once the configuration
is applied. A profile set by the activation changes when that program
runs. A profile set by a switch is part of the system of the nearest
NixOS, nix-darwin, or system-manager configuration above the
configuration, so a switch to that configuration changes it. A
home-manager configuration nested in a NixOS configuration that sets
`caisson.useUserPackages` has its packages set by a switch to that
NixOS configuration, in `/etc/profiles/per-user/<user>`. A path may name shell variables such
as `$HOME`, which the activation expands for the user.

The example below is the output for `tests/profiles.nix`, a manifest
written by hand with the store paths made up:

```
$ topside --file tests/profiles.nix profiles children.nixos.laptop.children.system.x86_64-linux.children.home-manager.alice
children.nixos.laptop.children.system.x86_64-linux.children.home-manager.alice  (home-manager)
  activated by   /nix/store/0000000000000000000000000000000a-home-manager-generation/activate
  profile       set by                     path
  generations   the activation             ${XDG_STATE_HOME:-$HOME/.local/state}/nix/profiles/home-manager
  packages      a switch of nixos laptop   /etc/profiles/per-user/alice
  what each holds once the configuration is applied
    generations   /nix/store/0000000000000000000000000000000a-home-manager-generation
    packages      /nix/store/1111111111111111111111111111111a-home-manager-path
```

### checks

`checks [--system <system>]` lists the checks that the check record of
the caisson top holds for a system, the system topside runs on unless
`--system` names another. A check is a derivation gathered under
`checks.<system>.<name>` of the outputs of the caisson top, and its
entry in the record says what it checks. Each line holds the name, the
category, the system features the derivation requires, the stages that
select the check, and its description. The configuration that declares
each check and the positions of the code that declare it follow, then
the categories the caisson top declares, the volatile ones marked, and
its stages with the number of checks each selects.

```
$ topside --flake . checks
git+file:///home/me/tree   3 checks for x86_64-linux

name         category   needs   stages       description
activation   build                           the activation package of the home-manager configuration builds
registries   eval               evaluation   every registry entry can be read, and every registry entry that defines an option under `caisson` imports a module that declares it
toplevel     build                           the system closure of the NixOS configuration builds

declared
  activation   nixos laptop / home-manager alice   caisson: lib-overlays/home-manager/default.nix:860, topside-fixture: configs/nixos/laptop/default.nix:18
  registries   the caisson top                     caisson: lib-overlays/integrations/default.nix:4824
  toplevel     nixos laptop                        caisson: lib-overlays/nixos/default.nix:219, topside-fixture: configs/flake-parts/topside-fixture/default.nix:10

stages
  evaluation   1 check   the checks that only evaluate
```

### check

`check [<name>...] [--stage <stage>]... [--category <category>]...
[--system <system>] [--rerun-volatile | --no-run] [--require-features]`
builds the selected checks with `nix build`, from the derivations at
`caisson.manifest.outputs.checks.<system>.<name>`, so it depends on
nothing the flake publishes under `checks`. A check is selected when,
for each of the names, `--category`, and `--stage` that is given, it
matches a value given: its name, its category, or a stage
whose `select` returns true for its entry of the check record. With no
selector every check the record holds for the system is selected.
topside reads the record without evaluating any derivation, selects,
and evaluates the derivations of the selected checks alone.

Each check is reported as present, when its outputs were in the local
store already, as built, or as failed, with the `nix log` command that
shows why. The verb exits with status 1 when a check failed. `--stage`
also says whether the stage is certified: whether every check the stage
selects passed in this run. A check of the stage that the other
selectors leave out keeps the stage uncertified.

The examples below are the output for `tests/checks`, a project
without a flake whose checks build in seconds. Its caisson top is a
`structural` configuration. The examples run with
`TOPSIDE_CHECKS_NONCE=readme` and, unless the example sets it,
`TOPSIDE_CHECKS_PROBE=pass` (`tests/checks/default.nix`):

```
$ topside --file tests/checks check --stage quick
--file tests/checks   4 of 6 checks for x86_64-linux selected   (stage quick)

cheap           eval   present   /nix/store/y3zhnq50icl8wg4g01gyl3brxlra0g0x-topside-checks-cheap-readme
needs-feature   eval   skipped   needs topside-absent-feature, which the local Nix lacks
registries      eval   present   /nix/store/bgil4pjkzzlkq1nr6c50rdy3hsxn5yyq-registries
unbuilt         eval   built     /nix/store/mwzpyb4ah0z83fdmh7br8mrdpih5agfp-topside-checks-unbuilt-readme

every selected check passed; 1 check skipped
stage quick: not certified: needs-feature skipped
```

How each flag runs Nix:

| flags | what topside runs |
|---|---|
| none | `nix build --no-link --keep-going` on the checks whose outputs the local store lacks |
| `--no-run` | `nix build --no-link --max-jobs 0 --builders '' --keep-going`: Nix substitutes from the caches and builds nothing, locally or on a remote builder |
| `--rerun-volatile` | for each selected volatile check, `nix build --no-link --keep-going` on its inputs, then `nix build --no-link --option substitute false` on the check, with `--rebuild` when its output is valid in the local store; the other checks as with no flag |
| `--require-features` | nothing more: a check whose features the local Nix lacks fails instead of being skipped |

The validity of the outputs in the local store is read before and after
the builds with `nix-store --check-validity --print-invalid`, and the
system features of the local Nix with `nix config show
system-features`.

A check of a volatile category depends on something outside the build,
such as a network or a service. It is a fixed-output derivation whose
output is a pass marker and whose name carries the hash of the store
path of the program it runs, so Nix keeps a pass until the program
changes, and caches no failure. The check `probe` of `tests/checks` is
built that way by hand. Without
`--rerun-volatile` an earlier pass counts. With it, the check runs again
and must pass in this run: a pass writes the marker, or leaves the
marker that was there, and a failure writes nothing, so the marker of an
earlier pass stays in the store and the run counts the check as failed.

```
$ topside --file tests/checks check --stage online --rerun-volatile
--file tests/checks   1 of 6 checks for x86_64-linux selected   (stage online)

probe   online (volatile)   passed   /nix/store/hg0yhb755gwiip3whi3c8yfkxnvcixwp-topside-checks-probe-fq5gxg2xc2gss5mh223ww5srfl12mszy   run again; marker written

every selected check passed
stage online: certified
$ TOPSIDE_CHECKS_PROBE=fail topside --file tests/checks check --stage online --rerun-volatile
--file tests/checks   1 of 6 checks for x86_64-linux selected   (stage online)

probe   online (volatile)   failed   nix log /nix/store/srpfqxmf18fb8ijdw2fmrq85rja6hs1h-topside-checks-probe-fq5gxg2xc2gss5mh223ww5srfl12mszy.drv   the marker of an earlier pass stays in the store

failed: probe
stage online: not certified: probe failed
```

`--no-run` answers whether the selection already passes. Each check is
reported as present, fetched from a cache, or needing a build, and the
selection is certifiable when no check needs a build; the verb exits
with status 1 when a check needs a build. A volatile check whose marker neither the
local store nor a cache holds needs a build. `--no-run` refuses
`--rerun-volatile`.

```
$ topside --file tests/checks check --stage online --no-run
--file tests/checks   1 of 6 checks for x86_64-linux selected   (stage online)   --no-run: nothing is built

probe   online (volatile)   present   /nix/store/hg0yhb755gwiip3whi3c8yfkxnvcixwp-topside-checks-probe-fq5gxg2xc2gss5mh223ww5srfl12mszy

certifiable: every selected check is in the local store
stage online: certified
```

A check whose derivation requires a system feature the local Nix lacks,
as a NixOS test requires `kvm`, is skipped with a warning, and does not
fail the run. `--require-features` counts it as failed. `--no-run`
fetches it like any other check, since fetching needs no feature.

### upgrade

`upgrade [<dependency>...] [--updater <name>] [--arg <key> <value>]...
[--dry-run]` moves the named pinned dependencies of the caisson top, or
every dependency when none is named. It reads each dependency's pin
system and pin files from the record, as `dependencies` prints them,
and prints the pin system with the file that holds the refs and the
file that holds the revisions. Then it prints the plan, a row per
dependency: the updater, where the pin stands, where it goes, and the
route of the writer that moves it. Then the writers change the pin
files and print each change and the command that made it. `--dry-run`
stops after the plan and writes nothing.

An updater decides where a dependency goes next. `--updater` names the
updater of every dependency the command moves, and `--arg` passes it an
argument, repeated for more. The updater `native` moves a dependency the
way its pin system's tool does, along whatever the pin tracks: the flake
writer runs `nix flake update <name>`, and the npins writer runs `npins
update <name>`. Without `--updater` a dependency moves by the default
that `upgrades.<name>` of `mkLib` names for it, an updater name and its
arguments. The record holds that default at
`dependencies.<name>.upgrade`, with the position that declared it. A
dependency that `upgrades` leaves out moves natively. A row whose
updater the command line chose over another default ends with
`(command line; the default in mkLib is <updater>)`. The
plan reads where a native move goes by running the same tool against a
copy of the lock: `nix flake update --output-lock-file` into a
temporary file, and npins in lockfile mode on a copy of `sources.json`.

The examples below are the output for the caisson tops in
`tests/upgrade`, whose dependencies are local git repositories:

```
$ topside --flake . upgrade --dry-run
path:/base/flake?lastModified=1796202128&narHash=sha256-…   pins from flake   (refs in flake.nix, revisions in flake.lock)

source    updater   from                to                  by
alpha     native    v1.0.0  rev 864c…   v1.0.0  rev 864c…   (unchanged)
beta      native    rev d88b…           rev b40c…           nix flake update beta
caisson   native    rev 1048…           rev 1048…           (unchanged)
gamma     native    v1.0.0  rev d3a4…   v1.0.0  rev d3a4…   (unchanged)
$ topside --file default.nix upgrade beta
--file default.nix   pins from npins   (refs and revisions in npins/sources.json)

source   updater   from              to                by
beta     native    main  rev d88b…   main  rev b40c…   npins update beta
npins/sources.json  beta  main  rev d88b…  set to  main  rev b40c…
npins update beta
```

#### Shipped updaters

topside ships two updaters, `tag` and `release`.

`tag` picks the greatest tag of the dependency's git remote whose name
matches the argument `pattern`. The pattern is a regular expression as
`builtins.match` reads it, matched against the whole name, and greatest
is `builtins.compareVersions` order, so what a pattern selects is what
Nix calls the newest. It runs `git ls-remote --tags` against the remote
the dependency's url names, and answers with the commit a tag names,
the commit inside an annotated tag.

`release` picks the newest release of a `github:`, `gitlab:`, or
`sourcehut:` repository that is not a preview. It reads the releases API
of GitHub and GitLab, newest first. SourceHut has no releases API, so it
reads the tags of a SourceHut repository with `git ls-remote --tags`,
greatest version first. A release is a preview when the forge flags it
as a prerelease, a draft, or an upcoming release, or when its tag, in
lower case, matches the preview pattern. The default preview pattern
matches `rc`, `alpha`, `beta`, `pre`, `dev`, or `nightly` where no other
letter is next to it, and the argument `previewPattern` replaces it.
The arguments `prefix` and `upperBound` mean what npins'
`--release-prefix` and `--upper-bound` mean: a tag must start with the
prefix, and the version after the prefix and a leading `v` must be
lower than the bound. The token for the forge's API comes from
`$TOPSIDE_PASSWORD`.

Every argument of a shipped updater is data interpreted in a fixed way;
none names a program, a file to run, or a host. The host comes from the
dependency's url. The package installs the updaters as programs under
`libexec/topside`, with git, curl, and nix appended to their `PATH`.

```
$ topside --flake . upgrade alpha --updater tag --arg pattern '^v[0-9]+\.[0-9]+\.[0-9]+$'
path:/base/flake?lastModified=1796202128&narHash=sha256-…   pins from flake   (refs in flake.nix, revisions in flake.lock)

source   updater   from                to                  by
alpha    tag       v1.0.0  rev 864c…   v1.1.0  rev 97a5…   tag  (shipped with topside 0.1.0)   pattern "^v[0-9]+\\.[0-9]+\\.[0-9]+$"
flake.nix  alpha.url  git+file:///base/alpha?ref=v1.0.0  set to  git+file:///base/alpha?ref=v1.1.0
nix flake lock  alpha rev 97a5…
$ topside --file default.nix upgrade alpha --updater tag --arg pattern '^v[0-9]+\.[0-9]+\.[0-9]+$'
--file default.nix   pins from npins   (refs and revisions in npins/sources.json)

source   updater   from                to                  by
alpha    tag       v1.0.0  rev 864c…   v1.1.0  rev 97a5…   tag  (shipped with topside 0.1.0)   pattern "^v[0-9]+\\.[0-9]+\\.[0-9]+$"
npins/sources.json  alpha  v1.0.0  rev 864c…  set to  v1.1.0  rev 4cab…  frozen
npins add git file:///base/alpha --forge none --name alpha --at v1.1.0 --frozen
```

npins records the tag object of an annotated tag as the revision, so
`rev 4cab…` is the tag object of `v1.1.0` and `rev 97a5…` the commit
inside it.

#### The updater contract

An updater is a program. It reads a JSON request on its standard input:

```json
{ "name": "colmena",
  "identity": { "url": "github:zhaofengli/colmena/v0.4.0", "ref": "v0.4.0", "rev": "0c9a…", "hash": "sha256-…" },
  "args": { "pattern": "^v[0-9]+\\.[0-9]+\\.[0-9]+$" } }
```

It writes a JSON answer on its standard output, the ref it chose and the
full revision that ref resolves to, `{ "ref": "v0.5.1", "rev": "6b21…" }`,
or exits nonzero with its reason on its standard error, which the plan
prints. It does not write the repository, compute hashes, or build
anything. It runs in a cleared environment: `PATH`, `TOPSIDE_HOST`, the
host the dependency is fetched from, the credential for that host
(below), and the variables of the caller's environment that say how to
reach the network, the proxies (`https_proxy` and its kin) and the
certificate bundles (`SSL_CERT_FILE`, `NIX_SSL_CERT_FILE`,
`CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`).

#### Installed updaters

An updater name resolves against the updaters file first, then against
`tag` and `release`; `native` runs no program. The updaters file is
`$XDG_CONFIG_HOME/topside/updaters`, by default
`~/.config/topside/updaters`. It is a JSON object from each updater
name to the absolute path of the program that runs under that name:

```json
{ "hydra": "/nix/store/…-hydra-updater/bin/hydra-updater" }
```

A name in the file replaces a shipped updater of the same name, and
the file cannot map `native`. A dependency whose updater no name
resolves to is refused with the entry that would install it:

```
source    updater   from                        to          by
nixpkgs   hydra     nixos-unstable  rev 8a1c…   (not run)   no updater named hydra is installed here
  programs.topside.updaters.hydra = <package>;   in the home-manager configuration, or the same name in ~/.config/topside/updaters
```

The home-manager module of this flake, `topside/topside` in the module
registry of its `mkLib` and the file `modules/homeManager/topside`,
installs topside and writes the updaters file:

```nix
programs.topside = {
  enable = true;
  updaters.hydra = pkgs.callPackage ./hydra-updater { };
};
```

Each package's main program, `lib.getExe`, is the program the file maps
the name to. A user without home-manager writes the file by hand.

`programs.topside.shellAlias = "cts";` adds the shell alias `cts` for
`topside` to `home.shellAliases`, so interactive shells run topside as
`cts`. Without home-manager, the line `alias cts=topside` in the shell's
configuration does the same.

#### Credentials

topside gives an updater the credential Nix would use to fetch its
dependency, for the host of that dependency alone, and keeps no
credentials. It reads the credential when the updater runs:

| dependency url | credential |
|---|---|
| `github:`, `gitlab:`, `sourcehut:` | the entry for the host in the `access-tokens` setting, as `nix config show access-tokens` reports it |
| an https url that is not a git repository | the entry for the host in the file the `netrc-file` setting names |
| `git+https`, an https git remote | what `git credential fill` returns for the host |
| `git+ssh`, an ssh git remote | the ssh agent |

The environment of an updater holds, beside `PATH`, the network
variables and `TOPSIDE_HOST`:

- `TOPSIDE_USERNAME` and `TOPSIDE_PASSWORD`, the credential: for a forge
  token the username `x-access-token` (`oauth2` for GitLab) and the
  token;
- `GIT_CONFIG_COUNT` with a git configuration that resets every
  credential helper and sets one for `https://<host>` alone, which
  prints `TOPSIDE_USERNAME` and `TOPSIDE_PASSWORD`, so a plain `git
  ls-remote` authenticates to that host and no other;
- `GIT_CONFIG_NOSYSTEM=1` and `GIT_TERMINAL_PROMPT=0`;
- `SSH_AUTH_SOCK` for an ssh remote, which serves whatever keys the
  agent holds.

An updater reaches the network the way the caller does. It receives the
proxy variables of the caller's environment (`http_proxy`,
`https_proxy`, `all_proxy`, `no_proxy` and their upper-case forms) and
the certificate bundles, and the proxy settings git applies for the
caller (`http.proxy`, `http.proxyAuthMethod`, and either of them for a
url, `http.<url>.proxy`) as further `GIT_CONFIG_COUNT` entries. topside
reads those with `git config --get-regexp` and passes no other git
setting, so a credential helper or any other setting in the git
configuration of the caller stays out. A proxy url may hold a username
and password. Those are a credential for the proxy, which every updater
needs to reach any host, so passing it gives an updater no access to a
host it was not named for.

No token or password for another host is in the environment. The
writer's relock runs the pin system's tool in the caller's environment,
where `nix flake lock` reads the same settings.

#### The writers

A move of the revision alone keeps the ref. The flake writer moves a
ref by setting the url of the input in `flake.nix` and running `nix
flake lock`. It renders the url of the input as `nix flake metadata`
records it and as the url with the new ref, each with
`builtins.flakeRefToString`. It replaces the url where `flake.nix`
writes it as that string literal exactly once, and otherwise refuses,
naming the input and the string. An answer that keeps the ref and names
another revision is written into the lock alone, with `nix flake lock
--override-input`. The npins writer adds the pin again at the chosen tag
with `--frozen`, so `npins update` leaves it alone. Under npins,
`release` is npins' release tracking: a pin that tracks releases with
the prefix and bound asked for is updated with `npins update`, and any
other pin is added again as release-tracked. A writer that finds the
lock resolved the ref to another revision than the updater saw puts the
pin files back as they were and fails: the ref moved between the plan
and the write.

A dependency whose updater is not installed, fails, or answers a move
its writer cannot make is refused, and then nothing is written and the
verb exits with status 1. A dependency whose record holds no
`upgrade` has no default, and without `--updater` it is refused too. A flake input that
follows another input has no lock entry, so it is listed and moves with
the input it follows. `upgrade` refuses `--override-input`, which
replaces an input for an evaluation, not in the pin files, and it
writes only a flake that is a directory on this machine.

## Errors

topside exits with status 1 when no manifest is at an attribute path,
when a path under a value does not exist, when an evaluation waits for
an arg of a deferred configuration that topside lacks, and when nix
fails. When nix fails it prints the error nix printed, and otherwise a
message that topside writes. A usage error exits with status 1 and names the
flag or argument at fault. `check` exits with status 1 when a check
failed, and under `--no-run` when a check needs a build. `upgrade`
exits with status 1 when it names a dependency the caisson top lacks,
when a dependency was refused, and when a writer's tool fails.

## Tests

`cargo test` runs the unit tests: the JSON parser, the quoting of names,
the parsing of attribute paths and arguments, and the text of each verb
formatted from the data captured in `tests/data`. `nix flake check` builds
the package, which runs the unit tests, and checks the formatting.

The flake check `home-manager-module` evaluates a home-manager
configuration with the home-manager module of topside and an updater
installed under a name, and checks the updaters file it writes.

`tests/golden.sh` runs the built package against the fixture flake for
every verb, as text and as JSON, and compares the output with
`tests/golden`. It also reads `tests/shapes.nix`, the shapes of an
export record, `tests/profiles.nix`, the profile adapters of
home-manager configurations, and `tests/deferred.nix`, a deferred configuration whose
discovery program is built from the nixpkgs the fixture pins. `tests/golden.sh --update` rewrites the golden files and
the captures in `tests/data`. Arguments `--override-input <input> <ref>`
are passed to every run, so the fixture can be read on another caisson:

```console
$ tests/golden.sh --override-input caisson github:nix-caisson/caisson
```

`tests/check.sh` runs `check` on `tests/checks` and builds into the
local Nix store. It names its checks with a fresh nonce, so each run
starts from checks no store holds. It checks what each run prints, its
exit status, and with `nix path-info` whether the outputs are valid:
`--no-run` on a built and an unbuilt check, a check skipped for a
missing feature and failed with `--require-features`, and a volatile
check that fails with no marker, passes, counts as passed while its
marker is there, fails again while the marker stays, and passes again.

`tests/upgrade.sh` runs `upgrade` on temporary copies of the caisson tops
in `tests/upgrade`: a flake, and a flakeless caisson top whose pins
npins keeps. Their dependencies are local git repositories the script
creates, with commits of fixed dates so their revisions are the same on
every run, and moves on before running topside. It compares what each
run prints with `tests/golden/upgrade-*.txt` and checks the pin files
the run wrote, or left alone under `--dry-run` and a refusal. Each
caisson top declares `upgrades`: alpha moves by `tag` with a pattern
under the flake and by `release` under npins, so the runs without
`--updater` read the defaults, and a run with `--updater` marks the
override. The cases
cover native moves and `tag` under each pin system, `release`
under npins and, on a forge whose answers are files the script writes,
under a flake, a url that `flake.nix` writes twice, a pattern no tag
matches, and an argument an updater does not take. Updaters the
script installs in a temporary updaters file cover a tag that moved
between the answer and the write, under each pin system, with the pin
files checked to be put back, and the environment an updater receives,
checked to hold the token for the host of its dependency and no token
of another host, and to give `git credential fill` a password for that
host alone. The environment case also runs topside behind a proxy, and
checks that the updater receives the proxy variable and the git proxy
setting of the caller and no other git setting. The release updater
reads the forge from `$TOPSIDE_TEST_FORGE_API`, which replaces the API
base for a test; topside passes it on and then passes no credential.
It needs
git, jq, and npins on the `PATH`:

```console
$ nix shell --inputs-from . 'nixpkgs#npins' 'nixpkgs#jq' -c tests/upgrade.sh
```

## License

MIT. See [LICENSE](LICENSE).

Despite the org name, topside is an independent project, not
affiliated with or endorsed by the NixOS Foundation. Nix and NixOS
are trademarks of the NixOS Foundation.
