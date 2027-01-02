// SPDX-License-Identifier: MIT
//
// `dependency upgrade`: move the pinned dependencies of the top configuration. The
// record names each dependency, its pin system and its pin files. An
// updater decides where a dependency goes next, and the writer of its
// pin system puts that into the pin files. topside prints the pin
// system and its files, then the plan, a row per dependency, then what
// each writer changed and the command it ran. `--dry-run` stops after
// the plan.
//
// `native` moves a dependency the way the pin system's updater does:
// the flake writer runs `nix flake update <name>`, the npins writer
// `npins update <name>`. The plan takes where a native move goes from
// the same tools run against a copy of the lock: `nix flake update
// --output-lock-file`, and npins in lockfile mode on a copy of
// sources.json.

use crate::eval::{nix_command, Failure, Source, Top};
use crate::format::{table, table_with_gap};
use crate::json::{self, Json};
use crate::pins::{self, LockInput, Point};
use crate::remote;
use crate::updaters::{self, Answer, Installed, Resolved};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The flags of `upgrade`.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The dependencies to move; all of them when empty.
    pub names: Vec<String>,
    pub updater: Option<String>,
    pub args: Vec<(String, String)>,
    pub dry_run: bool,
    pub json: bool,
}

/// The pin systems that have a writer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinSystem {
    Flake,
    Npins,
}

impl PinSystem {
    pub fn name(self) -> &'static str {
        match self {
            PinSystem::Flake => "flake",
            PinSystem::Npins => "npins",
        }
    }
}

/// A pinned dependency as the record holds it: its pin system, its pin
/// files relative to `dir` or else to the root of the top configuration, the
/// url its pin files write, and the input path it follows, for a flake
/// input declared as a `follows`.
#[derive(Clone, Debug, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub system: PinSystem,
    /// The directory of the pin files, `pin.dir`, which a reader given
    /// a directory, `pins.flake-compat` or `pins.npins`, records.
    pub dir: Option<PathBuf>,
    pub refs: String,
    pub revisions: String,
    pub url: String,
    /// The hash the pin files record.
    pub hash: Option<String>,
    pub follows: Option<Vec<String>>,
    /// The default updater the record holds, None for a record without
    /// `upgrade`.
    pub default: Option<DefaultUpdater>,
}

/// The default updater of a dependency, as `upgrades.<name>` of the
/// `mkLib` call names it: `native` where `mkLib` names none.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultUpdater {
    pub updater: String,
    pub args: Vec<(String, Json)>,
}

/// The default of a dependency's `upgrade` record.
fn default_of(upgrade: &Json) -> Option<DefaultUpdater> {
    let updater = upgrade.get("updater").as_str()?;
    Some(DefaultUpdater {
        updater: updater.to_string(),
        args: upgrade.get("args").members().to_vec(),
    })
}

/// The pinned dependencies in the data of the `dependencies` query, and
/// the names of the dependencies without a pin system, such as a path.
/// No pin system moves a dependency without one.
pub fn dependencies_of(data: &Json) -> Result<(Vec<Dependency>, Vec<String>), String> {
    let mut out = Vec::new();
    let mut pinless = Vec::new();
    for (name, dependency) in data.get("dependencies").members() {
        let pin = dependency.get("pin");
        let system = match pin.get("system") {
            Json::Null => {
                pinless.push(name.clone());
                continue;
            }
            Json::String(s) if s == "flake" => PinSystem::Flake,
            Json::String(s) if s == "npins" => PinSystem::Npins,
            other => {
                return Err(format!(
                    "topside: the dependency {name} is pinned by {}, which has no writer; upgrade moves flake inputs and npins pins",
                    other.text()
                ))
            }
        };
        let follows = match pin.get("follows") {
            Json::Array(path) => Some(
                path.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect(),
            ),
            _ => None,
        };
        // `pin.dir` is a path, which the query marks, or an absolute
        // path in a string.
        let dir = match pin.get("dir") {
            Json::String(s) => Some(PathBuf::from(s)),
            marked => marked.get("path").as_str().map(PathBuf::from),
        };
        out.push(Dependency {
            name: name.clone(),
            system,
            dir,
            refs: pin.get("files").get("refs").text(),
            revisions: pin.get("files").get("revisions").text(),
            url: pin.get("url").as_str().unwrap_or("").to_string(),
            hash: pin
                .get("narHash")
                .as_str()
                .or_else(|| pin.get("hash").as_str())
                .map(str::to_string),
            follows,
            default: default_of(dependency.get("upgrade")),
        });
    }
    Ok((out, pinless))
}

/// The updater a dependency moves by, with its arguments, and whether
/// the command line chose it.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub updater: String,
    pub args: Vec<(String, Json)>,
    pub from_command_line: bool,
}

/// The updater of a dependency: the one `--updater` names, or else the
/// default that `upgrades.<name>` of `mkLib` names, which the record holds at
/// `dependencies.<name>.upgrade`. None when neither is there.
pub fn choose(dependency: &Dependency, options: &Options) -> Option<Choice> {
    match &options.updater {
        Some(updater) => Some(Choice {
            updater: updater.clone(),
            args: options
                .args
                .iter()
                .map(|(k, v)| (k.clone(), Json::String(v.clone())))
                .collect(),
            from_command_line: true,
        }),
        None => dependency.default.as_ref().map(|default| Choice {
            updater: default.updater.clone(),
            args: default.args.clone(),
            from_command_line: false,
        }),
    }
}

/// The note of a row whose updater or arguments the command line chose
/// over a different default named in `mkLib`: it names the default's
/// updater and arguments.
pub fn override_note(dependency: &Dependency, choice: &Choice) -> Option<String> {
    let default = dependency.default.as_ref()?;
    let same = default.updater == choice.updater && default.args == choice.args;
    (choice.from_command_line && !same).then(|| {
        let mut parts = vec![default.updater.clone()];
        parts.extend(default.args.iter().map(|(key, value)| arg_text(key, value)));
        format!(
            "(command line; the default in mkLib is {})",
            parts.join(", ")
        )
    })
}

/// A row of the plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub updater: String,
    pub from: Point,
    /// Where the dependency goes; None when nothing was run for it.
    pub to: Option<Point>,
    /// The writer's route, or why nothing was run.
    pub by: String,
    /// What follows the route on the row: the arguments, and notes.
    pub notes: Vec<String>,
    /// A line printed under the row.
    pub hint: Option<String>,
    /// Whether the dependency was refused, which stops every write.
    pub refused: bool,
}

impl Row {
    fn json(&self) -> Json {
        Json::Object(vec![
            ("name".to_string(), Json::String(self.name.clone())),
            ("updater".to_string(), Json::String(self.updater.clone())),
            ("from".to_string(), self.from.json()),
            (
                "to".to_string(),
                self.to.as_ref().map(Point::json).unwrap_or(Json::Null),
            ),
            ("by".to_string(), Json::String(self.by.clone())),
            (
                "notes".to_string(),
                Json::Array(self.notes.iter().cloned().map(Json::String).collect()),
            ),
            ("refused".to_string(), Json::Bool(self.refused)),
        ])
    }
}

/// The first line: the top configuration, its pin systems, and the files that
/// hold the refs and the revisions.
pub fn header(label: &str, dependencies: &[Dependency]) -> String {
    let mut systems: Vec<&str> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for dependency in dependencies {
        if !systems.contains(&dependency.system.name()) {
            systems.push(dependency.system.name());
        }
        let text = if dependency.refs == dependency.revisions {
            format!("refs and revisions in {}", dependency.refs)
        } else {
            format!(
                "refs in {}, revisions in {}",
                dependency.refs, dependency.revisions
            )
        };
        if !files.contains(&text) {
            files.push(text);
        }
    }
    if systems.is_empty() {
        return format!("{label}   no pinned dependencies\n");
    }
    format!(
        "{label}   pins from {}   ({})\n",
        systems.join(", "),
        files.join("; ")
    )
}

/// The plan: a table of the rows under the column names, each row's
/// hint on a line under it.
pub fn plan_text(rows: &[Row]) -> String {
    let mut table_rows = vec![vec![
        "source".to_string(),
        "updater".to_string(),
        "from".to_string(),
        "to".to_string(),
        "by".to_string(),
    ]];
    for row in rows {
        let mut by = vec![row.by.clone()];
        by.extend(row.notes.iter().cloned());
        table_rows.push(vec![
            row.name.clone(),
            row.updater.clone(),
            row.from.text(),
            row.to
                .as_ref()
                .map(Point::text)
                .unwrap_or_else(|| "(not run)".to_string()),
            by.join("   "),
        ]);
    }
    let text = table(&table_rows, 0);
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        out.push_str(line);
        out.push('\n');
        if i > 0 {
            if let Some(hint) = &rows[i - 1].hint {
                out.push_str(&format!("  {hint}\n"));
            }
        }
    }
    out
}

/// A line a writer prints: a change to a pin file, or a command it ran.
#[derive(Clone, Debug, PartialEq)]
pub enum Written {
    Set(Vec<String>),
    Ran(String),
}

/// The writers' lines, the changes of a run of consecutive changes
/// aligned two spaces apart.
pub fn written_text(lines: &[Written]) -> String {
    let mut out = String::new();
    let mut block: Vec<Vec<String>> = Vec::new();
    for line in lines {
        match line {
            Written::Set(cells) => block.push(cells.clone()),
            Written::Ran(command) => {
                out.push_str(&table_with_gap(&block, 0, 2));
                block.clear();
                out.push_str(command);
                out.push('\n');
            }
        }
    }
    out.push_str(&table_with_gap(&block, 0, 2));
    out
}

/// A change to a pin file, as the writer prints it.
fn set_line(file: &str, name: &str, from: &Point, to: &Point) -> Written {
    Written::Set(vec![
        file.to_string(),
        name.to_string(),
        from.text(),
        "set to".to_string(),
        to.text(),
    ])
}

/// A command as it prints, each word quoted where the shell needs it.
pub fn command_text(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            let plain = !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,%^".contains(c));
            if plain {
                w.clone()
            } else {
                format!("'{}'", w.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ------------------------------------------------------------- running

/// Run a program, returning its standard output, or a failure holding
/// the command and what it printed on standard error.
fn run_tool(mut command: Command, shown: &str) -> Result<String, Failure> {
    let output = command
        .output()
        .map_err(|e| Failure(format!("topside: cannot run {shown}: {e}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(Failure(format!(
            "topside: {shown} failed:\n{}",
            String::from_utf8_lossy(&output.stderr).trim_end()
        )))
    }
}

/// `npins`, or the program `$TOPSIDE_NPINS` names.
fn npins_command() -> Command {
    Command::new(std::env::var("TOPSIDE_NPINS").unwrap_or_else(|_| "npins".to_string()))
}

/// A directory for the copies the plan runs the pin tools against,
/// removed when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, Failure> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "topside-upgrade-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| Failure(format!("topside: creating {}: {e}", dir.display())))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_json(path: &Path) -> Result<Json, Failure> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| Failure(format!("topside: reading {}: {e}", path.display())))?;
    json::parse(&text).map_err(|e| Failure(format!("topside: {}: {e}", path.display())))
}

/// The directory a local flake lives in, from what `nix flake metadata`
/// resolved it to: a `path` flake or a `git` flake with a `file://`
/// url, with its `dir`. None for a flake fetched from elsewhere, and
/// for a flake in the Nix store, which is read-only.
pub fn local_flake_dir(resolved: &Json) -> Option<PathBuf> {
    let base = match resolved.get("type").as_str()? {
        "path" => PathBuf::from(resolved.get("path").as_str()?),
        "git" => {
            let url = resolved.get("url").as_str()?;
            let path = url.strip_prefix("file://")?;
            PathBuf::from(path.split('?').next().unwrap_or(path))
        }
        _ => return None,
    };
    if base.starts_with("/nix/store") {
        return None;
    }
    Some(match resolved.get("dir").as_str() {
        Some(dir) if !dir.is_empty() => base.join(dir),
        _ => base,
    })
}

/// The facts about the top configuration that `upgrade` uses beside
/// its record: the directory its pin files are relative to, when it is
/// on this machine, and for a flake its reference and its lock.
struct Layout {
    dir: Option<PathBuf>,
    flake: Option<String>,
    lock: Json,
}

fn layout(top: &Top, data: &Json) -> Result<Layout, Failure> {
    match &top.source {
        Source::Flake(reference) => {
            let mut command = nix_command();
            command.args([
                "flake",
                "metadata",
                "--json",
                "--no-write-lock-file",
                reference,
            ]);
            let text = run_tool(command, &format!("nix flake metadata {reference}"))?;
            let metadata = json::parse(&text)
                .map_err(|e| Failure(format!("topside: nix flake metadata printed {e}")))?;
            let dir = local_flake_dir(metadata.get("resolved"));
            // A local flake with no lock file pins no input, so no pin
            // has a place to move from.
            if let Some(dir) = &dir {
                if !dir.join("flake.lock").exists() {
                    return Err(Failure(format!(
                        "topside: the flake {reference} has no flake.lock; lock it with `nix flake lock` first"
                    )));
                }
            }
            Ok(Layout {
                dir,
                flake: Some(reference.clone()),
                lock: metadata.get("locks").clone(),
            })
        }
        Source::File { path, .. } => {
            // The root of a flakeless top configuration is the location that
            // its root records. When the root records no location, or a
            // location in the store, the directory of the file stands
            // for the root. A dependency whose pin keeps `dir` reads its
            // pin files there instead.
            let root = data.get("root").get("path").as_str().unwrap_or("");
            let dir = if !root.is_empty() && !root.starts_with("/nix/store/") {
                PathBuf::from(root)
            } else {
                let file = std::fs::canonicalize(path)
                    .map_err(|e| Failure(format!("topside: the top configuration {path}: {e}")))?;
                if file.is_dir() {
                    file
                } else {
                    file.parent().map(Path::to_path_buf).unwrap_or(file)
                }
            };
            Ok(Layout {
                dir: Some(dir),
                flake: None,
                lock: Json::Null,
            })
        }
    }
}

/// The directory a dependency's pin files are relative to: `pin.dir`,
/// or else the directory `layout` takes for the root of the caisson
/// top, when that root is a directory on this machine.
fn pin_dir(layout: &Layout, dependency: &Dependency) -> Option<PathBuf> {
    dependency.dir.clone().or_else(|| layout.dir.clone())
}

/// The flake whose lock pins a flake input. For a flake top configuration,
/// that flake is the top configuration. For a top configuration evaluated
/// from a file, such as one whose pins `pins.flake-compat` reads from a flake.lock,
/// it is the directory that holds the lock, as a `path:` flake.
fn flake_of(layout: &Layout, dependency: &Dependency) -> Result<String, Failure> {
    if let Some(reference) = &layout.flake {
        return Ok(reference.clone());
    }
    let lock = pin_dir(layout, dependency).map(|dir| dir.join(&dependency.revisions));
    match lock.as_deref().and_then(Path::parent) {
        Some(dir) if !dir.as_os_str().is_empty() => Ok(format!("path:{}", dir.display())),
        _ => Err(Failure(format!(
            "topside: no directory on this machine is known to hold {}, the lock of the flake input {}, so upgrade cannot move the input",
            dependency.revisions, dependency.name
        ))),
    }
}

/// Refuse a flake input of a top configuration evaluated from a file
/// whose pin records no directory, when the directory that `layout`
/// takes for its root holds no lock file. `pins.flake` makes such a
/// pin: it gets the inputs of a flake, whose `self` is a store path,
/// and not the flake's directory.
fn check_pin_dir(layout: &Layout, dependency: &Dependency) -> Result<(), Failure> {
    if layout.flake.is_some() || dependency.dir.is_some() {
        return Ok(());
    }
    match &layout.dir {
        Some(dir) if !dir.join(&dependency.revisions).exists() => Err(Failure(format!(
            "topside: the pin of {} records no directory, and {}, the directory of the top configuration, holds no {}; move a pins.flake pin through its flake with --flake",
            dependency.name,
            dir.display(),
            dependency.revisions
        ))),
        _ => Ok(()),
    }
}

/// The flake lock that pins a flake input before a write: what `nix
/// flake metadata` read for a flake top configuration, and the lock
/// file for a top configuration evaluated from a file.
fn lock_of(layout: &Layout, dependency: &Dependency) -> Result<Json, Failure> {
    if layout.flake.is_some() {
        return Ok(layout.lock.clone());
    }
    flake_of(layout, dependency)?;
    lock_after(layout, dependency)
}

/// The flake lock file a flake writer reads after a write.
fn lock_after(layout: &Layout, dependency: &Dependency) -> Result<Json, Failure> {
    match pin_dir(layout, dependency) {
        Some(dir) => read_json(&dir.join(&dependency.revisions)),
        None => Ok(layout.lock.clone()),
    }
}

// ---------------------------------------------------------------- plan

/// A flake input that a program updater moved: to a new ref, which the
/// flake writer sets in flake.nix by replacing the url string, or to a
/// new revision of the ref it names, which `nix flake lock
/// --override-input` writes into the lock alone.
#[derive(Clone, Debug)]
struct FlakeMove {
    name: String,
    /// The flake whose lock pins the input (`flake_of`).
    flake: String,
    /// The url string flake.nix writes and the url that replaces it.
    set: Option<(String, String)>,
    /// The url `--override-input` takes, for a move of the revision.
    override_url: Option<String>,
    rev: String,
}

/// An npins command the writer runs for a pin, with the ref and the
/// revision the pin must hold after it when a program updater gave
/// them.
#[derive(Clone, Debug)]
struct NpinsMove {
    /// The directory the pin file is relative to (`pin_dir`).
    dir: PathBuf,
    file: String,
    name: String,
    /// The words after `npins` and its pin file flags.
    words: Vec<String>,
    expect: Option<(String, String)>,
}

/// What the writers do once the plan holds. The native flake moves are
/// grouped by flake, and the native npins moves by directory and pin
/// file.
#[derive(Default)]
struct Moves {
    flake_native: Vec<(String, Vec<String>)>,
    flake_moves: Vec<FlakeMove>,
    npins_native: Vec<(PathBuf, String, Vec<String>)>,
    npins_moves: Vec<NpinsMove>,
}

/// The npins writer's flags for a pin file: none for npins/sources.json,
/// which npins reads by default, `-d <dir>` for another sources.json,
/// `--lock-file <file>` for a file of another name.
fn npins_flags(file: &str) -> Vec<String> {
    let path = Path::new(file);
    let dir = path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    match path.file_name().and_then(|n| n.to_str()) {
        Some("sources.json") if dir == "npins" => Vec::new(),
        Some("sources.json") => {
            vec![
                "-d".to_string(),
                if dir.is_empty() { ".".to_string() } else { dir },
            ]
        }
        _ => vec!["--lock-file".to_string(), file.to_string()],
    }
}

/// An argument as the plan prints it: `pattern "^v[0-9]+$"`.
pub fn arg_text(key: &str, value: &Json) -> String {
    match value {
        Json::String(s) => format!("{key} {}", crate::nix::display_string(s)),
        other => format!("{key} {}", other.compact()),
    }
}

/// The flake reference types whose url names a ref.
const REF_TYPES: [&str; 5] = ["github", "gitlab", "sourcehut", "git", "mercurial"];

/// The `original` attrs of a flake input moved to `reference`, or to
/// `rev` of the ref it names: a forge url names a ref or a revision,
/// and a git url names a ref and a revision.
fn moved_original(original: &Json, reference: Option<&str>, rev: Option<&str>) -> Json {
    let forge = matches!(
        original.get("type").as_str(),
        Some("github" | "gitlab" | "sourcehut")
    );
    let mut members: Vec<(String, Json)> = original
        .members()
        .iter()
        .filter(|(k, _)| k != "rev" && !(k == "ref" && (reference.is_some() || forge)))
        .cloned()
        .collect();
    if let Some(reference) = reference {
        members.push(("ref".to_string(), Json::String(reference.to_string())));
    }
    if let Some(rev) = rev {
        members.push(("rev".to_string(), Json::String(rev.to_string())));
    }
    Json::Object(members)
}

/// Flake references as strings, rendered by `builtins.flakeRefToString`,
/// so a url reads as Nix writes it.
fn render_flake_refs(refs: &[Json]) -> Result<Vec<String>, Failure> {
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let expr = format!(
        "map builtins.flakeRefToString (builtins.fromJSON {})",
        crate::nix::escape_string(&Json::Array(refs.to_vec()).compact())
    );
    let mut command = nix_command();
    command.args(["eval", "--json", "--expr", &expr]);
    let text = run_tool(command, "nix eval of builtins.flakeRefToString")?;
    let data = json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))?;
    Ok(data
        .as_array()
        .iter()
        .map(|s| s.as_str().unwrap_or("").to_string())
        .collect())
}

/// How many times `needle` occurs in `text`.
fn occurrences(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

/// The words of `npins add` that name a pin's repository again, from
/// its `repository` in sources.json.
fn npins_repository_words(pin: &Json) -> Result<Vec<String>, String> {
    let repository = pin.get("repository");
    let s = |key: &str| repository.get(key).text();
    let mut words = match repository.get("type").as_str() {
        Some("GitHub") => vec!["github".to_string(), s("owner"), s("repo")],
        Some("GitLab") => {
            if repository.get("private_token").as_str().is_some() {
                return Err(
                    "the pin fetches its repository with a private token, which the npins writer does not pass on"
                        .to_string(),
                );
            }
            let mut words = vec!["gitlab".to_string()];
            words.extend(s("repo_path").split('/').map(str::to_string));
            words.extend(["--server".to_string(), s("server")]);
            words
        }
        Some("Forgejo") => vec!["forgejo".to_string(), s("server"), s("owner"), s("repo")],
        Some("Git") => vec![
            "git".to_string(),
            s("url"),
            "--forge".to_string(),
            "none".to_string(),
        ],
        other => {
            return Err(format!(
                "an npins pin of type {} names no repository to move along",
                pin.get("type").as_str().or(other).unwrap_or("unknown")
            ))
        }
    };
    if pin.get("submodules").as_bool() == Some(true) {
        words.push("--submodules".to_string());
    }
    Ok(words)
}

/// How a dependency moves.
enum Route {
    Native,
    /// `release` under npins: npins' release tracking.
    NpinsRelease,
    Program {
        path: PathBuf,
        origin: String,
    },
    Missing {
        hint: String,
    },
}

fn route_of(installed: &Installed, dependency: &Dependency, choice: &Choice) -> Route {
    match installed.resolve(&choice.updater) {
        Resolved::Native => Route::Native,
        _ if dependency.system == PinSystem::Npins && choice.updater == "release" => {
            Route::NpinsRelease
        }
        Resolved::Program { path, origin } => Route::Program { path, origin },
        Resolved::Missing { hint } => Route::Missing { hint },
    }
}

/// Plan the native moves of the inputs of the flake `reference`: `nix
/// flake update` writes the lock it would write to a copy, and the rows
/// compare it with the lock.
fn plan_flake_native(
    reference: &str,
    rows: &mut [Row],
    names: &[String],
    moves: &mut Moves,
) -> Result<(), Failure> {
    if names.is_empty() {
        return Ok(());
    }
    let mut moving = Vec::new();
    let scratch = Scratch::new()?;
    let output = scratch.0.join("flake.lock");
    let mut command = nix_command();
    command.args(["flake", "update"]);
    command.args(names);
    command.args(["--flake", reference, "--output-lock-file"]);
    command.arg(&output);
    run_tool(
        command,
        &format!("nix flake update {} --flake {reference}", names.join(" ")),
    )?;
    let updated = read_json(&output)?;
    for row in rows.iter_mut().filter(|r| names.contains(&r.name)) {
        let to = pins::lock_input(&updated, &row.name)
            .map(|input| pins::flake_point(&input))
            .unwrap_or_default();
        if to.rev == row.from.rev && to.nar_hash == row.from.nar_hash {
            row.by = "(unchanged)".to_string();
        } else {
            row.by = format!("nix flake update {}", row.name);
            moving.push(row.name.clone());
        }
        row.to = Some(to);
    }
    if !moving.is_empty() {
        moves.flake_native.push((reference.to_string(), moving));
    }
    Ok(())
}

/// Run npins in lockfile mode on a copy of a pin file, and return the
/// copy as it is after.
fn npins_on_copy(dir: &Path, file: &str, commands: &[Vec<String>]) -> Result<Json, Failure> {
    let scratch = Scratch::new()?;
    let copy = scratch.0.join("sources.json");
    std::fs::copy(dir.join(file), &copy)
        .map_err(|e| Failure(format!("topside: copying {file}: {e}")))?;
    for words in commands {
        let mut command = npins_command();
        command.arg("--lock-file").arg(&copy).args(words);
        let mut shown = vec!["npins".to_string()];
        shown.extend(words.iter().cloned());
        run_tool(command, &command_text(&shown))?;
    }
    read_json(&copy)
}

/// Plan the native moves of npins pins in a pin file: npins updates a
/// copy of the file, and the rows compare it with the file.
fn plan_npins_native(
    dir: &Path,
    file: &str,
    rows: &mut [Row],
    names: &[String],
    moves: &mut Moves,
) -> Result<(), Failure> {
    let sources = read_json(&dir.join(file))?;
    let mut words = vec!["update".to_string()];
    words.extend(names.iter().cloned());
    let updated = npins_on_copy(dir, file, &[words])?;
    let mut moving = Vec::new();
    for row in rows.iter_mut().filter(|r| names.contains(&r.name)) {
        let to = pins::npins_pin(&updated, &row.name)
            .map(pins::npins_point)
            .unwrap_or_default();
        let frozen = pins::npins_pin(&sources, &row.name).is_some_and(pins::npins_frozen);
        if to == row.from {
            row.by = "(unchanged)".to_string();
            if frozen {
                row.notes
                    .push("frozen, so npins update leaves it".to_string());
            }
        } else {
            row.by = format!("npins update {}", row.name);
            moving.push(row.name.clone());
        }
        row.to = Some(to);
    }
    if !moving.is_empty() {
        moves
            .npins_native
            .push((dir.to_path_buf(), file.to_string(), moving));
    }
    Ok(())
}

/// Plan `release` under npins: npins' release tracking. A pin that
/// tracks releases with the bound and prefix given is updated; any
/// other pin is added again as release-tracked. npins runs on a copy of
/// the pin file, and the row reads the copy.
fn plan_npins_release(
    dir: &Path,
    dependency: &Dependency,
    pin: &Json,
    choice: &Choice,
    row: &mut Row,
    moves: &mut Moves,
) -> Result<(), Failure> {
    row.by = "npins' release tracking".to_string();
    row.notes
        .push("(release is native under npins)".to_string());
    row.notes
        .extend(choice.args.iter().map(|(key, value)| arg_text(key, value)));
    let mut prefix = None;
    let mut upper_bound = None;
    for (key, value) in &choice.args {
        let text = value
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| value.compact());
        match key.as_str() {
            "prefix" => prefix = Some(text),
            "upperBound" => upper_bound = Some(text),
            other => {
                row.refused = true;
                row.notes.push(format!(
                    "refused: npins' release tracking takes the arguments prefix and upperBound, and {other} is not one of them"
                ));
                return Ok(());
            }
        }
    }
    let tracks_releases = pin.get("type").as_str() == Some("GitRelease")
        && !pins::npins_frozen(pin)
        && pin.get("release_prefix").as_str().map(str::to_string) == prefix
        && pin.get("version_upper_bound").as_str().map(str::to_string) == upper_bound;
    let words = if tracks_releases {
        vec!["update".to_string(), dependency.name.clone()]
    } else {
        let mut words = vec!["add".to_string()];
        match npins_repository_words(pin) {
            Ok(repository) => words.extend(repository),
            Err(reason) => {
                row.refused = true;
                row.notes.push(format!("refused: {reason}"));
                return Ok(());
            }
        }
        words.extend(["--name".to_string(), dependency.name.clone()]);
        if let Some(prefix) = prefix {
            words.extend(["--release-prefix".to_string(), prefix]);
        }
        if let Some(bound) = upper_bound {
            words.extend(["--upper-bound".to_string(), bound]);
        }
        words
    };
    let updated = npins_on_copy(dir, &dependency.refs, std::slice::from_ref(&words))?;
    let to = pins::npins_pin(&updated, &dependency.name)
        .map(pins::npins_point)
        .unwrap_or_default();
    if to == row.from && tracks_releases {
        row.by = "(unchanged)".to_string();
    } else {
        moves.npins_moves.push(NpinsMove {
            dir: dir.to_path_buf(),
            file: dependency.refs.clone(),
            name: dependency.name.clone(),
            words,
            expect: None,
        });
    }
    row.to = Some(to);
    Ok(())
}

/// Plan the move an updater program answered, under the writer of the
/// dependency's pin system. A flake input moves in the flake `flake`,
/// whose lock is `lock`. An npins pin moves in the file `sources`, read
/// from `dir`.
#[allow(clippy::too_many_arguments)]
fn plan_program_move(
    dir: &Path,
    flake: &str,
    lock: &Json,
    dependency: &Dependency,
    answer: &Answer,
    row: &mut Row,
    flake_moves: &mut Vec<(FlakeMove, Json, Json)>,
    moves: &mut Moves,
    sources: &Json,
) {
    let to = Point {
        reference: Some(answer.reference.clone()),
        rev: Some(answer.rev.clone()),
        nar_hash: None,
    };
    row.to = Some(to.clone());
    // An updater answers a ref and a revision, so those two decide.
    if to.reference == row.from.reference && to.rev == row.from.rev {
        row.by = "(unchanged)".to_string();
        return;
    }
    let ref_moved = row.from.reference.as_deref() != Some(answer.reference.as_str());
    match dependency.system {
        PinSystem::Flake => {
            let Some(LockInput::Node { original, .. }) = pins::lock_input(lock, &dependency.name)
            else {
                row.refused = true;
                row.notes
                    .push("refused: the lock has no entry for it".to_string());
                return;
            };
            let kind = original.get("type").text();
            if !REF_TYPES.contains(&kind.as_str()) {
                row.refused = true;
                row.notes.push(format!(
                    "refused: a flake input of type {kind} names no ref"
                ));
                return;
            }
            let moved = if ref_moved {
                moved_original(&original, Some(&answer.reference), None)
            } else {
                moved_original(&original, None, Some(&answer.rev))
            };
            flake_moves.push((
                FlakeMove {
                    name: dependency.name.clone(),
                    flake: flake.to_string(),
                    set: None,
                    override_url: None,
                    rev: answer.rev.clone(),
                },
                original,
                moved,
            ));
        }
        PinSystem::Npins => {
            let Some(pin) = pins::npins_pin(sources, &dependency.name) else {
                row.refused = true;
                row.notes
                    .push(format!("refused: {} has no such pin", dependency.refs));
                return;
            };
            let repository = match npins_repository_words(pin) {
                Ok(words) => words,
                Err(reason) => {
                    row.refused = true;
                    row.notes.push(format!("refused: {reason}"));
                    return;
                }
            };
            let mut words = vec!["add".to_string()];
            words.extend(repository);
            words.extend(["--name".to_string(), dependency.name.clone()]);
            let branch = pin.get("branch").as_str();
            if !ref_moved && branch.is_some() {
                words.extend([
                    "--branch".to_string(),
                    branch.unwrap_or_default().to_string(),
                    "--at".to_string(),
                    answer.rev.clone(),
                ]);
            } else {
                words.extend(["--at".to_string(), answer.reference.clone()]);
            }
            words.push("--frozen".to_string());
            moves.npins_moves.push(NpinsMove {
                dir: dir.to_path_buf(),
                file: dependency.refs.clone(),
                name: dependency.name.clone(),
                words,
                expect: Some((answer.reference.clone(), answer.rev.clone())),
            });
        }
    }
}

/// Render the urls of the flake moves and check that flake.nix writes
/// each url being replaced exactly once, as a string literal.
fn settle_flake_moves(
    layout: &Layout,
    dependencies: &[Dependency],
    pending: Vec<(FlakeMove, Json, Json)>,
    rows: &mut [Row],
    moves: &mut Moves,
) -> Result<(), Failure> {
    let mut refs = Vec::new();
    for (_, original, moved) in &pending {
        refs.push(original.clone());
        refs.push(moved.clone());
    }
    let urls = render_flake_refs(&refs)?;
    for (i, (mut flake_move, _, _)) in pending.into_iter().enumerate() {
        let old = urls[2 * i].clone();
        let new = urls[2 * i + 1].clone();
        let Some(row) = rows.iter_mut().find(|r| r.name == flake_move.name) else {
            continue;
        };
        let ref_moved = row.from.reference != row.to.as_ref().and_then(|t| t.reference.clone());
        if !ref_moved {
            flake_move.override_url = Some(new);
            moves.flake_moves.push(flake_move);
            continue;
        }
        let dependency = dependencies.iter().find(|d| d.name == flake_move.name);
        let refs_file = dependency
            .map(|d| d.refs.clone())
            .unwrap_or_else(|| "flake.nix".to_string());
        let dir = dependency.and_then(|d| pin_dir(layout, d));
        if let Some(dir) = &dir {
            let text = std::fs::read_to_string(dir.join(&refs_file)).map_err(|e| {
                Failure(format!(
                    "topside: reading {}: {e}",
                    dir.join(&refs_file).display()
                ))
            })?;
            let count = occurrences(&text, &format!("\"{old}\""));
            if count != 1 {
                row.refused = true;
                row.notes.push(format!(
                    "refused: {refs_file} writes the url of {} as the string {} {}; the flake writer replaces a url written once as a string literal",
                    flake_move.name,
                    crate::nix::display_string(&old),
                    if count == 0 {
                        "nowhere".to_string()
                    } else {
                        format!("{count} times")
                    }
                ));
                continue;
            }
        }
        flake_move.set = Some((old, new));
        moves.flake_moves.push(flake_move);
    }
    Ok(())
}

/// The rows of the plan and the moves the writers make from them.
fn plan(
    layout: &Layout,
    dependencies: &[Dependency],
    options: &Options,
) -> Result<(Vec<Row>, Moves), Failure> {
    let mut rows = Vec::new();
    let mut moves = Moves::default();
    let mut flake_native: Vec<(String, Vec<String>)> = Vec::new();
    let mut npins_native: Vec<(PathBuf, String, Vec<String>)> = Vec::new();
    let mut pending_flake = Vec::new();
    let mut sources_cache: Vec<(PathBuf, Json)> = Vec::new();
    let installed = Installed::load().map_err(Failure)?;
    for dependency in dependencies {
        let chosen = choose(dependency, options);
        let mut row = Row {
            name: dependency.name.clone(),
            updater: chosen
                .as_ref()
                .map(|c| c.updater.clone())
                .unwrap_or_else(|| "(none)".to_string()),
            ..Row::default()
        };
        let dir = pin_dir(layout, dependency).unwrap_or_default();
        let mut sources = Json::Null;
        let mut flake = String::new();
        let mut lock = Json::Null;
        match dependency.system {
            PinSystem::Flake => {
                check_pin_dir(layout, dependency)?;
                flake = flake_of(layout, dependency)?;
                lock = lock_of(layout, dependency)?;
                if let Some(input) = pins::lock_input(&lock, &dependency.name) {
                    row.from = pins::flake_point(&input);
                }
            }
            PinSystem::Npins => {
                let file = dir.join(&dependency.refs);
                if !sources_cache.iter().any(|(f, _)| *f == file) {
                    sources_cache.push((file.clone(), read_json(&file)?));
                }
                sources = sources_cache
                    .iter()
                    .find(|(f, _)| *f == file)
                    .map(|(_, s)| s.clone())
                    .unwrap_or(Json::Null);
                if let Some(pin) = pins::npins_pin(&sources, &dependency.name) {
                    row.from = pins::npins_point(pin);
                }
            }
        }
        if let Some(path) = &dependency.follows {
            row.from = Point {
                reference: Some(format!("follows {}", path.join("/"))),
                rev: None,
                nar_hash: None,
            };
            row.by = "no lock entry; it moves with the input it follows".to_string();
            rows.push(row);
            continue;
        }
        let Some(choice) = chosen else {
            row.by = "the record of this dependency has no `upgrade` field, so it holds no default updater; name the updater with --updater".to_string();
            row.refused = true;
            rows.push(row);
            continue;
        };
        row.notes = choice
            .args
            .iter()
            .map(|(key, value)| arg_text(key, value))
            .collect();
        match route_of(&installed, dependency, &choice) {
            Route::Missing { hint } => {
                row.by = format!("no updater named {} is installed here", choice.updater);
                row.hint = Some(hint);
                row.notes.clear();
                row.refused = true;
            }
            Route::Native if !choice.args.is_empty() => {
                row.by = "native takes no arguments".to_string();
                row.notes.clear();
                row.refused = true;
            }
            Route::Native => match dependency.system {
                PinSystem::Flake => match flake_native.iter_mut().find(|(f, _)| *f == flake) {
                    Some((_, names)) => names.push(dependency.name.clone()),
                    None => flake_native.push((flake.clone(), vec![dependency.name.clone()])),
                },
                PinSystem::Npins => {
                    match npins_native
                        .iter_mut()
                        .find(|(d, f, _)| *d == dir && *f == dependency.refs)
                    {
                        Some((_, _, names)) => names.push(dependency.name.clone()),
                        None => npins_native.push((
                            dir.clone(),
                            dependency.refs.clone(),
                            vec![dependency.name.clone()],
                        )),
                    }
                }
            },
            Route::NpinsRelease => {
                let pin = pins::npins_pin(&sources, &dependency.name)
                    .cloned()
                    .unwrap_or(Json::Null);
                row.notes.clear();
                plan_npins_release(&dir, dependency, &pin, &choice, &mut row, &mut moves)?;
            }
            Route::Program { path, origin } => {
                row.by = format!("{}  ({origin})", choice.updater);
                let request = updaters::Request {
                    name: &dependency.name,
                    url: &dependency.url,
                    reference: row.from.reference.as_deref(),
                    rev: row.from.rev.as_deref(),
                    hash: dependency.hash.as_deref(),
                    args: &choice.args,
                };
                let env = updaters::environment(&dependency.url);
                match updaters::run(&path, &request, &env) {
                    Ok(answer) => plan_program_move(
                        &dir,
                        &flake,
                        &lock,
                        dependency,
                        &answer,
                        &mut row,
                        &mut pending_flake,
                        &mut moves,
                        &sources,
                    ),
                    Err(reason) => {
                        let prefix = format!("{}: ", choice.updater);
                        let reason = reason.strip_prefix(&prefix).unwrap_or(&reason);
                        row.refused = true;
                        row.notes.push(format!("failed: {reason}"));
                    }
                }
            }
        }
        if let Some(note) = override_note(dependency, &choice) {
            row.notes.push(note);
        }
        rows.push(row);
    }
    for (flake, names) in &flake_native {
        plan_flake_native(flake, &mut rows, names, &mut moves)?;
    }
    for (dir, file, names) in &npins_native {
        plan_npins_native(dir, file, &mut rows, names, &mut moves)?;
    }
    settle_flake_moves(layout, dependencies, pending_flake, &mut rows, &mut moves)?;
    Ok((rows, moves))
}

// --------------------------------------------------------------- write

/// The pin files a write may change, read before it, to put back when
/// a write is refused halfway.
struct Backup(Vec<(PathBuf, Vec<u8>)>);

impl Backup {
    fn take(paths: &[PathBuf]) -> Backup {
        Backup(
            paths
                .iter()
                .filter_map(|p| std::fs::read(p).ok().map(|bytes| (p.clone(), bytes)))
                .collect(),
        )
    }

    fn restore(&self) {
        for (path, bytes) in &self.0 {
            let _ = std::fs::write(path, bytes);
        }
    }
}

/// Whether the revision npins recorded for `reference` is `rev`: the
/// commit itself, or for an annotated tag the tag object that names it,
/// as `git ls-remote` of the pin's repository shows.
fn npins_resolved_to(remote: Option<&str>, recorded: &str, reference: &str, rev: &str) -> bool {
    if recorded == rev {
        return true;
    }
    let Some(remote) = remote else {
        return false;
    };
    let tag = format!("refs/tags/{reference}");
    let peeled = format!("{tag}^{{}}");
    let mut command = Command::new("git");
    command.args(["ls-remote", "--", remote, &tag, &peeled]);
    let Ok(text) = run_tool(command, "git ls-remote") else {
        return false;
    };
    let lines: Vec<(&str, &str)> = text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    lines.contains(&(recorded, tag.as_str())) && lines.contains(&(rev, peeled.as_str()))
}

/// Make the moves of the plan, returning the writers' lines.
fn write(
    layout: &Layout,
    dependencies: &[Dependency],
    rows: &[Row],
    moves: &Moves,
) -> Result<Vec<Written>, Failure> {
    let mut lines = Vec::new();
    let mut touched: Vec<PathBuf> = Vec::new();
    for dependency in dependencies {
        let Some(dir) = pin_dir(layout, dependency) else {
            return Err(Failure(format!(
                "topside: the flake {} is not a directory on this machine outside the Nix store, so upgrade cannot write its pin files; --dry-run prints the plan alone",
                layout.flake.clone().unwrap_or_default()
            )));
        };
        for file in [&dependency.refs, &dependency.revisions] {
            let path = dir.join(file);
            if !touched.contains(&path) {
                touched.push(path);
            }
        }
    }
    let dependency_of = |name: &str| dependencies.iter().find(|d| d.name == name);
    let row_of = |name: &str| rows.iter().find(|r| r.name == name);
    let backup = Backup::take(&touched);

    for (reference, names) in &moves.flake_native {
        let mut words = vec!["nix".to_string(), "flake".to_string(), "update".to_string()];
        words.extend(names.iter().cloned());
        let mut command = nix_command();
        command.args(&words[1..]).args(["--flake", reference]);
        run_tool(command, &command_text(&words))?;
        for name in names {
            let (Some(dependency), Some(row)) = (dependency_of(name), row_of(name)) else {
                continue;
            };
            let lock = lock_after(layout, dependency)?;
            let now = pins::lock_input(&lock, name)
                .map(|input| pins::flake_point(&input))
                .unwrap_or_default();
            lines.push(set_line(
                &dependency.revisions,
                name,
                &Point {
                    reference: None,
                    rev: row.from.rev.clone(),
                    nar_hash: row.from.nar_hash.clone(),
                },
                &Point {
                    reference: None,
                    rev: now.rev,
                    nar_hash: now.nar_hash,
                },
            ));
        }
        lines.push(Written::Ran(command_text(&words)));
    }

    let mut flakes: Vec<&str> = Vec::new();
    for flake_move in &moves.flake_moves {
        if !flakes.contains(&flake_move.flake.as_str()) {
            flakes.push(&flake_move.flake);
        }
    }
    for reference in flakes {
        let of_flake: Vec<&FlakeMove> = moves
            .flake_moves
            .iter()
            .filter(|m| m.flake == reference)
            .collect();
        let result = write_flake_moves(layout, dependencies, &of_flake, reference, &mut lines);
        if let Err(failure) = result {
            backup.restore();
            return Err(failure);
        }
    }

    for (dir, file, names) in &moves.npins_native {
        let mut words = vec!["npins".to_string()];
        words.extend(npins_flags(file));
        words.push("update".to_string());
        words.extend(names.iter().cloned());
        let mut command = npins_command();
        command.current_dir(dir).args(&words[1..]);
        run_tool(command, &command_text(&words))?;
        let sources = read_json(&dir.join(file))?;
        for name in names {
            let Some(row) = row_of(name) else { continue };
            let now = pins::npins_pin(&sources, name)
                .map(pins::npins_point)
                .unwrap_or_default();
            lines.push(set_line(file, name, &row.from, &now));
        }
        lines.push(Written::Ran(command_text(&words)));
    }

    for npins_move in &moves.npins_moves {
        let result = write_npins_move(dependencies, rows, npins_move, &mut lines);
        if let Err(failure) = result {
            backup.restore();
            return Err(failure);
        }
    }
    Ok(lines)
}

/// The flake writer's moves of refs and revisions in the flake
/// `reference`: set each url in flake.nix, run `nix flake lock`, and
/// refuse, putting the pin files back, when the lock resolved a ref to
/// a revision other than the one the updater saw.
fn write_flake_moves(
    layout: &Layout,
    dependencies: &[Dependency],
    flake_moves: &[&FlakeMove],
    reference: &str,
    lines: &mut Vec<Written>,
) -> Result<(), Failure> {
    for flake_move in flake_moves {
        let Some((old, new)) = &flake_move.set else {
            continue;
        };
        let dependency = dependencies.iter().find(|d| d.name == flake_move.name);
        let file = dependency
            .map(|d| d.refs.clone())
            .unwrap_or_else(|| "flake.nix".to_string());
        let dir = dependency
            .and_then(|d| pin_dir(layout, d))
            .unwrap_or_default();
        let path = dir.join(&file);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| Failure(format!("topside: reading {}: {e}", path.display())))?;
        let text = text.replacen(&format!("\"{old}\""), &format!("\"{new}\""), 1);
        std::fs::write(&path, text)
            .map_err(|e| Failure(format!("topside: writing {}: {e}", path.display())))?;
        lines.push(Written::Set(vec![
            file,
            format!("{}.url", flake_move.name),
            old.clone(),
            "set to".to_string(),
            new.clone(),
        ]));
    }
    let mut words = vec!["nix".to_string(), "flake".to_string(), "lock".to_string()];
    for flake_move in flake_moves {
        if let Some(url) = &flake_move.override_url {
            words.extend([
                "--override-input".to_string(),
                flake_move.name.clone(),
                url.clone(),
            ]);
        }
    }
    let mut command = nix_command();
    command.args(["flake", "lock", reference]).args(&words[3..]);
    run_tool(command, &command_text(&words))?;
    let mut ran = command_text(&words);
    for flake_move in flake_moves {
        let Some(dependency) = dependencies.iter().find(|d| d.name == flake_move.name) else {
            continue;
        };
        let lock = lock_after(layout, dependency)?;
        let now = pins::lock_input(&lock, &flake_move.name)
            .map(|input| pins::flake_point(&input))
            .unwrap_or_default();
        let locked = now.rev.clone().unwrap_or_default();
        if locked != flake_move.rev {
            return Err(Failure(format!(
                "topside: nix flake lock resolved {} to rev {}, and the updater saw rev {}; the ref moved between the plan and the write, so {} and {} are put back as they were",
                flake_move.name,
                locked,
                flake_move.rev,
                dependency.refs,
                dependency.revisions
            )));
        }
        ran.push_str(&format!(
            "  {} rev {}",
            flake_move.name,
            pins::short_rev(&locked)
        ));
    }
    lines.push(Written::Ran(ran));
    Ok(())
}

/// An npins writer's move for a pin: run its command and refuse,
/// putting the pin files back, when npins resolved the ref to another
/// revision than the updater saw.
fn write_npins_move(
    dependencies: &[Dependency],
    rows: &[Row],
    npins_move: &NpinsMove,
    lines: &mut Vec<Written>,
) -> Result<(), Failure> {
    let dir = &npins_move.dir;
    let mut words = vec!["npins".to_string()];
    words.extend(npins_flags(&npins_move.file));
    words.extend(npins_move.words.iter().cloned());
    let mut command = npins_command();
    command.current_dir(dir).args(&words[1..]);
    run_tool(command, &command_text(&words))?;
    let sources = read_json(&dir.join(&npins_move.file))?;
    let pin = pins::npins_pin(&sources, &npins_move.name)
        .cloned()
        .unwrap_or(Json::Null);
    let now = pins::npins_point(&pin);
    if let Some((reference, rev)) = &npins_move.expect {
        let recorded = now.rev.clone().unwrap_or_default();
        let url = dependencies
            .iter()
            .find(|d| d.name == npins_move.name)
            .map(|d| d.url.clone())
            .unwrap_or_default();
        let remote = remote::git_remote(&url);
        if !npins_resolved_to(remote.as_deref(), &recorded, reference, rev) {
            return Err(Failure(format!(
                "topside: npins resolved {} of {} to rev {recorded}, and the updater saw rev {rev}; the ref moved between the plan and the write, so {} is put back as it was",
                reference, npins_move.name, npins_move.file
            )));
        }
    }
    let from = rows
        .iter()
        .find(|r| r.name == npins_move.name)
        .map(|r| r.from.clone())
        .unwrap_or_default();
    let Written::Set(mut cells) = set_line(&npins_move.file, &npins_move.name, &from, &now) else {
        unreachable!("set_line returns a change")
    };
    if pins::npins_frozen(&pin) {
        cells.push("frozen".to_string());
    }
    lines.push(Written::Set(cells));
    lines.push(Written::Ran(command_text(&words)));
    Ok(())
}

/// What `upgrade` prints, and whether it succeeded.
pub struct Outcome {
    pub text: String,
    pub ok: bool,
}

/// `upgrade` on the top configuration, given the data of the `dependencies`
/// query and the top configuration as it prints.
pub fn run(top: &Top, data: &Json, label: &str, options: &Options) -> Result<Outcome, Failure> {
    let (all, pinless) = dependencies_of(data).map_err(Failure)?;
    for name in &options.names {
        if pinless.contains(name) {
            return Err(Failure(format!(
                "topside: the dependency {name} has no pin, so no pin system moves it"
            )));
        }
        if !all.iter().any(|d| d.name == *name) {
            let known: Vec<&str> = all.iter().map(|d| d.name.as_str()).collect();
            return Err(Failure(format!(
                "topside: the top configuration has no dependency named {name}; its pinned dependencies are {}",
                if known.is_empty() {
                    "none".to_string()
                } else {
                    known.join(", ")
                }
            )));
        }
    }
    let selected: Vec<Dependency> = if options.names.is_empty() {
        all.clone()
    } else {
        // A name given twice selects its dependency once.
        options
            .names
            .iter()
            .enumerate()
            .filter(|(i, name)| !options.names[..*i].contains(name))
            .filter_map(|(_, name)| all.iter().find(|d| d.name == **name).cloned())
            .collect()
    };
    let layout = layout(top, data)?;
    let (rows, moves) = plan(&layout, &selected, options)?;
    let refused = rows.iter().filter(|r| r.refused).count();
    // A write that fails puts the pin files back; the plan is printed
    // with the reason.
    let mut failed = None;
    let written = if options.dry_run || refused > 0 {
        Vec::new()
    } else {
        match write(&layout, &selected, &rows, &moves) {
            Ok(lines) => lines,
            Err(Failure(reason)) => {
                failed = Some(reason);
                Vec::new()
            }
        }
    };
    let mut text = if options.json {
        let lines = written
            .iter()
            .map(|line| match line {
                Written::Set(cells) => {
                    Json::Array(cells.iter().cloned().map(Json::String).collect())
                }
                Written::Ran(command) => Json::String(command.clone()),
            })
            .collect();
        format!(
            "{}\n",
            Json::Object(vec![
                ("top".to_string(), Json::String(label.to_string())),
                (
                    "dependencies".to_string(),
                    Json::Array(rows.iter().map(Row::json).collect()),
                ),
                ("written".to_string(), Json::Array(lines)),
            ])
            .pretty()
        )
    } else if rows.is_empty() {
        header(label, &all)
    } else {
        format!(
            "{}\n{}{}",
            header(label, &all),
            plan_text(&rows),
            written_text(&written)
        )
    };
    if refused > 0 && !options.json {
        text.push_str(&format!(
            "topside: nothing was moved, since {} refused\n",
            if refused == 1 {
                "a dependency was".to_string()
            } else {
                format!("{refused} dependencies were")
            }
        ));
    }
    if let Some(reason) = &failed {
        if options.json {
            return Err(Failure(reason.clone()));
        }
        text.push_str(reason);
        text.push('\n');
    }
    Ok(Outcome {
        text,
        ok: refused == 0 && failed.is_none(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dependency(name: &str, system: PinSystem, refs: &str, revisions: &str) -> Dependency {
        Dependency {
            name: name.to_string(),
            system,
            dir: None,
            refs: refs.to_string(),
            revisions: revisions.to_string(),
            url: String::new(),
            hash: None,
            follows: None,
            default: None,
        }
    }

    #[test]
    fn the_command_line_overrides_the_default_and_says_so() {
        let mut nixpkgs = dependency("nixpkgs", PinSystem::Flake, "flake.nix", "flake.lock");
        let data = json::parse(r#"{ "updater": "native", "args": {}, "position": null }"#).unwrap();
        nixpkgs.default = default_of(&data);
        let none = Options::default();
        let native = choose(&nixpkgs, &none).unwrap();
        assert_eq!(native.updater, "native");
        assert_eq!(override_note(&nixpkgs, &native), None);
        let tag = Options {
            updater: Some("tag".to_string()),
            args: vec![("pattern".to_string(), "^v.*$".to_string())],
            ..Options::default()
        };
        let chosen = choose(&nixpkgs, &tag).unwrap();
        assert_eq!(
            override_note(&nixpkgs, &chosen).as_deref(),
            Some("(command line; the default in mkLib is native)")
        );
        let declared = json::parse(
            r#"{ "updater": "tag", "args": { "pattern": "^v.*$" }, "position": { "file": "flake.nix", "line": 61 } }"#,
        )
        .unwrap();
        nixpkgs.default = default_of(&declared);
        let other_pattern = Options {
            updater: Some("tag".to_string()),
            args: vec![("pattern".to_string(), "^release-.*$".to_string())],
            ..Options::default()
        };
        assert_eq!(
            override_note(&nixpkgs, &choose(&nixpkgs, &other_pattern).unwrap()).as_deref(),
            Some("(command line; the default in mkLib is tag, pattern \"^v.*$\")")
        );
        let default = choose(&nixpkgs, &none).unwrap();
        assert_eq!(default.args.len(), 1);
        assert!(!default.from_command_line);
        assert_eq!(override_note(&nixpkgs, &chosen), None);
        nixpkgs.default = None;
        assert!(choose(&nixpkgs, &none).is_none());
    }

    fn point(reference: Option<&str>, rev: &str) -> Point {
        Point {
            reference: reference.map(str::to_string),
            rev: Some(rev.to_string()),
            nar_hash: None,
        }
    }

    #[test]
    fn the_header_names_the_pin_system_and_its_files() {
        let flake = [dependency("a", PinSystem::Flake, "flake.nix", "flake.lock")];
        assert_eq!(
            header("git+file:///x?rev=3f9c", &flake),
            "git+file:///x?rev=3f9c   pins from flake   (refs in flake.nix, revisions in flake.lock)\n"
        );
        let npins = [dependency(
            "a",
            PinSystem::Npins,
            "npins/sources.json",
            "npins/sources.json",
        )];
        assert_eq!(
            header("--file ./default.nix", &npins),
            "--file ./default.nix   pins from npins   (refs and revisions in npins/sources.json)\n"
        );
    }

    #[test]
    fn the_plan_is_a_table_with_hints_under_their_rows() {
        let rows = [
            Row {
                name: "nixpkgs".to_string(),
                updater: "native".to_string(),
                from: point(Some("nixos-unstable"), "8a1c1111"),
                to: Some(point(Some("nixos-unstable"), "9b2d2222")),
                by: "nix flake update nixpkgs".to_string(),
                ..Row::default()
            },
            Row {
                name: "my-hardware".to_string(),
                updater: "hydra".to_string(),
                from: point(None, "71ab3333"),
                to: None,
                by: "no updater named hydra is installed here".to_string(),
                hint: Some("a hint".to_string()),
                refused: true,
                ..Row::default()
            },
        ];
        assert_eq!(
            plan_text(&rows),
            "\
source        updater   from                        to                          by
nixpkgs       native    nixos-unstable  rev 8a1c…   nixos-unstable  rev 9b2d…   nix flake update nixpkgs
my-hardware   hydra     rev 71ab…                   (not run)                   no updater named hydra is installed here
  a hint
"
        );
    }

    #[test]
    fn the_writers_align_their_changes_two_spaces_apart() {
        let lines = [
            set_line(
                "flake.lock",
                "beta",
                &point(None, "18241111"),
                &point(None, "9b2d2222"),
            ),
            set_line(
                "flake.lock",
                "nixpkgs",
                &point(None, "8a1c1111"),
                &point(None, "9b2d2222"),
            ),
            Written::Ran("nix flake update beta nixpkgs".to_string()),
        ];
        assert_eq!(
            written_text(&lines),
            "\
flake.lock  beta     rev 1824…  set to  rev 9b2d…
flake.lock  nixpkgs  rev 8a1c…  set to  rev 9b2d…
nix flake update beta nixpkgs
"
        );
    }

    #[test]
    fn npins_is_told_the_pin_file_only_when_it_is_not_the_default() {
        assert!(npins_flags("npins/sources.json").is_empty());
        assert_eq!(npins_flags("pins/sources.json"), ["-d", "pins"]);
        assert_eq!(npins_flags("sources.json"), ["-d", "."]);
        assert_eq!(npins_flags("lock.json"), ["--lock-file", "lock.json"]);
    }

    #[test]
    fn arguments_print_as_nix() {
        assert_eq!(
            arg_text(
                "pattern",
                &Json::String("^[0-9]{2}\\.[0-9]{2}$".to_string())
            ),
            "pattern \"^[0-9]{2}\\\\.[0-9]{2}$\""
        );
        assert_eq!(arg_text("n", &Json::Number("2".to_string())), "n 2");
    }

    #[test]
    fn a_moved_url_names_the_new_ref_or_the_revision() {
        let github =
            json::parse(r#"{ "type": "github", "owner": "o", "repo": "r", "ref": "v1" }"#).unwrap();
        assert_eq!(
            moved_original(&github, Some("v2"), None).compact(),
            r#"{"type":"github","owner":"o","repo":"r","ref":"v2"}"#
        );
        assert_eq!(
            moved_original(&github, None, Some("abc")).compact(),
            r#"{"type":"github","owner":"o","repo":"r","rev":"abc"}"#
        );
        let git = json::parse(r#"{ "type": "git", "url": "file:///a", "ref": "main" }"#).unwrap();
        assert_eq!(
            moved_original(&git, None, Some("abc")).compact(),
            r#"{"type":"git","url":"file:///a","ref":"main","rev":"abc"}"#
        );
    }

    #[test]
    fn npins_repositories_are_named_again_for_npins_add() {
        let github = json::parse(
            r#"{ "type": "GitRelease", "repository": { "type": "GitHub", "owner": "o", "repo": "r" }, "submodules": true }"#,
        )
        .unwrap();
        assert_eq!(
            npins_repository_words(&github).unwrap(),
            ["github", "o", "r", "--submodules"]
        );
        let gitlab = json::parse(
            r#"{ "type": "Git", "repository": { "type": "GitLab", "repo_path": "g/s/p", "server": "https://gitlab.com/" } }"#,
        )
        .unwrap();
        assert_eq!(
            npins_repository_words(&gitlab).unwrap(),
            ["gitlab", "g", "s", "p", "--server", "https://gitlab.com/"]
        );
        let channel = json::parse(r#"{ "type": "Channel", "name": "nixos-25.05" }"#).unwrap();
        assert!(npins_repository_words(&channel).is_err());
        assert_eq!(occurrences("\"a\" \"a\"", "\"a\""), 2);
    }

    #[test]
    fn commands_print_quoted_where_the_shell_needs_it() {
        let words: Vec<String> = ["npins", "add", "--at", "v1 rc", "it's"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(command_text(&words), "npins add --at 'v1 rc' 'it'\\''s'");
    }

    #[test]
    fn a_local_flake_is_a_path_or_a_git_file_url() {
        let path = json::parse(r#"{ "type": "path", "path": "/w/f" }"#).unwrap();
        assert_eq!(local_flake_dir(&path), Some(PathBuf::from("/w/f")));
        let git = json::parse(r#"{ "type": "git", "url": "file:///w/r?ref=main", "dir": "sub" }"#)
            .unwrap();
        assert_eq!(local_flake_dir(&git), Some(PathBuf::from("/w/r/sub")));
        let github = json::parse(r#"{ "type": "github", "owner": "o", "repo": "r" }"#).unwrap();
        assert_eq!(local_flake_dir(&github), None);
    }

    #[test]
    fn the_record_gives_each_dependency_its_pin_system_and_files() {
        let data = json::parse(
            r#"{ "dependencies": {
              "a": { "pin": { "system": "flake", "files": { "refs": "flake.nix", "revisions": "flake.lock" }, "url": "github:o/a", "follows": null } },
              "b": { "pin": { "system": "flake", "files": { "refs": "flake.nix", "revisions": "flake.lock" }, "url": null, "follows": [ "a" ] } }
            } }"#,
        )
        .unwrap();
        let (deps, pinless) = dependencies_of(&data).unwrap();
        assert_eq!(deps[0].url, "github:o/a");
        assert_eq!(deps[1].follows, Some(vec!["a".to_string()]));
        assert!(pinless.is_empty());
        let other = json::parse(
            r#"{ "dependencies": { "a": { "pin": { "system": "niv", "files": {} } } } }"#,
        )
        .unwrap();
        assert!(dependencies_of(&other).unwrap_err().contains("niv"));
    }

    #[test]
    fn a_dependency_without_a_pin_is_not_moved() {
        let data = json::parse(
            r#"{ "dependencies": {
              "a": { "pin": { "system": "flake", "files": { "refs": "flake.nix", "revisions": "flake.lock" }, "url": "github:o/a" } },
              "extra": { "pin": {}, "upgrade": null }
            } }"#,
        )
        .unwrap();
        let (deps, pinless) = dependencies_of(&data).unwrap();
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].name, "a");
        assert_eq!(pinless, ["extra"]);
    }

    fn file_layout(dir: Option<&str>) -> Layout {
        Layout {
            dir: dir.map(PathBuf::from),
            flake: None,
            lock: Json::Null,
        }
    }

    #[test]
    fn a_flake_input_of_a_file_names_the_directory_of_its_lock() {
        let mut nixpkgs = dependency("nixpkgs", PinSystem::Flake, "flake.nix", "flake.lock");
        assert_eq!(
            flake_of(&file_layout(Some("/w/p")), &nixpkgs).unwrap(),
            "path:/w/p"
        );
        let nested = dependency(
            "nixpkgs",
            PinSystem::Flake,
            "sub/flake.nix",
            "sub/flake.lock",
        );
        assert_eq!(
            flake_of(&file_layout(Some("/w/p")), &nested).unwrap(),
            "path:/w/p/sub"
        );
        nixpkgs.dir = Some(PathBuf::from("/w/pins"));
        assert_eq!(
            flake_of(&file_layout(Some("/w/p")), &nixpkgs).unwrap(),
            "path:/w/pins"
        );
        nixpkgs.dir = None;
        assert!(flake_of(&file_layout(None), &nixpkgs)
            .unwrap_err()
            .0
            .contains("no directory"));
        let flake = Layout {
            dir: None,
            flake: Some("github:o/r".to_string()),
            lock: Json::Null,
        };
        assert_eq!(flake_of(&flake, &nixpkgs).unwrap(), "github:o/r");
    }

    #[test]
    fn pin_files_are_read_from_the_pin_directory_and_else_the_root() {
        let data = json::parse(
            r#"{ "dependencies": {
              "a": { "pin": { "system": "npins", "dir": { "__topside": "path", "path": "/w/npins" }, "files": { "refs": "sources.json", "revisions": "sources.json" } } },
              "b": { "pin": { "system": "npins", "dir": "/w/other", "files": { "refs": "sources.json", "revisions": "sources.json" } } },
              "c": { "pin": { "system": "npins", "files": { "refs": "npins/sources.json", "revisions": "npins/sources.json" } } }
            } }"#,
        )
        .unwrap();
        let (deps, _) = dependencies_of(&data).unwrap();
        let layout = file_layout(Some("/w"));
        assert_eq!(pin_dir(&layout, &deps[0]), Some(PathBuf::from("/w/npins")));
        assert_eq!(pin_dir(&layout, &deps[1]), Some(PathBuf::from("/w/other")));
        assert_eq!(pin_dir(&layout, &deps[2]), Some(PathBuf::from("/w")));
    }
}
