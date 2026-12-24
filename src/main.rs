// SPDX-License-Identifier: MIT
//
// topside: inspect a flake that uses caisson from the terminal. Every
// inspection verb reads the published manifest with one `nix eval --json`
// and prints what the record already says; `check` also builds the checks
// the record lists.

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

const USAGE: &str = "\
topside: inspect a flake that uses caisson from the terminal

usage: topside <caisson-top> [<global options>] <verb> [<argument>...]

<caisson-top>      [--flake <ref> | --file <path>] [--attr <path>]
<global options>   [--json] [--override-input <input> <ref>]...
                   [--discover-deferred]

<caisson-top> stands for the options that choose the caisson top.
--flake evaluates the caisson.manifest output of the flake; --file evaluates
the file and finds the manifest it carries. With neither, the caisson top is
the flake in the nearest directory upward that holds a flake.nix, and where
none does, the default.nix of the current directory. --attr selects an
attribute of the file first.

<global options> stands for the options every verb takes. --override-input
is passed to nix and may be repeated. --json prints the data the verb read,
as JSON. --discover-deferred is described below.

A <path> is the attribute path of a manifest under the manifest of the
caisson top, such as children.system.x86_64-linux.children.nixos.laptop.
A name the caisson top publishes, as tree prints it, is a path too: nixosConfigurations.laptop
reaches the configuration published under that name. The names after a
published name are the names of its child configurations, a name per
level of nesting: deployment.web is the child web of deployment. No path, or `.`, is the caisson top.

A deferred configuration waits for args a deployment tool supplies after
the flake is evaluated. topside finalizes it with the args it cached
earlier and those its discovery program prints, which win over the
cached ones. --discover-deferred runs the discovery program of the
configuration, which may reach a state store and the network, and caches the
args the configuration marks cacheable, readable by you alone, under
$XDG_CACHE_HOME/topside.

verbs:
  tree [<path>]                    the nested manifests, by integration and name
  record [<path>]                  every field of the record, each cut short
  ancestors [<path>]               the chain from the caisson top and the nearest of each integration
  dependencies [<path>]            the pinned dependencies and the source tree
  exports [<path>]                 the export record
  history [<path>]                 the events in the history of the manifest
  selections [<path>]              the applied module selection and its default
  ecosystems [<path>]              the source of each ecosystem, such as nixpkgs
  pkgsets [<path>]                 the package configs visible and the config selected
  namespace [<path>]               the names of lib.caisson and lib.caisson-core
  value <path> <value path>        a path under the value of the manifest, as nix eval --json prints it
  options <path> [<substring>]     the options whose path holds the substring
  option <path> <option>           an option: documentation, value, declarations, definitions
  package <set path> <package>     how a package of a package set was made
  profiles [<path>]                the Nix profiles of a configuration and what sets each
  checks                           the checks of the caisson top for a system
  check [<name>...]                build the selected checks; --stage, --category,
                                   --rerun-volatile, --no-run, --require-features
  upgrade [<dependency>...]        move pinned dependencies; --updater, --arg,
                                   --dry-run

`topside <verb> --help` describes a verb.
";

fn verb_help(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "tree" => {
            "\
usage: topside <caisson-top> [<global options>] tree [<path>] [--paths]

Lists the configurations nested in the configuration whose manifest is
at the attribute path, as a tree. With no path, it lists the
configurations nested in the caisson top. Each line holds
the integration, the name, the system the configuration is evaluated
for, and the name it is published under, read from the exportRecord of
the caisson top. Beside the caisson top it lists the package configs and their systems.

--paths ends each line with the attribute path of the manifest, which
the other verbs take.

A deferred configuration is listed with where its args came from, and
its child configurations follow it. A configuration whose evaluation
waits for an arg topside lacks is listed as blocked on that arg, and a
configuration that fails with another error as failed.
--discover-deferred finds the args first.
"
        }
        "record" => {
            "\
usage: topside <caisson-top> [<global options>] record [<path>]

Prints every field of the record of the manifest under a separate heading. A
field holding manifests prints their attribute paths, and a field
another verb prints in full is cut to its names or a count, marked with
that verb.
"
        }
        "ancestors" => {
            "\
usage: topside <caisson-top> [<global options>] ancestors [<path>]

Prints the ancestors of the manifest from the caisson top down, and the nearest
ancestor of each integration, as the record holds them.
"
        }
        "dependencies" => {
            "\
usage: topside <caisson-top> [<global options>] dependencies [<path>]

Prints the pin system and its files, the root, and each pinned
dependency with its default updater, url, revision, and narHash. The
root is the source tree of the project, such as self of a flake. The
project declares them in its call to mkLib, and topside reads them from
the manifest of the library that the configuration at the attribute
path runs on. A default updater that upgrades.<name> of mkLib names is
followed by its arguments and the file and line number that declared
it.
"
        }
        "exports" => {
            "\
usage: topside <caisson-top> [<global options>] exports [<path>]

Prints the export record: each published name, the manifest it came
from, the notes, and the positions of the code that named it.
"
        }
        "history" => {
            "\
usage: topside <caisson-top> [<global options>] history [<path>]
               [--ancestors] [--recursive]
               [--operation <registry|layer|declaration>]

Prints the events whose manifest is the manifest at the attribute path,
each with its operation, key, and origin. --ancestors prints the blocks of its ancestors
first, from the caisson top down. --recursive adds the blocks of the manifests
of the configurations nested in the configuration, at any depth.
--operation keeps the events of the operation given.
"
        }
        "selections" => {
            "\
usage: topside <caisson-top> [<global options>] selections [<path>]

Prints the applied moduleImports and how it came to be (the default, the
default appended to, or a reset), the default selection the
configuration gets with the level and file that added each entry, and
what the configuration adds to the defaults of its descendants.
"
        }
        "ecosystems" => {
            "\
usage: topside <caisson-top> [<global options>] ecosystems [<path>]

Lists the source of each ecosystem the configuration is built from, such
as nixpkgs, NixOS, home-manager, and the nixpkgs library, with the
pinned revision of the source and how the source was chosen.
"
        }
        "pkgsets" => {
            "\
usage: topside <caisson-top> [<global options>] pkgsets [<path>]

Prints the package configs visible at the manifest, their systems and
overlays, and the package config the manifest runs on with the level
that selected it.
"
        }
        "namespace" => {
            "\
usage: topside <caisson-top> [<global options>] namespace [<path>]

Prints the names of lib.caisson and lib.caisson-core in the lib the
manifest runs on, names only.
"
        }
        "value" => {
            "\
usage: topside <caisson-top> [<global options>] value <path> <value path>

Prints <value path> under the value of the manifest as nix eval --json prints
it. The attribute path `.` is the caisson top. The value of a module system evaluation result holds
config and options; the value of a package set is the set.
"
        }
        "options" => {
            "\
usage: topside <caisson-top> [<global options>] options <path> [<substring>] [--describe]

Lists the options of the evaluation result whose path holds the substring, each
with its type, the file and line number that declare it, and the
declaration event whose module, with its imports, holds that file.
--describe matches descriptions too. No option value is forced.
"
        }
        "option" => {
            "\
usage: topside <caisson-top> [<global options>] option <path> <option path>

Prints an option: its type, default, example, and description, its merged
value, where it is declared and where it is defined, with the highest
priority named as the lib of the evaluation result names it.
"
        }
        "package" => {
            "\
usage: topside <caisson-top> [<global options>] package
               pkgSets.<config>.children.nixpkgs.<system> <package>

Prints how the package at the attribute path <package> of the set was
made: the steps from the last override down to the callPackage, each
with the names it touched and its position, and at the bottom the
file of the function, the set it resolved from, and the arguments it took
from the set. The package config keeps a traced copy of the set, which
records the callPackage and override steps, and the chain is read from
that copy. topside refuses the chain when the drvPath of the package in the
set differs from its drvPath in the traced copy.
"
        }
        "profiles" => {
            "\
usage: topside <caisson-top> [<global options>] profiles [<path>]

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
usage: topside <caisson-top> [<global options>] checks [--system <system>]

Lists the checks the check record of the caisson top holds for the
system, the system topside runs on when --system is not given: the
name of each check, its category, the system features its derivation
requires, the stages that select it, and its description, then the
configuration that declares each check and the positions of the code
that declare it, the categories the caisson top declares, with the
volatile ones marked, and its stages, with the number of checks each
selects.
"
        }
        "check" => {
            "\
usage: topside <caisson-top> [<global options>] check [<name>...]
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
the system topside runs on unless --system names another.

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
certifiable when no check needs a build, and the verb exits nonzero
when a check needs a build. --no-run refuses --rerun-volatile.

A check whose derivation requires a system feature the local Nix lacks
(nix config show system-features), such as kvm, is skipped with a
warning. --require-features counts such a check as failed instead.
--no-run fetches it, since fetching needs no feature.
"
        }
        "upgrade" => {
            "\
usage: topside <caisson-top> [<global options>] upgrade [<dependency>...]
               [--updater <name>] [--arg <key> <value>]... [--dry-run]

Moves the named pinned dependencies of the caisson top, or every
dependency when none is named. It prints the pin system with the file
that holds the refs and the file that holds the revisions, then the
plan: for each dependency the updater, where its pin stands, where it
goes, and the route of the writer. Then it writes the pin files and prints
each change and the command that made it. --dry-run stops after the
plan and writes nothing.

An updater decides where a dependency goes next. --updater names the
updater for every dependency the command moves, and --arg passes it an
argument, repeated for more. The updater native moves a dependency the
way the tool of its pin system does: nix flake update <name> for a flake
input, npins update <name> for an npins pin, along whatever the pin
tracks. Without --updater, a dependency moves by the default updater
and arguments that upgrades.<name> names in the call to mkLib of the
project, as the record holds them at dependencies.<name>.upgrade, and
natively where upgrades names none. A row whose updater the
command line chose over another default says so, with the default.

topside ships the updaters tag and release:

  tag      the greatest tag of the git remote of the dependency whose name
           matches the argument pattern, a regular expression as
           builtins.match reads it, greatest in builtins.compareVersions
           order; it runs git ls-remote --tags
  release  the newest release of a github:, gitlab:, or sourcehut:
           repository that is not a preview: flagged as a prerelease by
           the forge, or a tag matching previewPattern, by default rc,
           alpha, beta, pre, dev, or nightly in the tag in lower case;
           prefix and upperBound mean what --release-prefix and
           --upper-bound of npins mean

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

The flake writer sets a new ref by replacing the url of the input in
flake.nix, which must write it once as a string literal, and runs nix
flake lock. The npins writer adds the pin again at the chosen tag with
--frozen. Under npins, release is the release tracking of npins: npins update
for a pin that tracks releases, and the pin added again as
release-tracked otherwise. A writer puts the pin files back and fails
when the lock resolves the ref to another revision than the updater
saw.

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
                if command.verb.is_none() {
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

/// The verbs, with the fewest positional arguments each needs and the
/// most it takes.
const VERBS: &[(&str, usize, usize)] = &[
    ("tree", 0, 1),
    ("record", 0, 1),
    ("ancestors", 0, 1),
    ("dependencies", 0, 1),
    ("exports", 0, 1),
    ("history", 0, 1),
    ("selections", 0, 1),
    ("ecosystems", 0, 1),
    ("pkgsets", 0, 1),
    ("namespace", 0, 1),
    ("value", 2, 2),
    ("options", 1, 2),
    ("option", 2, 2),
    ("package", 2, 2),
    ("profiles", 0, 1),
    ("checks", 0, 0),
    ("check", 0, usize::MAX),
    ("upgrade", 0, usize::MAX),
];

const OPERATIONS: [&str; 3] = ["registry", "layer", "declaration"];

fn query_body(verb: &str) -> &'static str {
    match verb {
        "tree" => include_str!("queries/tree.nix"),
        "record" => include_str!("queries/record.nix"),
        "ancestors" => include_str!("queries/ancestors.nix"),
        "dependencies" => include_str!("queries/dependencies.nix"),
        "exports" => include_str!("queries/exports.nix"),
        "history" => include_str!("queries/history.nix"),
        "selections" => include_str!("queries/selections.nix"),
        "ecosystems" => include_str!("queries/ecosystems.nix"),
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
        _ => unreachable!("an unknown verb is refused before its query"),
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

/// The attribute path `package` is given must reach a set:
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
            "package reads a package of a package set; the attribute path of a set is pkgSets.<config>.children.nixpkgs.<system>, and `{}` is not one",
            nix::attr_path(segments)
        )))
    }
}

/// What a command prints on its standard output, and whether it
/// succeeded: `check` prints its report and exits nonzero when a check
/// failed.
struct Printed {
    text: String,
    ok: bool,
}

impl From<String> for Printed {
    fn from(text: String) -> Printed {
        Printed { text, ok: true }
    }
}

/// Refuse the flags of `checks` and `check` on another verb, and
/// `--no-run` beside `--rerun-volatile`.
fn check_flags(verb: &str, command: &Command) -> Result<(), Failure> {
    let check_only = [
        ("--stage", !command.stages.is_empty()),
        ("--category", !command.categories.is_empty()),
        ("--rerun-volatile", command.rerun_volatile),
        ("--no-run", command.no_run),
        ("--require-features", command.require_features),
    ];
    for (flag, given) in check_only {
        if given && verb != "check" {
            return Err(usage_error(format!("{flag} is a flag of check")));
        }
    }
    if command.system.is_some() && verb != "check" && verb != "checks" {
        return Err(usage_error(
            "--system is a flag of checks and check".to_string(),
        ));
    }
    let upgrade_only = [
        ("--updater", command.updater.is_some()),
        ("--arg", !command.upgrade_args.is_empty()),
        ("--dry-run", command.dry_run),
    ];
    for (flag, given) in upgrade_only {
        if given && verb != "upgrade" {
            return Err(usage_error(format!("{flag} is a flag of upgrade")));
        }
    }
    if verb == "upgrade" && !command.overrides.is_empty() {
        return Err(usage_error(
            "upgrade moves the pins in the pin files, and --override-input replaces an input for an evaluation alone; drop --override-input"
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
    let Some(verb) = command.verb.clone() else {
        if command.help {
            return Ok(USAGE.to_string().into());
        }
        return Err(usage_error("no verb given".to_string()));
    };
    let Some(&(_, needed, most)) = VERBS.iter().find(|(name, _, _)| *name == verb) else {
        return Err(usage_error(format!("unknown verb `{verb}`")));
    };
    if command.help {
        return Ok(verb_help(&verb).unwrap_or(USAGE).to_string().into());
    }
    check_flags(&verb, &command)?;
    if command.positional.len() < needed || command.positional.len() > most {
        return Err(usage_error(format!(
            "`{verb}` takes {}",
            match (needed, most) {
                (0, 0) => "no arguments".to_string(),
                (0, 1) => "at most an attribute path".to_string(),
                (1, 2) => "an attribute path and at most one more argument".to_string(),
                _ => "an attribute path and one more argument".to_string(),
            }
        )));
    }
    if let Some(operation) = &command.operation {
        if verb != "history" || !OPERATIONS.contains(&operation.as_str()) {
            return Err(usage_error(format!(
                "--operation is a flag of history, one of {}",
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
                        "--attr goes with --file, and the caisson top found is the flake {reference}"
                    )))
                }
                Some(Source::File { path, .. }) => Source::File {
                    path,
                    attr: command.attr.clone(),
                },
                None => {
                    return Err(Failure(format!(
                        "topside: no flake.nix in {} or a directory above it, and no \
                         default.nix in it; name the caisson top with --flake <ref> or --file <path>",
                        start.display()
                    )))
                }
            }
        }
        _ => {
            return Err(usage_error(
                "name the caisson top with one of --flake <ref> and --file <path>, not both"
                    .to_string(),
            ))
        }
    };
    let top = Top {
        source,
        overrides: command.overrides.clone(),
    };

    // The arguments of `check` are names of checks, and the checks are
    // read at the caisson top.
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
                return Err(usage_error(format!("`{verb}` takes a path")));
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
    };

    // The verb reads one evaluation, which finalizes each deferred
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

    let data = json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))?;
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

/// The evaluations of a command: the caisson top, the arguments every query
/// takes, and the args topside has for the deferred configurations it
/// finalizes, by the JSON of their attribute path.
struct Session<'a> {
    top: &'a Top,
    path: Vec<String>,
    needle: String,
    describe: bool,
    discover: bool,
    system: String,
    /// What the `deferred` query reads of an entry: `entry`,
    /// `discovery` or `cacheable` (`entryInfo` in the prelude).
    read: &'static str,
    /// The args of each deferred configuration, merged, with their
    /// sources (`deferredArgs` in the prelude).
    args: Vec<(String, Json)>,
    label: Option<(String, String)>,
    /// The system whose checks `checks` and `check` read.
    check_system: String,
    /// What the `checks` query reads of each check: `record`,
    /// `selection` or `derivations`.
    check_read: &'static str,
    /// The checks whose derivations the `checks` query reads.
    check_names: Vec<String>,
}

/// Where the args topside has for a deferred configuration came from,
/// the sentence of each source that gave any, the latest first, and
/// what went wrong while finding them.
struct Gathered {
    sources: Vec<String>,
    problem: Option<String>,
}

/// What stopped an evaluation, as `tree` prints it.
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
        ])
    }

    /// `checks` and `check`. `checks` prints the check record for the
    /// system. `check` reads the record without evaluating any
    /// derivation, selects from it, reads the derivations of the
    /// selected checks in a second evaluation, and runs them.
    fn checks(&mut self, verb: &str, command: &Command) -> Result<Printed, Failure> {
        let record = self.eval_checks(if verb == "checks" {
            "record"
        } else {
            "selection"
        })?;
        if verb == "checks" {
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
                "topside: the caisson top has no check record: its manifest has no `checkRecord` field"
                    .to_string(),
            ));
        }
        let options = checks::Options {
            names: command.positional.clone(),
            categories: command.categories.clone(),
            stages: command.stages.clone(),
            rerun_volatile: command.rerun_volatile,
            no_run: command.no_run,
            require_features: command.require_features,
        };
        let all = checks::entries_of(&record);
        checks::check_selectors(&options, &record, &all).map_err(usage_error)?;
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

    /// The `checks` query at the caisson top, reading what `read` names
    /// of each check.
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

    /// The caisson top as it prints, and the name the cache knows it by, read
    /// once.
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

    /// The `deferred` query at `manifest_path`, reading what `read`
    /// names of the entry it finds.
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
    /// when `--discover-deferred` asks for them. Discovery keeps the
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
            // The discovery program may depend on the args known, so
            // it is read from the configuration finalized with them.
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
                        format!("reading its discovery program failed: {message}")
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
    /// The reason when topside could not read which args are cacheable.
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

    /// Keep the args cached for each deferred configuration of the caisson
    /// top, for the evaluations that follow. This reads files alone: an
    /// evaluation finalizes a deferred configuration with the args kept
    /// for its attribute path, so topside does not have to find which
    /// configuration lies on the way first. The name the cache knows
    /// the caisson top by is read only when the cache holds any args.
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
    /// `--discover-deferred` asked for and that failed is an error.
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

    /// What stopped the evaluation of the manifest at `path`, which
    /// `tree` marked as stopped.
    fn stopped_at(&self, path: &[String]) -> String {
        match self.eval_raw("force", path) {
            Ok(_) => "failed".to_string(),
            Err(failure) => stopped_note(&failure),
        }
    }

    /// Finalize each deferred configuration in the data of `tree`, in a
    /// separate evaluation, and put what it holds under it, or the
    /// note of what stopped it. A manifest `tree` marked as stopped gets
    /// the note of what stopped it.
    fn settle_tree(&mut self, data: &mut Json) -> Result<(), Failure> {
        if let Json::Object(members) = data {
            if let Some((_, root)) = members.iter_mut().find(|(key, _)| key == "root") {
                self.settle_children(root)?;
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

/// The caisson top when neither `--flake` nor `--file` names it: the nearest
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
    fn the_caisson_top_is_found_from_the_current_directory() {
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
        let c = parse(&["history", "--flake", ".", "a.b", "--recursive", "--json"]);
        assert_eq!(c.verb.as_deref(), Some("history"));
        assert_eq!(c.flake.as_deref(), Some("."));
        assert_eq!(c.positional, ["a.b"]);
        assert!(c.recursive && c.json);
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
    fn unknown_flags_and_verbs_are_refused() {
        assert!(parse_command(&["--nope".to_string()]).is_err());
        assert!(run(&["--flake".into(), ".".into(), "frobnicate".into()]).is_err());
        assert!(run(&[
            "--flake".into(),
            ".".into(),
            "--file".into(),
            "x".into(),
            "tree".into()
        ])
        .is_err());
        assert!(run(&["--flake".into(), ".".into(), "value".into(), ".".into()]).is_err());
    }

    #[test]
    fn help_needs_no_caisson_top() {
        assert!(run(&["--help".into()])
            .unwrap()
            .text
            .starts_with("topside:"));
        assert!(run(&["history".into(), "--help".into()])
            .unwrap()
            .text
            .contains("--recursive"));
        for (verb, _, _) in VERBS {
            assert!(verb_help(verb).is_some(), "{verb} has no help");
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
        assert_eq!(c.verb.as_deref(), Some("check"));
        assert_eq!(c.positional, ["a", "b"]);
        assert_eq!(c.stages, ["pull-request"]);
        assert_eq!(c.categories, ["eval", "unit"]);
        assert_eq!(c.system.as_deref(), Some("aarch64-linux"));
        assert!(c.rerun_volatile && c.require_features && !c.no_run);
        assert!(parse(&["check", "--no-run"]).no_run);
    }

    /// These are refused before anything is evaluated, so they need no
    /// caisson top.
    #[test]
    fn check_flags_are_refused_where_they_mean_nothing() {
        assert!(
            refused(&["--flake", ".", "check", "--no-run", "--rerun-volatile"])
                .contains("--no-run builds nothing")
        );
        assert!(refused(&["--flake", ".", "tree", "--stage", "x"])
            .contains("--stage is a flag of check"));
        assert!(refused(&["--flake", ".", "checks", "--no-run"])
            .contains("--no-run is a flag of check"));
        assert!(
            refused(&["--flake", ".", "record", "--system", "x86_64-linux"])
                .contains("--system is a flag of checks and check")
        );
        assert!(refused(&["--flake", ".", "checks", "a"]).contains("`checks` takes no arguments"));
        assert!(refused(&["--flake", ".", "check", "--stage"]).contains("--stage takes a value"));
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
