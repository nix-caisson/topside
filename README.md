# topside

topside is the command-line tool for projects that use
[caisson](https://github.com/nix-caisson/caisson). A project that uses
caisson evaluates its outermost configuration with
`mkTopConfiguration` in its `flake.nix` or `default.nix`, and caisson
calls that configuration the top configuration. It publishes a manifest for
each library, package set, and configuration it builds. A manifest is
an attribute set that records the project and file a library, package
set, or configuration came from, the modules and overlays it selected,
its registries, and the outputs it published. topside reads
those manifests with `nix eval --json` and prints what they say. It
also builds the checks the top configuration lists, with `nix build`, and
moves the pinned dependencies with the tools of their pin systems,
`nix flake` and npins.

The [topside reference](https://nix-caisson.org/docs/reference/topside.html)
on the caisson site describes every command, with output from the
site's example projects, and how topside finds a project.

## Commands

A command is a noun and a verb: `topside configuration tree`,
`topside option show`. `list` prints a collection, `show` prints one
thing in full, and `tree` prints nested configurations as a tree;
these change nothing. `build` builds derivations, and `upgrade` moves pins
and writes the pin files.

| Command | What it does |
|---|---|
| `configuration tree [<path>]` | draws the nested configurations as a tree, with the names each is published under |
| `manifest show [<path>]` | prints every field of a manifest, each cut short |
| `ancestor list [<path>]` | prints the chain of manifests above a manifest, outermost first |
| `dependency list [<path>]` | prints the dependencies, their pins, and the source tree |
| `dependency upgrade [<dependency>...]` | moves pinned dependencies and writes the pin files |
| `export list [<path>]` | prints the export record: each configuration's name in `configurations.<integration>.<name>`, and the names derived from it, such as `nixosConfigurations.<name>` |
| `history show [<path>]` | prints the events of a manifest's history |
| `selection show [<path>]` | prints the applied module selection and its default |
| `ecosystem list [<path>]` | prints the source of each ecosystem, such as nixpkgs |
| `tag list [<path>]` | prints the tags of each child configuration, taken from its declaration without evaluating it |
| `pkgset list [<path>]` | prints the package configs and the one selected |
| `namespace show [<path>]` | prints the names of `lib.caisson`, and of `lib.caisson-core`, which `lib.caisson` mirrors |
| `value show <path> <value path>` | prints a path under a manifest's value as JSON |
| `option list <path> [<substring>]` | lists the options whose path holds the substring |
| `option show <path> <option path>` | prints an option in full |
| `package show <set path> <package>` | prints how a package of a package set was made |
| `profile list [<path>]` | prints the Nix profiles of a configuration |
| `check list` | lists the checks of the top configuration for a system |
| `check build [<name>...]` | builds the selected checks |

`topside --help` lists the commands, `topside <noun>` lists the verbs
of a noun, and `topside <noun> <verb> --help` describes a command.

## Installing

topside is a Rust program with no dependencies. topside aligns columns
by counting characters, so a name with characters that a terminal draws
two columns wide, such as `"日本語"`, shifts the rest of its row.
topside runs `nix` for every evaluation, with the `nix-command` and
`flakes` experimental features turned on for each call, and
`dependency upgrade` runs `npins` for npins pins. The package appends the `nix` and `npins` of its nixpkgs to
the `PATH`, so the versions on the caller's `PATH` come first.

With flakes enabled, from the directory of a top configuration or any
directory inside it:

```console
$ nix run github:nix-caisson/topside -- configuration tree
```

The flake publishes the program as `packages.<system>.topside` and
`packages.<system>.default`.

A caisson project that lists topside in `projects` applies topside's
package overlay `default` by default, so its package sets hold the
program as `pkgs.topside.topside`:

```nix
projects = dependencies: {
  inherit (dependencies) caisson topside;
};
```

Another package set gets it from the overlay that the flake publishes
as `overlays.default`, where `topside` is the flake:

```nix
pkgs = import nixpkgs {
  inherit system;
  overlays = [ topside.overlays.default ];
};
```

The program is then `pkgs.topside.topside`.

The home-manager module of this flake, the file
`modules/homeManager/topside`, installs topside. The `mkLib` of this
flake registers it as `modules.homeManager.topside`, and a project
that lists topside in `projects` refers to it as
`modules.homeManager."topside/topside"`. `programs.topside.updaters` installs updater
programs for `dependency upgrade` under names, and
`programs.topside.shellAlias` adds a shell alias for `topside`:

```nix
programs.topside = {
  enable = true;
  shellAlias = "cts";
  updaters.hydra = pkgs.callPackage ./hydra-updater { };
};
```

With `shellAlias = "cts"`, interactive shells run `cts configuration
tree` as `topside configuration tree`. Without home-manager, the line
`alias cts=topside` in the shell's configuration does the same.

## Tests

`cargo test` runs the unit tests: the JSON parser, the quoting of names,
the parsing of attribute paths and arguments, the help of each command,
and the text of each command formatted from the data captured in
`tests/data`. `nix flake check` builds the package, which runs the unit
tests, and checks the formatting.

The flake check `home-manager-module` evaluates a home-manager
configuration with the home-manager module of topside, an updater
installed under a name, and the shell alias `cts`, and checks the
updaters file it writes, the package it installs, and the alias.

The flake check `self-out-path` runs `tests/self-out-path.sh`, which
fails when a Nix file refers to the source tree through `self`, as
`self.outPath` or `self + "/..."`. Code refers to the tree through path
values relative to the file, such as `../../../tests/dependencies`.

`tests/golden.sh` runs the built package against the fixture flake in
`tests/fixture` for every command, as text and as JSON, and compares
the output with `tests/golden`. The fixture is a flake-parts top
configuration holding the NixOS configuration `laptop`, with the home-manager
configuration `alice` nested in `laptop`. The script also evaluates these
files:

- `tests/shapes.nix`, the shapes of an export record and a namespace
  record;
- `tests/dependencies.nix`, dependencies without a pin and npins pins
  that `NPINS_OVERRIDE_<name>` replaced;
- `tests/profiles.nix`, the profile adapters of home-manager
  configurations;
- `tests/check-records.nix`, a check whose entry caisson refuses
  beside a check it does not, and categories that nested
  configurations declare;
- `tests/deferred.nix`, a deferred configuration whose discovery
  program is built from the nixpkgs the fixture pins;
- `tests/libs.nix`, composed libraries built from the caisson the
  fixture locks, one of them with pins that throw;
- `tests/tags.nix`, a hand-written manifest whose child configurations
  throw when they are evaluated, for `tag list`, which takes their tags
  from their declarations;
- `tests/selections.nix`, a hand-written manifest whose selection
  records name files with a project, with a null project, and without
  a project;
- `tests/checks`, the top configuration that `tests/check.sh` builds;
- `tests/refused.nix`, a top configuration built from the caisson the
  fixture locks, with a NixOS configuration that caisson refuses.

`tests/golden.sh --update` rewrites the golden files and the captures
in `tests/data` from the runs. Arguments `--override-input <input>
<ref>` are passed to every run that evaluates the fixture flake, so
the fixture can be evaluated against another caisson. The runs that
evaluate a file with `--file` get no override:

```console
$ tests/golden.sh --override-input caisson github:nix-caisson/caisson
```

The golden files match on the caisson revision the fixture's lock pins
and on caisson's main branch alike. Before comparing, the script replaces what
differs between caisson revisions and is not what a case checks: the
file and line of a position in the sources of caisson and caisson-core,
the number of names in `lib.caisson` and `lib.caisson-core` that a
manifest summary counts, and whether a dependency is overridden. The fixture's case of
`namespace show` compares the namespaces the fixture determines. The
case `dependencies-overridden` keeps the override marks: it evaluates the
fixture with its `spare` input replaced by the flake in
`tests/override-spare`, and with no other override. The case
`dependencies-npins-overridden`, evaluated from `tests/dependencies.nix`,
keeps them too.

`tests/check.sh` runs `check build` on `tests/checks` and builds into
the local Nix store. It names its checks with a fresh nonce, so each
run starts from checks no store holds. It checks what each run prints,
its exit status, and with `nix path-info` whether the outputs are
valid: `--no-run` on a built and an unbuilt check, a check skipped for
a missing feature and failed with `--require-features`, and a volatile
check that fails with no marker, passes, counts as passed while its
marker is there, fails again while the marker stays, and passes again.

`tests/upgrade.sh` runs `dependency upgrade` on temporary copies of the
top configurations in `tests/upgrade`. One is a flake, one is a flakeless
top configuration whose pins npins keeps, one is a flakeless top configuration
whose pins `pins.flake-compat` reads from a flake.lock, one is a flake
with a `path` input, and one is a flakeless top configuration whose pins
`pins.flake` takes from that flake's inputs. The one whose pins
`pins.flake-compat` reads lies in a subdirectory of its root, which
holds the flake.lock. The script
runs topside on it from another directory. The flake also holds a
dependency without a pin. A run of every dependency leaves that
dependency out, and topside refuses a run that names it. The pinned
dependencies of the top configurations are local git repositories that the
script creates and moves on before running topside, except the `path`
input, a local directory whose files the script changes. Their commits have
fixed dates, so their revisions are the same on every run. The script
compares what each run prints with `tests/golden/upgrade-*.txt` and
checks the pin files the run wrote, or left alone under `--dry-run`
and a refusal. The flake and the npins top configuration declare `upgrades`:
alpha moves by `tag` with a pattern under the flake and by `release`
under npins, so the runs without `--updater` use the defaults, and a
run with `--updater` marks the override. The cases cover native moves and `tag`
under each pin system, `release` under npins and, on a forge whose
answers are files the script writes, under a flake, a url that
`flake.nix` writes twice, a pattern no tag matches, an argument an
updater does not take, a `path` input that moves by its narHash, a
dependency named twice, a flake in the Nix store, a `pins.flake` pin
with no directory, and a flake with no flake.lock, which `dependency
list` and `--dry-run` leave without one. Updaters the script installs in a temporary
updaters file cover a tag that moved between the answer and the write,
under each pin system, with the pin files checked to be put back, and
the environment an updater receives, checked to hold the token for the
host of its dependency and no token of another host, and to give `git
credential fill` a password for that host alone. The environment case
also runs topside behind a proxy, and checks that the updater receives
the proxy variable and the git proxy setting of the caller and no
other git setting. The release updater takes the forge API base from
`$TOPSIDE_TEST_FORGE_API`, which replaces the default base for a test;
topside passes it on and then passes no credential. It needs git, jq,
and npins on the `PATH`:

```console
$ nix shell --inputs-from . 'nixpkgs#npins' 'nixpkgs#jq' -c tests/upgrade.sh
```

## License

MIT. See [LICENSE](LICENSE).

Despite the org name, topside is an independent project, not
affiliated with or endorsed by the NixOS Foundation. Nix and NixOS
are trademarks of the NixOS Foundation.
