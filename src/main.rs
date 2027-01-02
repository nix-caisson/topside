// SPDX-License-Identifier: MIT
//
// topside: inspect a flake that uses caisson from the terminal. A
// command is a noun and a verb. Every command evaluates the
// published manifest with one `nix eval --json` and prints what the
// record already says; `check build` also builds the checks the record
// lists, and `dependency upgrade` moves the pinned dependencies.

mod checks;
mod credentials;
mod deferred;
mod eval;
mod format;
mod json;
mod nix;
mod pins;
mod remote;
mod updaters;
mod upgrade;

use deferred::Layer;
use eval::{Arg, Failure, Source, Top};
use format::{Ctx, HistoryOptions};
use json::Json;
use std::process::ExitCode;

/// The part of `topside --help` before the commands.
const USAGE_HEAD: &str = "\
topside: inspect a flake that uses caisson from the terminal

usage: topside <top-configuration> [<global options>] <noun> <verb> [<argument>...]

<top-configuration>   [--flake <ref> | --file <path>] [--attr <path>]
<global options>      [--json] [--override-input <input> <ref>]...
                      [--discover-deferred]

<top-configuration> stands for the options that choose the top configuration,
or, with --file, the library or package set whose manifest topside uses.
--flake evaluates the flake's caisson.manifest output; --file evaluates
the file and finds the manifest it carries. With neither, the top
configuration is the flake in the nearest directory upward that holds a
flake.nix, and where none does, the default.nix of the current directory. --attr selects an
attribute of the file first.

<global options> stands for the options every command takes.
--override-input goes with a flake: it is passed to nix and may be
repeated. topside refuses it with --file, and refuses a name that is not
an input of the flake. --json prints the data the command read, as JSON. --discover-deferred is described below.

A <path> is the attribute path of a manifest under the manifest of the
top configuration, such as children.system.x86_64-linux.children.nixos.laptop.
A name the top configuration publishes, as configuration tree prints it, is a
path too: configurations.nixos.laptop, and nixosConfigurations.laptop
derived from it, name the configuration published under those names.
The names after a published name are the names of its
child configurations, a name per level of nesting: deployment.web is the
child web of deployment. No path, or `.`, is the top configuration.

A deferred configuration waits for args a deployment tool supplies after
the flake is evaluated. topside finalizes it with the args it cached
earlier and those its discovery program prints, which win over the
cached ones. --discover-deferred runs the configuration's discovery
program, which may reach a state store and the network, and caches the
args the configuration marks cacheable, readable by you alone, under
$XDG_CACHE_HOME/topside.

A command is a noun and a verb. list prints a collection, show prints
one thing in full, and tree prints nested configurations as a tree;
these change nothing. build builds derivations with nix build, and upgrade
moves pins and writes the pin files.
";

/// A command: its noun and verb, the query that computes its data and
/// names it inside topside, the fewest positional arguments it needs
/// and the most it takes, its arguments as its usage writes them, and
/// what it prints, a line each, as `topside --help` lists it.
struct Spec {
    noun: &'static str,
    verb: &'static str,
    key: &'static str,
    needed: usize,
    most: usize,
    args: &'static str,
    summary: &'static [&'static str],
}

/// The commands, a noun's commands together.
const COMMANDS: &[Spec] = &[
    Spec {
        noun: "configuration",
        verb: "tree",
        key: "tree",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the nested configurations, drawn as a tree"],
    },
    Spec {
        noun: "manifest",
        verb: "show",
        key: "record",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["every field of the manifest's record, each cut short"],
    },
    Spec {
        noun: "ancestor",
        verb: "list",
        key: "ancestors",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the chain of ancestors, outermost first, and the nearest of each integration"],
    },
    Spec {
        noun: "dependency",
        verb: "list",
        key: "dependencies",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the dependencies, their pins, and the source tree"],
    },
    Spec {
        noun: "dependency",
        verb: "upgrade",
        key: "upgrade",
        needed: 0,
        most: usize::MAX,
        args: "[<dependency>...]",
        summary: &["move pinned dependencies; --updater, --arg, --dry-run"],
    },
    Spec {
        noun: "export",
        verb: "list",
        key: "exports",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the export record"],
    },
    Spec {
        noun: "history",
        verb: "show",
        key: "history",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the events of the manifest's history"],
    },
    Spec {
        noun: "selection",
        verb: "show",
        key: "selections",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the applied module selection and its default"],
    },
    Spec {
        noun: "ecosystem",
        verb: "list",
        key: "ecosystems",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the source of each ecosystem, such as nixpkgs"],
    },
    Spec {
        noun: "tag",
        verb: "list",
        key: "tags",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the tags of each child configuration, taken from its declaration"],
    },
    Spec {
        noun: "pkgset",
        verb: "list",
        key: "pkgsets",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the package configs visible and the config selected"],
    },
    Spec {
        noun: "namespace",
        verb: "show",
        key: "namespace",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the names of lib.caisson, and of lib.caisson-core, which it mirrors"],
    },
    Spec {
        noun: "value",
        verb: "show",
        key: "value",
        needed: 2,
        most: 2,
        args: "<path> <value path>",
        summary: &["a path under the manifest's value, as nix eval --json prints it"],
    },
    Spec {
        noun: "option",
        verb: "list",
        key: "options",
        needed: 1,
        most: 2,
        args: "<path> [<substring>]",
        summary: &["the options whose path holds the substring"],
    },
    Spec {
        noun: "option",
        verb: "show",
        key: "option",
        needed: 2,
        most: 2,
        args: "<path> <option path>",
        summary: &["an option: documentation, value, declarations, definitions"],
    },
    Spec {
        noun: "package",
        verb: "show",
        key: "package",
        needed: 2,
        most: 2,
        args: "<set path> <package>",
        summary: &["how a package of a package set was made"],
    },
    Spec {
        noun: "profile",
        verb: "list",
        key: "profiles",
        needed: 0,
        most: 1,
        args: "[<path>]",
        summary: &["the Nix profiles of a configuration and what sets each"],
    },
    Spec {
        noun: "check",
        verb: "list",
        key: "checks",
        needed: 0,
        most: 0,
        args: "[--system <system>]",
        summary: &["the checks of the top configuration for a system"],
    },
    Spec {
        noun: "check",
        verb: "build",
        key: "check",
        needed: 0,
        most: usize::MAX,
        args: "[<name>...]",
        summary: &[
            "build the selected checks; --stage, --category,",
            "--rerun-volatile, --no-run, --require-features",
        ],
    },
];

/// The name of a command as a user types it: `option show`.
fn command_name(spec: &Spec) -> String {
    format!("{} {}", spec.noun, spec.verb)
}

/// Lines of commands, each a head and the lines of its summary: the
/// summaries start in one column, three spaces after the widest head.
fn command_lines(rows: &[(String, &[&str])]) -> String {
    let width = rows
        .iter()
        .map(|(head, _)| head.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (head, summary) in rows {
        for (i, line) in summary.iter().enumerate() {
            let shown = if i == 0 { head.as_str() } else { "" };
            let pad = width - shown.chars().count();
            out.push_str(&format!("  {shown}{}   {line}\n", " ".repeat(pad)));
        }
    }
    out
}

/// `topside --help`: the usage, then the commands, a noun's commands
/// together.
fn usage() -> String {
    let rows: Vec<(String, &[&str])> = COMMANDS
        .iter()
        .map(|spec| {
            (
                format!("{} {}", command_name(spec), spec.args),
                spec.summary,
            )
        })
        .collect();
    format!(
        "{USAGE_HEAD}\ncommands:\n{}\n`topside <noun>` lists the verbs of a noun, and `topside <noun> <verb> --help`\ndescribes a command.\n",
        command_lines(&rows)
    )
}

/// The usage of a noun, which `topside <noun>` prints: its verbs.
fn noun_usage(noun: &str) -> String {
    let rows: Vec<(String, &[&str])> = COMMANDS
        .iter()
        .filter(|spec| spec.noun == noun)
        .map(|spec| (format!("{} {}", spec.verb, spec.args), spec.summary))
        .collect();
    format!(
        "usage: topside <top-configuration> [<global options>] {noun} <verb> [<argument>...]\n\nverbs of {noun}:\n{}\n`topside {noun} <verb> --help` describes a command.\n",
        command_lines(&rows)
    )
}

/// The help of a command, by its key.
fn command_help(key: &str) -> Option<&'static str> {
    Some(match key {
        "tree" => {
            "\
usage: topside <top-configuration> [<global options>] configuration tree [<path>] [--paths]

Draws the configurations nested in the configuration whose manifest is
at the attribute path as a tree. With no path, it draws the
configurations nested in the top configuration. The first line is the root:
the top configuration's name, its integration in parentheses, and the flake
reference or the --file path that names it. With a path, the root is
the configuration at the path. A path that names a system draws that
system as the root, and the configurations evaluated for it carry it
in their parentheses.

Each configuration is a line under its parent, joined to it by the
connectors ├──, └──, and │. A line holds the name, then the integration
and the system the configuration is evaluated for in parentheses. A
configuration evaluated for no system shows its integration alone. The
names the configuration is published under, taken from the exportRecord
of the top configuration, follow in a column aligned across the tree: its
name in configurations.<integration>.<name> first, then the names in
the outputs derived from it, such as nixosConfigurations.<name>. A
configuration that is not published shows the first name of the
nearest configuration above it that is, followed by the names of the
configurations between.

--paths adds the attribute path of each manifest, which the other
commands take, as a further aligned column.

A deferred configuration ends its line with where its args came from,
and its child configurations follow it. A configuration whose
evaluation waits for an arg topside lacks ends its line as blocked on
that arg, and a configuration that fails with another error as failed.
A configuration that caisson refuses ends its line as failed, with the
refusal. --discover-deferred finds the args first.

The package configs are not drawn; pkgset list prints them. --json
prints the data the command read: the tree, the export record of the
top configuration, and, when the tree starts at the top configuration,
its package configs.
"
        }
        "record" => {
            "\
usage: topside <top-configuration> [<global options>] manifest show [<path>]

Prints every field of the manifest's record on a separate line. A
field holding manifests prints each by its short name, such as lib,
system x86_64-linux, or nixos laptop (x86_64-linux), and --json prints
the kind, the attribute path, and the integration of each. A field
another command prints in full is cut to its names or a count, marked
with that command.
"
        }
        "ancestors" => {
            "\
usage: topside <top-configuration> [<global options>] ancestor list [<path>]

Prints the manifest's ancestors, outermost first, and the nearest
ancestor of each integration, as the record holds them.
"
        }
        "dependencies" => {
            "\
usage: topside <top-configuration> [<global options>] dependency list [<path>]

Prints the pin system and its files, the root, and each pinned
dependency with its default updater, url, revision, and narHash. The
root is the project's source tree, such as self of a flake. It prints
as the location its path records, or as its store path when the root
records no location. For a library built without a root, such as one
composed inside a test, the root row prints (no root). The project declares the dependencies and the
root in its call to mkLib, and topside reads them from the manifest of
the library that the configuration at the attribute path runs on. A
default updater that upgrades.<name> of mkLib names is followed by its
arguments and the file and line number that declared it. A dependency
without a pin, such as a path, prints as (no pin), and no pin system
moves it.

A pin overridden for this evaluation carries a note that says what
replaced it. For a flake input, the note names a source that differs
from the lock, such as one that --override-input names. For an npins
pin, the note names the variable NPINS_OVERRIDE_<name>.

The url, follows, or overridden of a pin that throws when it is
evaluated prints as «error». Under the table, topside prints the error of each
such pin, once per message, with the names of the dependencies whose
pins throw it.
"
        }
        "exports" => {
            "\
usage: topside <top-configuration> [<global options>] export list [<path>]

Prints the export record: each published name, the manifest it came
from, the notes, and the positions of the code that named it. caisson
publishes each configuration in configurations.<integration>.<name>,
and those names come first. The outputs that upstream tools use, such
as nixosConfigurations.<name>, are derived from configurations, and
each of their names follows with the name in configurations it is
derived from.
"
        }
        "history" => {
            "\
usage: topside <top-configuration> [<global options>] history show [<path>]
               [--ancestors] [--recursive]
               [--operation <registry|layer|declaration>]

Prints the events whose manifest is the manifest at the attribute path,
each with its operation, key, and origin. --ancestors prints the blocks of its ancestors
first, from the outermost manifest down. --recursive adds the blocks of the manifests
of the configurations nested in the configuration, at any depth.
--operation keeps the events of the operation given. A configuration
that caisson refuses fails with the refusal.
"
        }
        "selections" => {
            "\
usage: topside <top-configuration> [<global options>] selection show [<path>]

Prints the libOverlayImports selection that the manifest records, which
names the lib overlays mkLib applies, when the manifest records one.
Then it prints the applied moduleImports and how it came to be (the
default, the default appended to, or a reset), the default selection the
configuration gets with the level and file that added each entry, and
what the configuration adds to the defaults of its descendants, each
addition with the option that adds it: caisson.forChildren,
caisson.forNearestChildren, or caisson.forDirectChildren. A
configuration that caisson refuses fails with the refusal.
"
        }
        "ecosystems" => {
            "\
usage: topside <top-configuration> [<global options>] ecosystem list [<path>]

Lists the source of each ecosystem the configuration is built from, such
as nixpkgs, NixOS, home-manager, and the nixpkgs library, with the
pinned revision of the source and how the source was chosen. For
nixpkgs, it also prints the names of the package set's libraries that
come from the nixpkgs source, as many as fit on the line, with their
count. A pin field that does not evaluate prints as «error», as in
dependency list.
"
        }
        "tags" => {
            "\
usage: topside <top-configuration> [<global options>] tag list [<path>]

Lists the child configurations that the configuration named by the
attribute path declares, by integration and name, with the tags of each.
With no path, it lists the children of the top configuration. The tags are
taken from the declaration of each child, the inputs of its evaluation,
which the configuration's manifest records as childDeclarations, so no
child is evaluated. A path that names a system lists the children
evaluated for that system, with their declarations from the
configuration the system stands under. A child evaluated per system has
a line for each system. A child that its parent declares as a deferred
configuration, such as a NixOps4 composite or a member of one, shows as
(no declaration): the parent records no declaration for it. So does a
child whose manifest records none.
"
        }
        "pkgsets" => {
            "\
usage: topside <top-configuration> [<global options>] pkgset list [<path>]

Prints the package configs visible at the manifest, their systems and
overlays, and the package config the manifest runs on with the level
that selected it.
"
        }
        "namespace" => {
            "\
usage: topside <top-configuration> [<global options>] namespace show [<path>]

Prints the names of lib.caisson in the lib the manifest runs on, names
only. It also prints the names of lib.caisson-core, which lib.caisson
mirrors under the same names. Module configurations, package sets, and
the lib record the names; topside refuses a manifest that records none.
"
        }
        "value" => {
            "\
usage: topside <top-configuration> [<global options>] value show <path> <value path>

Prints <value path> under the manifest's value as nix eval --json prints
it. The attribute path `.` is the top configuration. The value of a module system evaluation result holds
config and options; the value of a package set is the set.
"
        }
        "options" => {
            "\
usage: topside <top-configuration> [<global options>] option list <path> [<substring>]
               [--describe]

Lists the options of the evaluation result whose path holds the substring, each
with its type, the file and line number that declare it, and the
declaration event whose module, with its imports, holds that file.
--describe matches descriptions too. No option value is forced.
"
        }
        "option" => {
            "\
usage: topside <top-configuration> [<global options>] option show <path> <option path>

Prints an option: its type, default, example, and description, its merged
value, where it is declared and where it is defined, with the highest
priority named as the lib of the evaluation result names it.
"
        }
        "package" => {
            "\
usage: topside <top-configuration> [<global options>] package show
               pkgSets.<config>.children.nixpkgs.<system> <package>

Prints how the package at the attribute path <package> of the set was
made: the steps from the last override down to the callPackage, each
with the names it touched and its position, and at the bottom the
function's file, the package set it was called in, and the arguments it
took from the call's scope: the package set, or a scope in it such
as python3Packages. The package config keeps a traced copy of the set, which
records the callPackage and override steps, and topside takes the chain
from that copy. topside refuses the chain when the package's drvPath in the
set differs from its drvPath in the traced copy.
"
        }
        "profiles" => {
            "\
usage: topside <top-configuration> [<global options>] profile list [<path>]

Prints the program that activates the configuration and its Nix
profiles, as the profile adapter of its integration records them: for
each profile its path, what sets it, and the store path it holds once
the configuration is applied. A profile set by the activation is set
when the program runs. A profile set by a switch is part of the system
of the nearest NixOS, nix-darwin, or system-manager configuration above
the configuration, which a switch to that configuration changes. A path may name shell variables such as $HOME,
which the activation expands.
"
        }
        "checks" => {
            "\
usage: topside <top-configuration> [<global options>] check list [--system <system>]

Lists the checks the check record of the top configuration holds for the
system, the system topside runs on when --system is not given: each
check's name, its category, the system features its derivation
requires, the stages that select it, and its description, then the
configuration that declares each check and the positions of the code
that declare it, the categories, with the volatile ones marked, and the
stages of the top configuration, with the number of checks each selects. The
categories are those declared for the checks the top configuration gathers: a
category declared by the top configuration or by any configuration nested in
it other than a deferred configuration or a configuration nested in a
deferred configuration. A caisson whose
manifest does not record that union lists the categories the top
configuration declares.

caisson refuses some fields of a misdeclared check when they are
evaluated, such as whether a check of a volatile category is volatile when its
derivation is not a fixed-output derivation. The line of such a check
shows the refusal in place of its description, and the other checks
are listed as usual.
"
        }
        "check" => {
            "\
usage: topside <top-configuration> [<global options>] check build [<name>...]
               [--stage <stage>]... [--category <category>]...
               [--system <system>] [--rerun-volatile | --no-run]
               [--require-features]

Builds the selected checks with nix build, from the derivations at
caisson.manifest.outputs.checks.<system>.<name>, and prints what came of
each: present when its outputs were in the local store already, built,
or failed with the nix log command that shows why. It exits nonzero when
a check failed.

The names, --category, and --stage select checks. A check is selected
when, for each of the names, --category, and --stage that is given, it
matches a value given: its name is a name given, its category a
category given, or the `select` of a stage given returns true for its
entry of the check record. With
none given, every check the record holds for the system is selected,
the system topside runs on unless --system names another. --category
takes a category declared for the checks the top configuration gathers, as
check list lists them, or a category a check names.

A check whose entry caisson refuses, as check list shows, cannot be
built. When the selection holds such a check, or a stage given whose
`select` throws for it, the command builds nothing and prints the
refusal of each such check by name. A selection without one is built
as usual.

--stage also reports whether the stage is certified: whether every
check the stage selects passed in this run. A check of the stage that
the other selectors leave out keeps it uncertified.

A check whose category is volatile depends on something outside the
build, such as a network. It is a fixed-output derivation whose output
is a pass marker named with the hash of the program it runs, so a pass
is cached until the program changes, and an earlier pass counts.
--rerun-volatile runs the selected volatile checks again: topside
builds the inputs of each with substitution on, then the check with
substitution off (nix build --option substitute false), adding
--rebuild when its marker is valid in the local store. A pass writes
the marker, or leaves the marker that was there; a failure writes
nothing, so the marker of an earlier pass stays, and the run counts the
check as failed.

--no-run builds nothing: it runs nix build --max-jobs 0 --builders ''
--keep-going, so Nix only substitutes from the caches, and reports each
check as present, fetched, or needing a build. The selection is
certifiable when no check needs a build, and the command exits nonzero
when a check needs a build. --no-run refuses --rerun-volatile.

A check whose derivation requires a system feature the local Nix lacks
(nix config show system-features), such as kvm, is skipped with a
warning. --require-features counts such a check as failed instead.
--no-run fetches it, since fetching needs no feature.
"
        }
        "upgrade" => {
            "\
usage: topside <top-configuration> [<global options>] dependency upgrade
               [<dependency>...] [--updater <name> [--arg <key> <value>]...] [--dry-run]

Moves the named pinned dependencies of the top configuration, or every
pinned dependency when none is named. It leaves out a dependency
without a pin, such as a path, and refuses a run that names one. It
prints the pin system with the file that holds the refs and the file
that holds the revisions, then the plan: for each dependency the
updater, where its pin stands, where it goes, and the writer's route.
Then it writes the pin files and prints
each change and the command that made it. --dry-run stops after the
plan and writes nothing.

An updater decides where a dependency goes next. --updater names the
updater for every dependency the command moves, and --arg, which needs
--updater, passes it an argument, repeated for more. The updater
native moves a dependency the way its pin system's tool does:
nix flake update <name> for a flake input, npins update <name> for an
npins pin, along whatever the pin tracks. Without --updater, a
dependency moves by the default updater and arguments that
upgrades.<name> names in the project's call to mkLib, as the record
holds them at dependencies.<name>.upgrade, and natively where upgrades
names none. A row whose updater or arguments the command line chose
over a different default says so, with the default's updater and
arguments.

topside ships the updaters tag and release:

  tag      the greatest tag of the dependency's git remote whose name
           matches the argument pattern, a regular expression as
           builtins.match interprets it, greatest in builtins.compareVersions
           order; it runs git ls-remote --tags
  release  the newest release of a github:, gitlab:, or sourcehut:
           repository that is not a preview: flagged as a prerelease by
           the forge, or a tag matching previewPattern, by default rc,
           alpha, beta, pre, dev, or nightly in the tag in lower case;
           prefix and upperBound mean what npins' --release-prefix and
           --upper-bound mean

An updater name resolves against the updaters file,
$XDG_CONFIG_HOME/topside/updaters, a JSON object from each name to the
absolute path of a program, then against tag and release. The
home-manager module of topside writes the file from
programs.topside.updaters.

An updater program reads a JSON request on its standard input, the name
of the dependency, its identity (url, ref, rev, hash) and the
arguments, and writes a JSON answer, the ref and the revision it chose.
It runs in a cleared environment holding PATH, the proxy and
certificate variables, the proxy settings of git, TOPSIDE_HOST, and the
credential Nix would use
for that host and no other: TOPSIDE_USERNAME and TOPSIDE_PASSWORD, a
git credential helper for that host alone, or SSH_AUTH_SOCK for an ssh
remote.

The pin files lie in the directory a pin records, or else under the
root of the top configuration. For a top configuration evaluated with --file,
topside takes the root to be the location that the root records. When the root
records no location, or a location in the store, topside takes the
directory of the file. When the flake inputs of such a top configuration come
from a flake.lock, such as through pins.flake-compat, the flake writer
works on the directory that holds the lock, as a path: flake.

The flake writer sets a new ref by replacing the url of the input in
flake.nix, which must write it once as a string literal, and runs nix
flake lock. The npins writer adds the pin again at the chosen tag with
--frozen. Under npins, release is npins' release tracking: npins update
for a pin that tracks releases, and the pin added again as
release-tracked otherwise. A writer puts the pin files back and fails
when the lock resolves the ref to another revision than the updater
chose.

A dependency is refused, and nothing is written, when its updater is
not installed, fails, or answers a move its writer cannot make. A flake
input that follows another input has no lock entry; it moves with the
input it follows.
"
        }
        _ => return None,
    })
}

#[derive(Debug, Default)]
struct Command {
    flake: Option<String>,
    file: Option<String>,
    attr: Option<String>,
    json: bool,
    help: bool,
    overrides: Vec<(String, String)>,
    noun: Option<String>,
    verb: Option<String>,
    positional: Vec<String>,
    ancestors: bool,
    recursive: bool,
    describe: bool,
    paths: bool,
    discover_deferred: bool,
    operation: Option<String>,
    stages: Vec<String>,
    categories: Vec<String>,
    system: Option<String>,
    rerun_volatile: bool,
    no_run: bool,
    require_features: bool,
    updater: Option<String>,
    upgrade_args: Vec<(String, String)>,
    dry_run: bool,
}

fn usage_error(message: String) -> Failure {
    Failure(format!(
        "topside: {message}\nRun `topside --help` for the usage."
    ))
}

/// `values` in their order, each once.
fn distinct(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !out.contains(value) {
            out.push(value.clone());
        }
    }
    out
}

fn parse_command(args: &[String]) -> Result<Command, Failure> {
    let mut command = Command::default();
    let mut i = 0;
    let value = |i: usize, flag: &str| -> Result<String, Failure> {
        args.get(i + 1)
            .cloned()
            .ok_or_else(|| usage_error(format!("{flag} takes a value")))
    };
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--flake" => {
                command.flake = Some(value(i, arg)?);
                i += 1;
            }
            "--file" | "-f" => {
                command.file = Some(value(i, arg)?);
                i += 1;
            }
            "--attr" | "-A" => {
                command.attr = Some(value(i, arg)?);
                i += 1;
            }
            "--override-input" => {
                let input = value(i, arg)?;
                let reference = value(i + 1, arg)?;
                command.overrides.push((input, reference));
                i += 2;
            }
            "--operation" => {
                command.operation = Some(value(i, arg)?);
                i += 1;
            }
            "--stage" => {
                command.stages.push(value(i, arg)?);
                i += 1;
            }
            "--category" => {
                command.categories.push(value(i, arg)?);
                i += 1;
            }
            "--system" => {
                command.system = Some(value(i, arg)?);
                i += 1;
            }
            "--updater" => {
                command.updater = Some(value(i, arg)?);
                i += 1;
            }
            "--arg" => {
                let key = value(i, arg)?;
                let given = value(i + 1, arg)?;
                command.upgrade_args.push((key, given));
                i += 2;
            }
            "--dry-run" => command.dry_run = true,
            "--rerun-volatile" => command.rerun_volatile = true,
            "--no-run" => command.no_run = true,
            "--require-features" => command.require_features = true,
            "--json" => command.json = true,
            "--help" | "-h" => command.help = true,
            "--ancestors" => command.ancestors = true,
            "--recursive" => command.recursive = true,
            "--describe" => command.describe = true,
            "--paths" => command.paths = true,
            "--discover-deferred" => command.discover_deferred = true,
            "--" => {
                command.positional.extend(args[i + 1..].iter().cloned());
                break;
            }
            flag if flag.starts_with("--") => {
                return Err(usage_error(format!("unknown flag {flag}")));
            }
            _ => {
                if command.noun.is_none() {
                    command.noun = Some(arg.to_string());
                } else if command.verb.is_none() {
                    command.verb = Some(arg.to_string());
                } else {
                    command.positional.push(arg.to_string());
                }
            }
        }
        i += 1;
    }
    Ok(command)
}

const OPERATIONS: [&str; 3] = ["registry", "layer", "declaration"];

/// The query a command evaluates, by the command's key, and the
/// internal queries `deferred` and `force`.
fn query_body(key: &str) -> &'static str {
    match key {
        "tree" => include_str!("queries/tree.nix"),
        "record" => include_str!("queries/record.nix"),
        "ancestors" => include_str!("queries/ancestors.nix"),
        "dependencies" => include_str!("queries/dependencies.nix"),
        "exports" => include_str!("queries/exports.nix"),
        "history" => include_str!("queries/history.nix"),
        "selections" => include_str!("queries/selections.nix"),
        "ecosystems" => include_str!("queries/ecosystems.nix"),
        "tags" => include_str!("queries/tags.nix"),
        "pkgsets" => include_str!("queries/pkgsets.nix"),
        "namespace" => include_str!("queries/namespace.nix"),
        "value" => include_str!("queries/value.nix"),
        "options" => include_str!("queries/options.nix"),
        "option" => include_str!("queries/option.nix"),
        "package" => include_str!("queries/package.nix"),
        "profiles" => include_str!("queries/profiles.nix"),
        "checks" | "check" => include_str!("queries/checks.nix"),
        "deferred" => include_str!("queries/deferred.nix"),
        "force" => include_str!("queries/force.nix"),
        "dependency-force" => include_str!("queries/dependency-force.nix"),
        _ => unreachable!("an unknown command is refused before its query"),
    }
}

/// A substring as a POSIX extended regular expression matching it.
fn regex_literal(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c == '^' {
            out.push_str("\\^");
        } else if "\\.[]{}()*+?$|".contains(c) {
            out.push('[');
            out.push(c);
            out.push(']');
        } else {
            out.push(c);
        }
    }
    out
}

/// The attribute path `package show` is given must reach a set:
/// `pkgSets.<config>.children.nixpkgs.<system>`.
fn check_package_path(segments: &[String]) -> Result<(), Failure> {
    let shape_ok = segments.len() == 5
        && segments[0] == "pkgSets"
        && segments[2] == "children"
        && segments[3] == "nixpkgs";
    if shape_ok {
        Ok(())
    } else {
        Err(usage_error(format!(
            "package show takes a package of a package set; the attribute path of a set is pkgSets.<config>.children.nixpkgs.<system>, and `{}` is not one",
            nix::attr_path(segments)
        )))
    }
}

/// What a command prints on its standard output, and whether it
/// succeeded: `check build` prints its report and exits nonzero when a
/// check failed.
struct Printed {
    text: String,
    ok: bool,
}

impl From<String> for Printed {
    fn from(text: String) -> Printed {
        Printed { text, ok: true }
    }
}

/// Refuse a flag of one command on another command, and `--no-run`
/// beside `--rerun-volatile`. `key` is the command's key.
fn check_flags(key: &str, command: &Command) -> Result<(), Failure> {
    let check_only = [
        ("--stage", !command.stages.is_empty()),
        ("--category", !command.categories.is_empty()),
        ("--rerun-volatile", command.rerun_volatile),
        ("--no-run", command.no_run),
        ("--require-features", command.require_features),
    ];
    for (flag, given) in check_only {
        if given && key != "check" {
            return Err(usage_error(format!("{flag} is a flag of check build")));
        }
    }
    if command.system.is_some() && key != "check" && key != "checks" {
        return Err(usage_error(
            "--system is a flag of check list and check build".to_string(),
        ));
    }
    let upgrade_only = [
        ("--updater", command.updater.is_some()),
        ("--arg", !command.upgrade_args.is_empty()),
        ("--dry-run", command.dry_run),
    ];
    for (flag, given) in upgrade_only {
        if given && key != "upgrade" {
            return Err(usage_error(format!(
                "{flag} is a flag of dependency upgrade"
            )));
        }
    }
    if key == "upgrade" && command.updater.is_none() && !command.upgrade_args.is_empty() {
        return Err(usage_error(
            "--arg passes an argument to the updater that --updater names; add --updater <name>"
                .to_string(),
        ));
    }
    let command_only = [
        ("--paths", command.paths, "tree", "configuration tree"),
        ("--ancestors", command.ancestors, "history", "history show"),
        ("--recursive", command.recursive, "history", "history show"),
        ("--describe", command.describe, "options", "option list"),
    ];
    for (flag, given, owner, name) in command_only {
        if given && key != owner {
            return Err(usage_error(format!("{flag} is a flag of {name}")));
        }
    }
    if key == "upgrade" && !command.overrides.is_empty() {
        return Err(usage_error(
            "dependency upgrade moves the pins in the pin files, and --override-input replaces an input for an evaluation alone; drop --override-input"
                .to_string(),
        ));
    }
    if command.no_run && command.rerun_volatile {
        return Err(usage_error(
            "--no-run builds nothing, so it cannot run the volatile checks again; drop --rerun-volatile or --no-run"
                .to_string(),
        ));
    }
    Ok(())
}

fn run(args: &[String]) -> Result<Printed, Failure> {
    let command = parse_command(args)?;
    let Some(noun) = command.noun.clone() else {
        if command.help {
            return Ok(usage().into());
        }
        return Err(usage_error("no command given".to_string()));
    };
    if !COMMANDS.iter().any(|spec| spec.noun == noun) {
        return Err(usage_error(format!("unknown command `{noun}`")));
    }
    // A noun alone prints its verbs: on the standard output for
    // --help, and as a usage error otherwise.
    let Some(given_verb) = command.verb.clone() else {
        if command.help {
            return Ok(noun_usage(&noun).into());
        }
        return Err(Failure(noun_usage(&noun)));
    };
    let Some(spec) = COMMANDS
        .iter()
        .find(|spec| spec.noun == noun && spec.verb == given_verb)
    else {
        let verbs: Vec<&str> = COMMANDS
            .iter()
            .filter(|spec| spec.noun == noun)
            .map(|spec| spec.verb)
            .collect();
        return Err(usage_error(format!(
            "`{noun}` has no verb `{given_verb}`; its verbs are {}",
            verbs.join(", ")
        )));
    };
    let name = command_name(spec);
    // Inside topside a command is named by its key, which also names
    // its query.
    let verb = spec.key.to_string();
    let (needed, most) = (spec.needed, spec.most);
    if command.help {
        return Ok(command_help(&verb).unwrap_or_default().to_string().into());
    }
    check_flags(&verb, &command)?;
    if command.positional.len() < needed || command.positional.len() > most {
        return Err(usage_error(format!(
            "`{name}` takes {}",
            match (needed, most) {
                (0, 0) => "no arguments".to_string(),
                (0, 1) => "at most an attribute path".to_string(),
                (1, 2) => "an attribute path and at most one more argument".to_string(),
                _ => "an attribute path and one more argument".to_string(),
            }
        )));
    }
    if let Some(operation) = &command.operation {
        if verb != "history" {
            return Err(usage_error(
                "--operation is a flag of history show".to_string(),
            ));
        }
        if !OPERATIONS.contains(&operation.as_str()) {
            return Err(usage_error(format!(
                "`{operation}` is not an operation; --operation takes one of {}",
                OPERATIONS.join(", ")
            )));
        }
    }
    let source = match (&command.flake, &command.file) {
        (Some(reference), None) => {
            if command.attr.is_some() {
                return Err(usage_error("--attr goes with --file".to_string()));
            }
            Source::Flake(reference.clone())
        }
        (None, Some(path)) => Source::File {
            path: path.clone(),
            attr: command.attr.clone(),
        },
        (None, None) => {
            let start = std::env::current_dir()
                .map_err(|e| Failure(format!("topside: the current directory: {e}")))?;
            match find_top(&start) {
                Some(Source::Flake(reference)) if command.attr.is_none() => {
                    Source::Flake(reference)
                }
                Some(Source::Flake(reference)) => {
                    return Err(usage_error(format!(
                        "--attr goes with --file, and the top configuration found is the flake {reference}"
                    )))
                }
                Some(Source::File { path, .. }) => Source::File {
                    path,
                    attr: command.attr.clone(),
                },
                None => {
                    return Err(Failure(format!(
                        "topside: no flake.nix in {} or a directory above it, and no \
                         default.nix in it; name the top configuration with --flake <ref> or --file <path>",
                        start.display()
                    )))
                }
            }
        }
        _ => {
            return Err(usage_error(
                "name the top configuration with one of --flake <ref> and --file <path>, not both"
                    .to_string(),
            ))
        }
    };
    // A file reads its pins itself, and nix applies --override-input
    // to none of them, so an override given with a file is refused.
    if let (Source::File { path, .. }, false) = (&source, command.overrides.is_empty()) {
        return Err(usage_error(format!(
            "--override-input replaces an input of a flake, and the top configuration is the file {path}; drop --override-input, or name a flake with --flake"
        )));
    }
    let top = Top {
        source,
        overrides: command.overrides.clone(),
    };

    // The arguments of `check build` are names of checks, and the
    // checks are those of the top configuration.
    let is_check = verb == "check" || verb == "checks";
    let manifest_path_text = if is_check || verb == "upgrade" {
        String::new()
    } else {
        command.positional.first().cloned().unwrap_or_default()
    };
    let manifest_path = nix::parse_attr_path(&manifest_path_text).map_err(usage_error)?;
    let second = command.positional.get(1).cloned().unwrap_or_default();
    if verb == "package" {
        check_package_path(&manifest_path)?;
    }
    let path = match verb.as_str() {
        "value" | "option" | "package" => {
            let path = nix::parse_attr_path(&second).map_err(usage_error)?;
            if path.is_empty() && verb != "value" {
                return Err(usage_error(format!("`{name}` takes a path")));
            }
            path
        }
        _ => Vec::new(),
    };
    let needle = if verb == "options" {
        second.clone()
    } else {
        String::new()
    };
    let mut session = Session {
        top: &top,
        path: path.clone(),
        needle: needle.clone(),
        describe: command.describe,
        discover: command.discover_deferred,
        system: deferred::current_system(),
        read: "entry",
        args: Vec::new(),
        label: None,
        check_system: command
            .system
            .clone()
            .unwrap_or_else(deferred::current_system),
        check_read: "record",
        check_names: Vec::new(),
        dependency: (String::new(), String::new()),
    };

    // Finding the label of a flake checks that each --override-input
    // names an input of the flake, so with overrides topside finds it
    // before the first evaluation.
    if !top.overrides.is_empty() {
        session.names()?;
    }

    // The command runs one evaluation, which finalizes each deferred
    // configuration on the way to the manifest with the args topside
    // has for it. Without --discover-deferred those are the cached
    // args, read from the cache alone. With it, topside first finds the
    // deferred configuration on the way, in a separate evaluation,
    // and runs its discovery program.
    if command.discover_deferred {
        session.find_args_on(&manifest_path)?;
    } else {
        session.load_cache()?;
    }
    if is_check {
        return session.checks(&verb, &command);
    }
    if verb == "upgrade" {
        let data = session.eval("dependencies", &[])?;
        let options = upgrade::Options {
            names: command.positional.clone(),
            updater: command.updater.clone(),
            args: command.upgrade_args.clone(),
            dry_run: command.dry_run,
            json: command.json,
        };
        let outcome = upgrade::run(&top, &data, &session.label()?, &options)?;
        return Ok(Printed {
            text: outcome.text,
            ok: outcome.ok,
        });
    }
    let text = match session.eval_raw(&verb, &manifest_path) {
        Ok(text) => text,
        Err(failure) => match deferred::blocked_on(&failure.0) {
            Some(arg) => return Err(session.blocked(&manifest_path, &arg)),
            None => return Err(failure),
        },
    };

    if verb == "tree" {
        let mut data =
            json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))?;
        session.settle_tree(&mut data)?;
        if command.json {
            return Ok(format!("{}\n", data.pretty()).into());
        }
        let ctx = Ctx {
            top: session.label()?,
        };
        let history_options = HistoryOptions {
            paths: command.paths,
            ..HistoryOptions::default()
        };
        return format::render(&ctx, &verb, &data, &history_options, &path)
            .map(Printed::from)
            .map_err(Failure);
    }

    if verb == "value" {
        let mut text = text;
        if command.json {
            let parsed =
                json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))?;
            text = parsed.pretty();
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        return Ok(text.into());
    }

    let mut data = json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))?;
    if verb == "dependencies" {
        session.pin_errors(&manifest_path, &mut data);
    }
    if command.json {
        return Ok(format!("{}\n", data.pretty()).into());
    }
    let ctx = Ctx {
        top: session.label()?,
    };
    let history_options = HistoryOptions {
        ancestors: command.ancestors,
        recursive: command.recursive,
        operation: command.operation.clone(),
        paths: command.paths,
    };
    format::render(&ctx, &verb, &data, &history_options, &path)
        .map(Printed::from)
        .map_err(Failure)
}

/// The evaluations of a command: the top configuration, the arguments every query
/// takes, and the args topside has for the deferred configurations it
/// finalizes, by the JSON of their attribute path.
struct Session<'a> {
    top: &'a Top,
    path: Vec<String>,
    needle: String,
    describe: bool,
    discover: bool,
    system: String,
    /// What the `deferred` query evaluates of an entry: `entry`,
    /// `discovery` or `cacheable` (`entryInfo` in the prelude).
    read: &'static str,
    /// The args of each deferred configuration, merged, with their
    /// sources (`deferredArgs` in the prelude).
    args: Vec<(String, Json)>,
    label: Option<(String, String)>,
    /// The system whose checks `check list` and `check build` use.
    check_system: String,
    /// What the `checks` query evaluates of each check: `record`,
    /// `selection` or `derivations`.
    check_read: &'static str,
    /// The checks whose derivations the `checks` query evaluates.
    check_names: Vec<String>,
    /// The dependency and the field of its pin that the
    /// `dependency-force` query forces.
    dependency: (String, String),
}

/// Where the args topside has for a deferred configuration came from,
/// the sentence of each source that gave any, the latest first, and
/// what went wrong while finding them.
struct Gathered {
    sources: Vec<String>,
    problem: Option<String>,
}

/// What stopped an evaluation, as `configuration tree` prints it.
fn stopped_note(failure: &Failure) -> String {
    match deferred::outcome(failure) {
        deferred::Outcome::Blocked(arg) => format!("blocked on {arg}"),
        deferred::Outcome::Failed(message) => format!("failed: {message}"),
    }
}

impl Session<'_> {
    fn args_text(&self, manifest_path: &[String]) -> String {
        let deferred_json = Json::Object(self.args.clone()).compact();
        eval::args_expr(&[
            ("manifestPath", Arg::List(manifest_path.to_vec())),
            (
                "manifestPathText",
                Arg::Str(if manifest_path.is_empty() {
                    ".".to_string()
                } else {
                    nix::attr_path(manifest_path)
                }),
            ),
            ("path", Arg::List(self.path.clone())),
            ("pathText", Arg::Str(nix::attr_path(&self.path))),
            ("needle", Arg::Str(self.needle.clone())),
            ("needleRegex", Arg::Str(regex_literal(&self.needle))),
            ("describe", Arg::Bool(self.describe)),
            ("deferredJson", Arg::Str(deferred_json)),
            ("deferredRead", Arg::Str(self.read.to_string())),
            ("system", Arg::Str(self.system.clone())),
            ("checkSystem", Arg::Str(self.check_system.clone())),
            ("checkRead", Arg::Str(self.check_read.to_string())),
            ("checkNames", Arg::List(self.check_names.clone())),
            ("dependency", Arg::Str(self.dependency.0.clone())),
            ("dependencyField", Arg::Str(self.dependency.1.clone())),
        ])
    }

    /// `check list` and `check build`, by their keys `checks` and
    /// `check`. `check list` prints the check record for the system.
    /// `check build` evaluates the record and no derivation, selects
    /// from it, evaluates the derivations of the
    /// selected checks in a second evaluation, refuses the selection
    /// when either evaluation refuses the entry of a selected check,
    /// and runs them.
    fn checks(&mut self, verb: &str, command: &Command) -> Result<Printed, Failure> {
        let record = self.eval_checks(if verb == "checks" {
            "record"
        } else {
            "selection"
        })?;
        if verb == "checks" {
            let refused = checks::refused_names(&record);
            let messages = self.refusals(&refused)?;
            let record = checks::with_refusals(record, &messages);
            if command.json {
                return Ok(format!("{}\n", record.pretty()).into());
            }
            let ctx = Ctx { top: self.label()? };
            return format::render(&ctx, verb, &record, &HistoryOptions::default(), &[])
                .map(Printed::from)
                .map_err(Failure);
        }
        if record.get("recorded").as_bool() != Some(true) {
            return Err(Failure(
                "topside: the top configuration has no check record: its manifest has no `checkRecord` field"
                    .to_string(),
            ));
        }
        let options = checks::Options {
            names: distinct(&command.positional),
            categories: distinct(&command.categories),
            stages: distinct(&command.stages),
            rerun_volatile: command.rerun_volatile,
            no_run: command.no_run,
            require_features: command.require_features,
        };
        let all = checks::entries_of(&record);
        checks::check_selectors(&options, &record, &all)
            .map_err(|message| Failure(format!("topside: {message}")))?;
        let names: Vec<String> = checks::select(&all, &options)
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        let selected = if names.is_empty() {
            Vec::new()
        } else {
            self.check_names = names;
            checks::entries_of(&self.eval_checks("derivations")?)
        };
        let refused_selection = checks::refused_in(&all, &options);
        let refused: Vec<String> = all
            .iter()
            .filter(|entry| {
                refused_selection.iter().any(|r| r.name == entry.name)
                    || selected
                        .iter()
                        .any(|s| s.name == entry.name && s.refused.is_some())
            })
            .map(|entry| entry.name.clone())
            .collect();
        if !refused.is_empty() {
            let messages = self.refusals(&refused)?;
            return Err(Failure(checks::refused_selection_text(&messages)));
        }
        let needs_features = selected.iter().any(|e| !e.required_features.is_empty());
        let available = if needs_features && !options.no_run {
            checks::system_features()?
        } else {
            Vec::new()
        };
        let planned = selected
            .into_iter()
            .map(|entry| {
                let plan = checks::plan(&entry, &options, &available);
                (entry, plan)
            })
            .collect();
        let report = checks::Report {
            system: record.get("system").text(),
            total: all.len(),
            results: checks::run(planned)?,
            options,
            all,
        };
        let text = if command.json {
            format!("{}\n", report.json().pretty())
        } else {
            report.text(&self.label()?)
        };
        Ok(Printed {
            text,
            ok: report.ok(),
        })
    }

    /// The message of the refusal of each check of `names`, whose
    /// entry throws when it is forced: an evaluation for each that forces
    /// the entry in full and fails with the refusal.
    fn refusals(&mut self, names: &[String]) -> Result<Vec<(String, String)>, Failure> {
        let mut messages = Vec::new();
        for name in names {
            self.check_names = vec![name.clone()];
            let message = match self.eval_checks("refusal") {
                Err(Failure(text)) => checks::refusal_message(&text),
                Ok(json) => json.text(),
            };
            messages.push((name.clone(), message));
        }
        Ok(messages)
    }

    /// The `checks` query on the top configuration, evaluating what
    /// `read` names of each check.
    fn eval_checks(&mut self, read: &'static str) -> Result<Json, Failure> {
        self.check_read = read;
        self.eval("checks", &[])
    }

    fn eval_raw(&self, verb: &str, manifest_path: &[String]) -> Result<String, Failure> {
        let apply = eval::apply_expr(&self.args_text(manifest_path), query_body(verb));
        self.top.eval_raw(&apply)
    }

    fn eval(&self, verb: &str, manifest_path: &[String]) -> Result<Json, Failure> {
        let apply = eval::apply_expr(&self.args_text(manifest_path), query_body(verb));
        self.top.eval(&apply)
    }

    /// The top configuration as it prints, and the name the cache keeps
    /// it under, found once.
    fn names(&mut self) -> Result<(String, String), Failure> {
        if self.label.is_none() {
            self.label = Some(self.top.label_and_identity()?);
        }
        Ok(self.label.clone().unwrap_or_default())
    }

    fn label(&mut self) -> Result<String, Failure> {
        Ok(self.names()?.0)
    }

    fn identity(&mut self) -> Result<String, Failure> {
        Ok(self.names()?.1)
    }

    /// The `deferred` query on the manifest `manifest_path` names,
    /// evaluating what `read` names of the entry it finds.
    fn entry_info(
        &mut self,
        manifest_path: &[String],
        read: &'static str,
    ) -> Result<Json, Failure> {
        let saved = self.read;
        self.read = read;
        let info = self.eval("deferred", manifest_path);
        self.read = saved;
        info
    }

    /// Keep the args of `layers`, merged, for the evaluations that
    /// finalize the deferred configuration at `path_json`.
    fn remember(&mut self, path_json: &str, layers: &[Layer]) {
        let (args, sources) = deferred::merge(layers);
        self.args.retain(|(key, _)| key != path_json);
        self.args.push((
            path_json.to_string(),
            Json::Object(vec![
                ("args".to_string(), args),
                ("sources".to_string(), sources),
            ]),
        ));
    }

    /// Find the args of the deferred configuration that `info`
    /// describes and keep them for the evaluations that follow: the
    /// args cached for it, then the args its discovery program prints
    /// when `--discover-deferred` is given. Discovery keeps the
    /// cacheable args it found in the cache, with those cached before.
    fn gather(&mut self, info: &Json) -> Result<Gathered, Failure> {
        let path_json = info.get("pathJson").text();
        let path: Vec<String> = info
            .get("path")
            .strings()
            .into_iter()
            .map(str::to_string)
            .collect();
        let identity = self.identity()?;
        let cached = deferred::read_cache(&identity, &path_json).map(|(args, found)| Layer {
            args,
            source: format!("cached {}", deferred::utc_minute(found)),
        });
        let mut problem = None;
        let mut discovered = None;
        if self.discover {
            // The discovery program may depend on the args topside has,
            // so it is taken from the configuration finalized with them.
            let known: Vec<Layer> = cached.iter().cloned().collect();
            self.remember(&path_json, &known);
            match self.discovery(&path) {
                Ok(Some(layer)) => discovered = Some(layer),
                Ok(None) => problem = Some("no discovery program".to_string()),
                Err(reason) => problem = Some(format!("not discovered, {reason}")),
            }
        }
        let layers: Vec<Layer> = cached.iter().chain(discovered.iter()).cloned().collect();
        self.remember(&path_json, &layers);
        if discovered.is_some() {
            if let Some(reason) = self.keep(&identity, &path_json, &path, &layers)? {
                problem = Some(reason);
            }
        }
        // A source counts when a value of the merged args came from it.
        let (_, sources) = deferred::merge(&layers);
        Ok(Gathered {
            sources: layers
                .iter()
                .rev()
                .filter(|layer| deferred::gave(&sources, &layer.source))
                .map(|layer| layer.source.clone())
                .collect(),
            problem,
        })
    }

    /// Build and run the discovery program of the deferred
    /// configuration at `path`: the args it printed, or None when the
    /// configuration has no program for the system topside runs on.
    fn discovery(&mut self, path: &[String]) -> Result<Option<Layer>, String> {
        let info =
            self.entry_info(path, "discovery").map_err(|failure| {
                match deferred::outcome(&failure) {
                    deferred::Outcome::Blocked(arg) => {
                        format!("its discovery program waits for the arg {arg}")
                    }
                    deferred::Outcome::Failed(message) => {
                        format!("evaluating its discovery program failed: {message}")
                    }
                }
            })?;
        let program = info.get("discover");
        if program.is_null() {
            return Ok(None);
        }
        let name = program.get("program").text();
        let directory = deferred::working_directory(&self.top.source)?;
        let args = deferred::discover(
            &program.get("drvPath").text(),
            &name,
            &directory,
            &self.top.overrides,
        )?;
        if !matches!(args, Json::Object(_)) {
            return Err("its discovery program printed no JSON object".to_string());
        }
        Ok(Some(Layer {
            args,
            source: format!("discovered by {name}"),
        }))
    }

    /// Keep the args of `layers` that the deferred configuration at
    /// `path` marks cacheable, given the args topside has, in the cache.
    /// The reason when topside could not find which args are cacheable.
    fn keep(
        &mut self,
        identity: &str,
        path_json: &str,
        path: &[String],
        layers: &[Layer],
    ) -> Result<Option<String>, Failure> {
        let cacheable = match self.entry_info(path, "cacheable") {
            Ok(info) => deferred::name_paths(info.get("cacheable")),
            Err(failure) => return Ok(Some(format!("not cached, {}", stopped_note(&failure)))),
        };
        let (args, _) = deferred::merge(layers);
        deferred::write_cache(identity, path_json, &args, &cacheable, deferred::now())
            .map_err(|e| Failure(format!("topside: caching the args: {e}")))?;
        Ok(None)
    }

    /// Keep the args cached for each deferred configuration of the top
    /// configuration, for the evaluations that follow. This reads files alone: an
    /// evaluation finalizes a deferred configuration with the args kept
    /// for its attribute path, so topside does not have to find which
    /// configuration lies on the way first. The name the cache keeps
    /// the top configuration under is found only when the cache holds
    /// any args.
    fn load_cache(&mut self) -> Result<(), Failure> {
        if !deferred::cache_holds_any() {
            return Ok(());
        }
        let identity = self.identity()?;
        for (path_json, args, found) in deferred::read_cache_of(&identity) {
            let layer = Layer {
                args,
                source: format!("cached {}", deferred::utc_minute(found)),
            };
            self.remember(&path_json, &[layer]);
        }
        Ok(())
    }

    /// Find the args of the deferred configuration on the way to
    /// `manifest_path`, if there is one. A discovery that
    /// `--discover-deferred` runs and that fails is an error.
    fn find_args_on(&mut self, manifest_path: &[String]) -> Result<(), Failure> {
        let info = self.entry_info(manifest_path, "entry")?;
        if info.is_null() {
            return Ok(());
        }
        let gathered = self.gather(&info)?;
        if let (true, Some(problem)) = (self.discover, &gathered.problem) {
            return Err(Failure(format!(
                "topside: the deferred configuration at `{}`: {problem}",
                nix::attr_path(&info.get("path").strings())
            )));
        }
        Ok(())
    }

    /// The failure of an evaluation blocked on `arg`.
    fn blocked(&self, manifest_path: &[String], arg: &str) -> Failure {
        let path = if manifest_path.is_empty() {
            ".".to_string()
        } else {
            nix::attr_path(manifest_path)
        };
        let hint = if self.discover {
            "which neither the cache nor its discovery program gave"
        } else {
            "which topside has not cached; run with --discover-deferred to find it"
        };
        Failure(format!(
            "topside: `{path}` waits for the arg `{arg}` of a deferred configuration, {hint}"
        ))
    }

    /// Add `errors` to the data of `dependency list`: for each message,
    /// the dependencies whose pin throws it and the fields of those
    /// pins the query marked as errors. For the pin of each such
    /// dependency, a further evaluation forces its first marked field,
    /// and the failure of that evaluation gives the message.
    fn pin_errors(&mut self, manifest_path: &[String], data: &mut Json) {
        const FIELDS: [&str; 3] = ["url", "follows", "overridden"];
        let mut errors: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
        for (name, dependency) in data.get("dependencies").members() {
            let pin = dependency.get("pin");
            let fields: Vec<String> = FIELDS
                .iter()
                .filter(|field| format::is_error(pin.get(field)))
                .map(|field| field.to_string())
                .collect();
            let Some(first) = fields.first() else {
                continue;
            };
            self.dependency = (name.clone(), first.clone());
            let message = match self.eval_raw("dependency-force", manifest_path) {
                Err(Failure(text)) => checks::refusal_message(&text),
                Ok(_) => format!("`{first}` evaluates when it is forced alone"),
            };
            match errors.iter_mut().find(|(known, _, _)| *known == message) {
                Some((_, names, known_fields)) => {
                    names.push(name.clone());
                    for field in fields {
                        if !known_fields.contains(&field) {
                            known_fields.push(field);
                        }
                    }
                }
                None => errors.push((message, vec![name.clone()], fields)),
            }
        }
        self.dependency = (String::new(), String::new());
        let errors = errors
            .into_iter()
            .map(|(message, names, fields)| {
                Json::Object(vec![
                    (
                        "dependencies".to_string(),
                        Json::Array(names.into_iter().map(Json::String).collect()),
                    ),
                    (
                        "fields".to_string(),
                        Json::Array(fields.into_iter().map(Json::String).collect()),
                    ),
                    ("message".to_string(), Json::String(message)),
                ])
            })
            .collect();
        // The names of the data are sorted, as nix prints them.
        if let Json::Object(members) = data {
            let at = members
                .iter()
                .position(|(key, _)| key.as_str() > "errors")
                .unwrap_or(members.len());
            members.insert(at, ("errors".to_string(), Json::Array(errors)));
        }
    }

    /// What stopped the evaluation of the manifest at `path`, which
    /// the `tree` query marked as stopped.
    fn stopped_at(&self, path: &[String]) -> String {
        match self.eval_raw("force", path) {
            Ok(_) => "failed".to_string(),
            Err(failure) => stopped_note(&failure),
        }
    }

    /// Finalize each deferred configuration in the data of the `tree`
    /// query, in a separate evaluation, and put what it holds under it,
    /// or the note of what stopped it. A manifest the query marked as
    /// stopped gets
    /// the note of what stopped it.
    fn settle_tree(&mut self, data: &mut Json) -> Result<(), Failure> {
        if let Json::Object(members) = data {
            if let Some((_, root)) = members.iter_mut().find(|(key, _)| key == "root") {
                // A deferred configuration as the root is settled as a
                // deferred child is: its status says where its args
                // came from.
                if root.get("deferred").is_null() {
                    self.settle_children(root)?;
                } else {
                    self.settle(root)?;
                }
            }
        }
        Ok(())
    }

    fn settle_children(&mut self, node: &mut Json) -> Result<(), Failure> {
        if let Some(Json::Array(children)) = field_mut(node, "children") {
            for child in children {
                self.settle(child)?;
            }
        }
        Ok(())
    }

    fn settle(&mut self, node: &mut Json) -> Result<(), Failure> {
        let path: Vec<String> = node
            .get("path")
            .strings()
            .into_iter()
            .map(str::to_string)
            .collect();
        if node.get("stopped").as_bool() == Some(true) {
            let note = self.stopped_at(&path);
            set_field(node, "status", Json::String(note));
            return Ok(());
        }
        let info = node.get("deferred").clone();
        if info.is_null() {
            return self.settle_children(node);
        }
        let gathered = self.gather(&info)?;
        let mut note = if gathered.sources.is_empty() {
            "deferred: no args".to_string()
        } else {
            format!("deferred: args {}", gathered.sources.join(", "))
        };
        if let Some(problem) = &gathered.problem {
            note = format!("{note}, {problem}");
        }
        match self.eval("tree", &path) {
            Ok(sub) => {
                let mut children = sub.get("root").get("children").clone();
                if let Json::Array(items) = &mut children {
                    for child in items {
                        self.settle(child)?;
                    }
                }
                set_field(node, "children", children);
            }
            Err(failure) => note = format!("{note}; {}", stopped_note(&failure)),
        }
        set_field(node, "status", Json::String(note));
        Ok(())
    }
}

/// The value under `key` of an object, to change it.
fn field_mut<'a>(value: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match value {
        Json::Object(members) => members.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

/// Set `key` of an object, adding it when it is absent.
fn set_field(value: &mut Json, key: &str, new: Json) {
    if let Json::Object(members) = value {
        match members.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = new,
            None => members.push((key.to_string(), new)),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(Printed { text, ok }) => {
            print!("{text}");
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(Failure(message)) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The top configuration when neither `--flake` nor `--file` names it: the nearest
/// directory from `start` upward that holds a `flake.nix`, as a flake,
/// and when no directory up to the root does, the `default.nix` of
/// `start` itself, as a file.
fn find_top(start: &std::path::Path) -> Option<Source> {
    if let Some(dir) = start
        .ancestors()
        .find(|dir| dir.join("flake.nix").is_file())
    {
        return Some(Source::Flake(dir.display().to_string()));
    }
    let file = start.join("default.nix");
    file.is_file().then(|| Source::File {
        path: file.display().to_string(),
        attr: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Command {
        parse_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    /// A flake.nix above wins over a default.nix in the directory itself,
    /// a default.nix counts only in the directory itself, and a directory
    /// with neither finds nothing.
    #[test]
    fn the_top_configuration_is_found_from_the_current_directory() {
        let root = std::env::temp_dir().join(format!("topside-find-{}", std::process::id()));
        let flake = root.join("flake");
        let inner = flake.join("configs/nixos");
        let plain = root.join("plain");
        let below = plain.join("sub");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(&below).unwrap();
        std::fs::write(flake.join("flake.nix"), "{ }").unwrap();
        std::fs::write(inner.join("default.nix"), "{ }").unwrap();
        std::fs::write(plain.join("default.nix"), "{ }").unwrap();

        match find_top(&inner) {
            Some(Source::Flake(reference)) => assert_eq!(reference, flake.display().to_string()),
            _ => panic!("expected the flake in {}", flake.display()),
        }
        match find_top(&plain) {
            Some(Source::File { path, attr }) => {
                assert_eq!(path, plain.join("default.nix").display().to_string());
                assert!(attr.is_none());
            }
            _ => panic!("expected the default.nix in {}", plain.display()),
        }
        assert!(find_top(&below).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn flags_go_anywhere() {
        let c = parse(&[
            "history",
            "--flake",
            ".",
            "show",
            "a.b",
            "--recursive",
            "--json",
        ]);
        assert_eq!(c.noun.as_deref(), Some("history"));
        assert_eq!(c.verb.as_deref(), Some("show"));
        assert_eq!(c.flake.as_deref(), Some("."));
        assert_eq!(c.positional, ["a.b"]);
        assert!(c.recursive && c.json);
    }

    #[test]
    fn override_input_is_refused_with_a_file() {
        let message = refused(&[
            "--file",
            "x.nix",
            "--override-input",
            "a",
            "b",
            "configuration",
            "tree",
        ]);
        assert!(
            message.contains("--override-input replaces an input of a flake"),
            "{message}"
        );
        assert!(message.contains("the file x.nix"), "{message}");
    }

    #[test]
    fn overrides_repeat() {
        let c = parse(&[
            "--override-input",
            "caisson",
            "path:/x",
            "--override-input",
            "nixpkgs",
            "github:a/b",
            "--flake",
            ".",
            "configuration",
            "tree",
        ]);
        assert_eq!(
            c.overrides,
            [
                ("caisson".to_string(), "path:/x".to_string()),
                ("nixpkgs".to_string(), "github:a/b".to_string())
            ]
        );
    }

    #[test]
    fn unknown_flags_and_commands_are_refused() {
        assert!(parse_command(&["--nope".to_string()]).is_err());
        assert!(refused(&["--flake", ".", "frobnicate"]).contains("unknown command `frobnicate`"));
        assert!(
            refused(&["--flake", ".", "--file", "x", "configuration", "tree"]).contains("not both")
        );
        assert!(refused(&["--flake", ".", "value", "show", "."])
            .contains("`value show` takes an attribute path and one more argument"));
        assert!(refused(&["--flake", ".", "option", "frobnicate"])
            .contains("`option` has no verb `frobnicate`; its verbs are list, show"));
    }

    /// The commands of topside before it named them by noun and verb are
    /// unknown commands.
    #[test]
    fn single_word_commands_are_refused() {
        for word in [
            "tree",
            "record",
            "ancestors",
            "dependencies",
            "exports",
            "selections",
            "ecosystems",
            "pkgsets",
            "options",
            "profiles",
            "checks",
            "upgrade",
        ] {
            assert!(
                refused(&["--flake", ".", word]).contains("unknown command"),
                "{word} is not refused"
            );
        }
    }

    /// A noun alone is a usage error that prints the noun's verbs, and
    /// with --help it prints them on the standard output.
    #[test]
    fn a_noun_alone_prints_its_verbs() {
        let message = refused(&["--flake", ".", "option"]);
        assert!(message
            .starts_with("usage: topside <top-configuration> [<global options>] option <verb>"));
        assert!(message.contains("\n  list <path> [<substring>]   the options whose path holds"));
        assert!(message.contains("\n  show <path> <option path>   an option:"));
        let help = run(&["check".into(), "--help".into()]).unwrap().text;
        assert!(help.contains("verbs of check:"));
        assert!(help.contains("\n  build [<name>...]"));
    }

    #[test]
    fn help_needs_no_top_configuration() {
        let usage = run(&["--help".into()]).unwrap().text;
        assert!(usage.starts_with("topside:"));
        assert!(usage.contains("\n  configuration tree [<path>]"));
        assert!(run(&["history".into(), "show".into(), "--help".into()])
            .unwrap()
            .text
            .contains("--recursive"));
        for spec in COMMANDS {
            let name = command_name(spec);
            let help = command_help(spec.key).unwrap_or_else(|| panic!("{name} has no help"));
            assert!(
                help.starts_with(&format!(
                    "usage: topside <top-configuration> [<global options>] {name}"
                )),
                "the help of {name} does not start with its usage"
            );
            assert!(
                usage.contains(&format!("\n  {name} ")),
                "--help lists no {name}"
            );
        }
    }

    fn refused(args: &[&str]) -> String {
        match run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()) {
            Err(Failure(message)) => message,
            Ok(_) => panic!("{args:?} was not refused"),
        }
    }

    #[test]
    fn check_flags_parse_and_repeat() {
        let c = parse(&[
            "--flake",
            ".",
            "check",
            "build",
            "a",
            "--stage",
            "pull-request",
            "--category",
            "eval",
            "b",
            "--category",
            "unit",
            "--system",
            "aarch64-linux",
            "--rerun-volatile",
            "--require-features",
        ]);
        assert_eq!(c.noun.as_deref(), Some("check"));
        assert_eq!(c.verb.as_deref(), Some("build"));
        assert_eq!(c.positional, ["a", "b"]);
        assert_eq!(c.stages, ["pull-request"]);
        assert_eq!(c.categories, ["eval", "unit"]);
        assert_eq!(c.system.as_deref(), Some("aarch64-linux"));
        assert!(c.rerun_volatile && c.require_features && !c.no_run);
        assert!(parse(&["check", "build", "--no-run"]).no_run);
    }

    /// These are refused before anything is evaluated, so they need no
    /// top configuration.
    #[test]
    fn check_flags_are_refused_where_they_mean_nothing() {
        assert!(refused(&[
            "--flake",
            ".",
            "check",
            "build",
            "--no-run",
            "--rerun-volatile"
        ])
        .contains("--no-run builds nothing"));
        assert!(
            refused(&["--flake", ".", "configuration", "tree", "--stage", "x"])
                .contains("--stage is a flag of check build")
        );
        assert!(refused(&["--flake", ".", "check", "list", "--no-run"])
            .contains("--no-run is a flag of check build"));
        assert!(refused(&[
            "--flake",
            ".",
            "manifest",
            "show",
            "--system",
            "x86_64-linux"
        ])
        .contains("--system is a flag of check list and check build"));
        assert!(refused(&["--flake", ".", "check", "list", "a"])
            .contains("`check list` takes no arguments"));
        assert!(refused(&["--flake", ".", "check", "build", "--stage"])
            .contains("--stage takes a value"));
        assert!(refused(&["--flake", ".", "export", "list", "--dry-run"])
            .contains("--dry-run is a flag of dependency upgrade"));
        assert!(refused(&[
            "--flake",
            ".",
            "dependency",
            "upgrade",
            "--arg",
            "pattern",
            "x"
        ])
        .contains(
            "--arg passes an argument to the updater that --updater names; add --updater <name>"
        ));
    }

    /// Each of these flags belongs to one command and is refused on
    /// every other, before anything is evaluated.
    #[test]
    fn command_flags_are_refused_on_other_commands() {
        let cases = [
            (
                ["manifest", "show", "--paths"],
                "--paths is a flag of configuration tree",
            ),
            (
                ["history", "show", "--paths"],
                "--paths is a flag of configuration tree",
            ),
            (
                ["manifest", "show", "--ancestors"],
                "--ancestors is a flag of history show",
            ),
            (
                ["ancestor", "list", "--recursive"],
                "--recursive is a flag of history show",
            ),
            (
                ["option", "show", "--describe"],
                "--describe is a flag of option list",
            ),
        ];
        for (args, message) in cases {
            let mut given = vec!["--flake", "."];
            given.extend(args);
            assert!(refused(&given).contains(message), "{given:?}");
        }
    }

    /// --operation on a command other than history show is refused as a
    /// flag of history show, and a value that names no operation is
    /// refused with the operations that --operation takes, before
    /// anything is evaluated.
    #[test]
    fn an_operation_is_refused_on_other_commands_and_when_unknown() {
        assert!(
            refused(&["--flake", ".", "history", "show", "--operation", "layers"])
                .contains("`layers` is not an operation; --operation takes one of registry, layer, declaration")
        );
        let elsewhere = refused(&["--flake", ".", "check", "list", "--operation", "layer"]);
        assert!(elsewhere.contains("--operation is a flag of history show"));
        assert!(!elsewhere.contains("one of"));
    }

    #[test]
    fn package_paths_name_a_set() {
        let ok: Vec<String> = ["pkgSets", "default", "children", "nixpkgs", "x86_64-linux"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(check_package_path(&ok).is_ok());
        assert!(check_package_path(&ok[..2]).is_err());
    }

    #[test]
    fn substrings_match_literally() {
        assert_eq!(regex_literal("a.b*"), "a[.]b[*]");
        assert_eq!(regex_literal("openssh"), "openssh");
    }
}
