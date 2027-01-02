// SPDX-License-Identifier: MIT
//
// `check list` prints the check record of the top configuration, and `check
// build` builds the checks it selects with `nix build`. The selection, the plan
// of what to do with each selected check, and the text are pure, so the
// tests run them without nix; building and the queries of the store
// run nix.

use crate::eval::{self, Failure};
use crate::json::Json;
use crate::nix;
use std::collections::HashSet;
use std::process::{Command, Stdio};

/// The flags of `check build` that choose and run the checks.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Options {
    /// The names given as arguments.
    pub names: Vec<String>,
    /// `--category`, each given.
    pub categories: Vec<String>,
    /// `--stage`, each given.
    pub stages: Vec<String>,
    pub rerun_volatile: bool,
    pub no_run: bool,
    pub require_features: bool,
}

/// An entry of the data the `checks` query returned.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub category: String,
    pub volatile: bool,
    pub stages: Vec<String>,
    pub required_features: Vec<String>,
    pub drv_path: Option<String>,
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
    /// Whether forcing the entry throws: caisson refuses a field of a
    /// misdeclared check when it is forced. The message of the refusal,
    /// empty until topside reads it (`with_refusals`).
    pub refused: Option<String>,
    /// The stages whose `select` throws for the entry.
    pub undecided_stages: Vec<String>,
}

fn strings(json: &Json) -> Vec<String> {
    json.strings().into_iter().map(str::to_string).collect()
}

/// The `refused` field of an entry: null for an entry that evaluates in
/// full, true from the query for one that does not, and the message of
/// the refusal once topside has read it.
fn refused_of(json: &Json) -> Option<String> {
    match json.get("refused") {
        Json::Null => None,
        Json::String(message) => Some(message.clone()),
        _ => Some(String::new()),
    }
}

impl Entry {
    pub fn from_json(json: &Json) -> Entry {
        Entry {
            name: json.get("name").text(),
            category: json.get("category").as_str().unwrap_or("").to_string(),
            volatile: json.get("volatile").as_bool() == Some(true),
            refused: refused_of(json),
            undecided_stages: strings(json.get("undecidedStages")),
            stages: strings(json.get("stages")),
            required_features: strings(json.get("requiredFeatures")),
            drv_path: json.get("drvPath").as_str().map(str::to_string),
            outputs: strings(json.get("outputs")),
            inputs: strings(json.get("inputs")),
        }
    }
}

pub fn entries_of(data: &Json) -> Vec<Entry> {
    data.get("checks")
        .as_array()
        .iter()
        .map(Entry::from_json)
        .collect()
}

/// The names of the checks whose entries are refused.
pub fn refused_names(data: &Json) -> Vec<String> {
    data.get("checks")
        .as_array()
        .iter()
        .filter(|check| refused_of(check).is_some())
        .map(|check| check.get("name").text())
        .collect()
}

/// `data` with the message of each refusal in `messages`, by the name
/// of its check, as the `refused` field of the entry of that check.
pub fn with_refusals(data: Json, messages: &[(String, String)]) -> Json {
    let Json::Object(members) = data else {
        return data;
    };
    let entry = |check: Json| -> Json {
        let name = check.get("name").text();
        let Some((_, message)) = messages.iter().find(|(n, _)| *n == name) else {
            return check;
        };
        match check {
            Json::Object(fields) => Json::Object(
                fields
                    .into_iter()
                    .map(|(key, value)| {
                        if key == "refused" {
                            (key, Json::String(message.clone()))
                        } else {
                            (key, value)
                        }
                    })
                    .collect(),
            ),
            other => other,
        }
    };
    Json::Object(
        members
            .into_iter()
            .map(|(key, value)| match (key.as_str(), value) {
                ("checks", Json::Array(checks)) => {
                    (key, Json::Array(checks.into_iter().map(entry).collect()))
                }
                (_, value) => (key, value),
            })
            .collect(),
    )
}

/// The message of a refusal, from the failure of the evaluation that
/// forces the entry in full: the last error nix printed, with the
/// indentation nix put before its lines taken off.
pub fn refusal_message(failure: &str) -> String {
    let lines: Vec<&str> = failure.lines().collect();
    let Some(start) = lines
        .iter()
        .rposition(|line| line.trim_start().starts_with("error: "))
    else {
        return failure.trim().to_string();
    };
    let indent = lines[start].len() - lines[start].trim_start().len();
    let first = lines[start].trim_start();
    let mut kept: Vec<String> = vec![first
        .strip_prefix("error: ")
        .unwrap_or(first)
        .trim_end()
        .to_string()];
    for line in &lines[start + 1..] {
        let cut = line.len() - line.trim_start().len();
        kept.push(line[cut.min(indent)..].trim_end().to_string());
    }
    while kept.last().is_some_and(|line| line.is_empty()) {
        kept.pop();
    }
    kept.join("\n")
}

/// The refused entries that `options` selects or may select: those a
/// name given names, whose category is unknown or a category given,
/// and that a stage given selects or whose `select` throws for them.
/// `check build` refuses a selection that holds one.
pub fn refused_in<'a>(entries: &'a [Entry], options: &Options) -> Vec<&'a Entry> {
    entries
        .iter()
        .filter(|entry| entry.refused.is_some())
        .filter(|entry| options.names.is_empty() || options.names.contains(&entry.name))
        .filter(|entry| {
            options.categories.is_empty()
                || entry.category.is_empty()
                || options.categories.contains(&entry.category)
        })
        .filter(|entry| {
            options.stages.is_empty()
                || entry
                    .stages
                    .iter()
                    .chain(&entry.undecided_stages)
                    .any(|s| options.stages.contains(s))
        })
        .collect()
}

/// The text of the refusal of a selection that holds refused entries,
/// each by name with the message of its refusal.
pub fn refused_selection_text(messages: &[(String, String)]) -> String {
    let mut text = format!(
        "topside: the selection holds {} whose {} caisson refuses, so nothing is built; select other checks, or fix the {}:",
        if messages.len() == 1 { "a check" } else { "checks" },
        if messages.len() == 1 { "entry" } else { "entries" },
        if messages.len() == 1 { "check" } else { "checks" },
    );
    for (name, message) in messages {
        text.push_str(&format!("\n\n`{name}`:\n{message}"));
    }
    text
}

/// The names of the stages and the categories the query found: those
/// declared for the checks of the top configuration, and the categories its
/// checks name.
fn known_categories(data: &Json, entries: &[Entry]) -> Vec<String> {
    let mut known: Vec<String> = data
        .get("categories")
        .members()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    for entry in entries {
        if !entry.category.is_empty() && !known.contains(&entry.category) {
            known.push(entry.category.clone());
        }
    }
    known.sort();
    known
}

/// Refuse a selector that names nothing the top configuration has: a system
/// the record holds no checks for, a check the record does not list for
/// the system, a category neither declared nor named by a check, or a
/// stage the top configuration does not declare.
pub fn check_selectors(options: &Options, data: &Json, entries: &[Entry]) -> Result<(), String> {
    let system = data.get("system").text();
    let systems = data.get("systems").strings();
    if !systems.contains(&system.as_str()) {
        return Err(format!(
            "the check record holds no checks for `{system}`; it records {}",
            if systems.is_empty() {
                "no system".to_string()
            } else {
                systems.join(", ")
            }
        ));
    }
    for name in &options.names {
        if !entries.iter().any(|entry| &entry.name == name) {
            return Err(format!(
                "the check record lists no check `{name}` for {system}; `topside check list --system {system}` lists them"
            ));
        }
    }
    let categories = known_categories(data, entries);
    for category in &options.categories {
        if !categories.contains(category) {
            return Err(format!(
                "no category `{category}`; the categories are {}",
                categories.join(", ")
            ));
        }
    }
    let stages: Vec<String> = data
        .get("stages")
        .members()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    for stage in &options.stages {
        if !stages.contains(stage) {
            return Err(if stages.is_empty() {
                format!("the top configuration declares no stages, so no stage `{stage}`")
            } else {
                format!(
                    "the top configuration declares no stage `{stage}`; its stages are {}",
                    stages.join(", ")
                )
            });
        }
    }
    Ok(())
}

/// The checks `options` selects, in the order of the record. Each kind
/// of selector, the names, `--category`, and `--stage`, selects the
/// checks any of its values selects, and a check is selected when every
/// kind given selects it. With no selector every check is selected.
pub fn select<'a>(entries: &'a [Entry], options: &Options) -> Vec<&'a Entry> {
    entries
        .iter()
        .filter(|entry| options.names.is_empty() || options.names.contains(&entry.name))
        .filter(|entry| {
            options.categories.is_empty() || options.categories.contains(&entry.category)
        })
        .filter(|entry| {
            options.stages.is_empty() || entry.stages.iter().any(|s| options.stages.contains(s))
        })
        .collect()
}

/// The features of `required` that `available` lacks.
pub fn missing_features(required: &[String], available: &[String]) -> Vec<String> {
    required
        .iter()
        .filter(|feature| !available.contains(feature))
        .cloned()
        .collect()
}

/// What `check build` does with a selected check.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Build it, substituting what the caches hold.
    Build,
    /// Build its inputs, then run it again with substitution off: a
    /// volatile check under `--rerun-volatile`.
    Rerun,
    /// Substitute it if a cache holds it, and build nothing: `--no-run`.
    Fetch,
    /// Leave it, warning that the local Nix lacks these features.
    Skip(Vec<String>),
    /// Count it as failed, since the local Nix lacks these features:
    /// `--require-features`.
    Refuse(Vec<String>),
}

/// The plan for each selected check. `--no-run` fetches every check,
/// since fetching needs no system feature. Otherwise a check whose
/// features the local Nix lacks is skipped, or refused with
/// `--require-features`; a volatile check is run again with
/// `--rerun-volatile`; and every other check is built.
pub fn plan(entry: &Entry, options: &Options, available: &[String]) -> Plan {
    if options.no_run {
        return Plan::Fetch;
    }
    let missing = missing_features(&entry.required_features, available);
    if !missing.is_empty() {
        return if options.require_features {
            Plan::Refuse(missing)
        } else {
            Plan::Skip(missing)
        };
    }
    if options.rerun_volatile && entry.volatile {
        Plan::Rerun
    } else {
        Plan::Build
    }
}

/// What came of a selected check.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Its outputs were valid in the local store before topside built
    /// anything.
    Present,
    /// `nix build` built or substituted it.
    Built,
    /// `--no-run` substituted it from a cache.
    Fetched,
    /// `--no-run` found it in no cache.
    NeedsBuild,
    /// `nix build` failed on it.
    Failed,
    /// Skipped for the features the local Nix lacks.
    Skipped(Vec<String>),
    /// Failed for the features the local Nix lacks.
    Lacks(Vec<String>),
    /// A volatile check run again that passed; `marker` says whether its
    /// marker was in the local store before the run.
    Passed { marker: bool },
    /// A volatile check run again that failed; `marker` says whether the
    /// marker of an earlier pass stays in the local store.
    RerunFailed { marker: bool },
    /// The inputs of a volatile check failed to build, so it was not run.
    InputsFailed,
}

impl Outcome {
    /// Whether the check counts as passing for the run.
    pub fn passes(&self) -> bool {
        matches!(
            self,
            Outcome::Present | Outcome::Built | Outcome::Fetched | Outcome::Passed { .. }
        )
    }

    /// Whether the check makes the run fail. A skipped check does not:
    /// it is left out of the run with a warning.
    pub fn fails(&self) -> bool {
        !self.passes() && !matches!(self, Outcome::Skipped(_))
    }

    fn word(&self) -> &'static str {
        match self {
            Outcome::Present => "present",
            Outcome::Built => "built",
            Outcome::Fetched => "fetched",
            Outcome::NeedsBuild => "needs a build",
            Outcome::Failed => "failed",
            Outcome::Skipped(_) => "skipped",
            Outcome::Lacks(_) => "failed",
            Outcome::Passed { .. } => "passed",
            Outcome::RerunFailed { .. } => "failed",
            Outcome::InputsFailed => "failed",
        }
    }

    fn key(&self) -> &'static str {
        match self {
            Outcome::Present => "present",
            Outcome::Built => "built",
            Outcome::Fetched => "fetched",
            Outcome::NeedsBuild => "needs-build",
            Outcome::Failed => "failed",
            Outcome::Skipped(_) => "skipped",
            Outcome::Lacks(_) => "lacks-features",
            Outcome::Passed { .. } => "passed",
            Outcome::RerunFailed { .. } => "failed",
            Outcome::InputsFailed => "inputs-failed",
        }
    }
}

/// The checks of a stage that the run left out or that did not pass,
/// by name with what came of each; empty when the stage is certified.
pub fn stage_gaps(
    stage: &str,
    all: &[Entry],
    results: &[(Entry, Outcome)],
) -> Vec<(String, String)> {
    let mut gaps = Vec::new();
    for entry in all.iter().filter(|e| e.stages.iter().any(|s| s == stage)) {
        match results.iter().find(|(e, _)| e.name == entry.name) {
            None => gaps.push((entry.name.clone(), "not selected".to_string())),
            Some((_, outcome)) if !outcome.passes() => {
                gaps.push((entry.name.clone(), outcome.word().to_string()))
            }
            _ => {}
        }
    }
    gaps
}

// ---------------------------------------------------------------- text

fn features_text(features: &[String]) -> String {
    features.join(" ")
}

fn category_text(category: &str, volatile: bool) -> String {
    if volatile {
        format!("{category} (volatile)")
    } else {
        category.to_string()
    }
}

fn code_text(code: &Json) -> String {
    code.as_array()
        .iter()
        .map(|p| crate::format::position(&Json::Null, p))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The configuration that declares a check, from its name path: the
/// top configuration, or the integration and name of each configuration from
/// the top configuration down, the systems left out. A refused entry whose
/// name path throws has none.
fn from_text(name_path: &Json) -> String {
    if name_path.is_null() {
        return String::new();
    }
    let parts: Vec<String> = name_path
        .as_array()
        .iter()
        .filter(|segment| segment.get("type").as_str() != Some("system"))
        .map(|segment| {
            format!(
                "{} {}",
                segment.get("type").text(),
                nix::escape_identifier(&segment.get("name").text())
            )
        })
        .collect();
    if parts.is_empty() {
        "the top configuration".to_string()
    } else {
        parts.join(" / ")
    }
}

/// The text of `check list`: the checks of the record for the system, a
/// line each, with the configuration that declares the check and the
/// positions that declare it under the line, then the categories and
/// the stages. The line of a check whose entry caisson refuses shows
/// the refusal in place of the description.
pub fn list(top: &str, data: &Json) -> String {
    let system = data.get("system").text();
    let mut out = String::new();
    if data.get("recorded").as_bool() != Some(true) {
        out.push_str(&format!(
            "{top}\n  (no check record: the manifest has no `checkRecord` field)\n"
        ));
        return out;
    }
    let checks = data.get("checks").as_array();
    let others: Vec<String> = data
        .get("systems")
        .strings()
        .into_iter()
        .filter(|s| *s != system)
        .map(str::to_string)
        .collect();
    out.push_str(&format!(
        "{top}   {} for {system}",
        count(checks.len(), "check", "checks")
    ));
    if !others.is_empty() {
        let recorded = data.get("systems").strings().contains(&system.as_str());
        out.push_str(&format!(
            "   ({} for {})",
            if recorded {
                "also recorded"
            } else {
                "the record holds checks only"
            },
            others.join(", ")
        ));
    }
    out.push('\n');
    if checks.is_empty() {
        out.push_str("\n(no checks)\n");
    } else {
        let mut rows = vec![vec![
            "name".to_string(),
            "category".to_string(),
            "needs".to_string(),
            "stages".to_string(),
            "description".to_string(),
        ]];
        for check in checks {
            // A refused entry shows the refusal, on one line, in place
            // of its description.
            let description = match refused_of(check) {
                Some(message) => format!(
                    "refused: {}",
                    message.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                None => check.get("description").as_str().unwrap_or("").to_string(),
            };
            rows.push(vec![
                check.get("name").text(),
                category_text(
                    check.get("category").as_str().unwrap_or(""),
                    check.get("volatile").as_bool() == Some(true),
                ),
                features_text(&strings(check.get("requiredFeatures"))),
                strings(check.get("stages")).join(" "),
                description,
            ]);
        }
        out.push('\n');
        out.push_str(&crate::format::table(&rows, 0));
        out.push_str("\ndeclared\n");
        let mut rows = Vec::new();
        for check in checks {
            let mut from = from_text(check.get("namePath"));
            if !check.get("top").is_null() {
                from.push_str(&format!(
                    ", check `{}` of the test top configuration `{}`",
                    check.at(&["top", "check"]).text(),
                    check.at(&["top", "name"]).text()
                ));
            }
            rows.push(vec![
                check.get("name").text(),
                from,
                code_text(check.get("code")),
            ]);
        }
        out.push_str(&crate::format::table(&rows, 2));
    }
    let categories = data.get("categories").members();
    if !categories.is_empty() {
        out.push_str("\ncategories\n");
        let rows: Vec<Vec<String>> = categories
            .iter()
            .map(|(name, category)| {
                vec![
                    name.clone(),
                    if category.get("volatile").as_bool() == Some(true) {
                        "volatile".to_string()
                    } else {
                        String::new()
                    },
                    category.get("description").text(),
                ]
            })
            .collect();
        out.push_str(&crate::format::table(&rows, 2));
    }
    let stages = data.get("stages").members();
    if !stages.is_empty() {
        out.push_str("\nstages\n");
        let rows: Vec<Vec<String>> = stages
            .iter()
            .map(|(name, stage)| {
                let selected = checks
                    .iter()
                    .filter(|check| check.get("stages").strings().contains(&name.as_str()))
                    .count();
                vec![
                    name.clone(),
                    count(selected, "check", "checks"),
                    stage.get("description").text(),
                ]
            })
            .collect();
        out.push_str(&crate::format::table(&rows, 2));
    }
    out
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn outcome_detail(entry: &Entry, outcome: &Outcome) -> String {
    let outputs = entry.outputs.join(" ");
    let drv = entry.drv_path.clone().unwrap_or_default();
    match outcome {
        Outcome::Present | Outcome::Built | Outcome::Fetched => outputs,
        Outcome::NeedsBuild => drv,
        Outcome::Failed => format!("nix log {drv}"),
        Outcome::Skipped(missing) => format!(
            "needs {}, which the local Nix lacks",
            features_text(missing)
        ),
        Outcome::Lacks(missing) => format!(
            "needs {}, which the local Nix lacks (--require-features)",
            features_text(missing)
        ),
        Outcome::Passed { marker: true } => {
            format!("{outputs}   run again; the marker was in the store already")
        }
        Outcome::Passed { marker: false } => format!("{outputs}   run again; marker written"),
        Outcome::RerunFailed { marker: true } => {
            format!("nix log {drv}   the marker of an earlier pass stays in the store")
        }
        Outcome::RerunFailed { marker: false } => format!("nix log {drv}   no marker written"),
        Outcome::InputsFailed => "its inputs failed to build, so it did not run".to_string(),
    }
}

/// What a run of `check build` found, for the text and the JSON.
pub struct Report {
    pub system: String,
    pub total: usize,
    pub options: Options,
    pub results: Vec<(Entry, Outcome)>,
    /// Every check of the record for the system, for the stages.
    pub all: Vec<Entry>,
}

impl Report {
    /// Whether the run passed: no check failed, and, under `--no-run`,
    /// none needs a build.
    pub fn ok(&self) -> bool {
        !self.results.iter().any(|(_, outcome)| outcome.fails())
    }

    fn mode(&self) -> &'static str {
        if self.options.no_run {
            "no-run"
        } else if self.options.rerun_volatile {
            "rerun-volatile"
        } else {
            "build"
        }
    }

    fn selectors(&self) -> Vec<String> {
        let mut out = Vec::new();
        for stage in &self.options.stages {
            out.push(format!("stage {stage}"));
        }
        for category in &self.options.categories {
            out.push(format!("category {category}"));
        }
        for name in &self.options.names {
            out.push(format!("name {name}"));
        }
        out
    }

    pub fn text(&self, top: &str) -> String {
        let mut out = format!(
            "{top}   {} of {} for {} selected",
            self.results.len(),
            count(self.total, "check", "checks"),
            self.system
        );
        let selectors = self.selectors();
        if !selectors.is_empty() {
            out.push_str(&format!("   ({})", selectors.join(", ")));
        }
        if self.options.no_run {
            out.push_str("   --no-run: nothing is built");
        }
        out.push('\n');
        if !self.results.is_empty() {
            out.push('\n');
            let rows: Vec<Vec<String>> = self
                .results
                .iter()
                .map(|(entry, outcome)| {
                    vec![
                        entry.name.clone(),
                        category_text(&entry.category, entry.volatile),
                        outcome.word().to_string(),
                        outcome_detail(entry, outcome),
                    ]
                })
                .collect();
            out.push_str(&crate::format::table(&rows, 0));
        }
        out.push('\n');
        out.push_str(&self.summary());
        out.push('\n');
        for stage in &self.options.stages {
            let gaps = stage_gaps(stage, &self.all, &self.results);
            if gaps.is_empty() {
                out.push_str(&format!("stage {stage}: certified\n"));
            } else {
                let listed: Vec<String> = gaps
                    .iter()
                    .map(|(name, why)| format!("{name} {why}"))
                    .collect();
                out.push_str(&format!(
                    "stage {stage}: not certified: {}\n",
                    listed.join(", ")
                ));
            }
        }
        out
    }

    fn summary(&self) -> String {
        let failed: Vec<&str> = self
            .results
            .iter()
            .filter(|(_, o)| o.fails())
            .map(|(e, _)| e.name.as_str())
            .collect();
        let skipped = self
            .results
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Skipped(_)))
            .count();
        let mut text = if self.options.no_run {
            if failed.is_empty() {
                "certifiable: every selected check is in the local store".to_string()
            } else {
                format!(
                    "not certifiable: {} {} a build",
                    failed.join(", "),
                    if failed.len() == 1 { "needs" } else { "need" }
                )
            }
        } else if failed.is_empty() {
            "every selected check passed".to_string()
        } else {
            format!("failed: {}", failed.join(", "))
        };
        if skipped > 0 {
            text.push_str(&format!("; {} skipped", count(skipped, "check", "checks")));
        }
        text
    }

    pub fn json(&self) -> Json {
        let string = |s: &str| Json::String(s.to_string());
        let list = |items: &[String]| Json::Array(items.iter().map(|s| string(s)).collect());
        let checks = self
            .results
            .iter()
            .map(|(entry, outcome)| {
                let mut members = vec![
                    ("name".to_string(), string(&entry.name)),
                    ("category".to_string(), string(&entry.category)),
                    ("volatile".to_string(), Json::Bool(entry.volatile)),
                    ("outcome".to_string(), string(outcome.key())),
                    ("passes".to_string(), Json::Bool(outcome.passes())),
                    (
                        "drvPath".to_string(),
                        entry.drv_path.as_deref().map(string).unwrap_or(Json::Null),
                    ),
                    ("outputs".to_string(), list(&entry.outputs)),
                ];
                match outcome {
                    Outcome::Skipped(missing) | Outcome::Lacks(missing) => {
                        members.push(("missingFeatures".to_string(), list(missing)))
                    }
                    Outcome::Passed { marker } | Outcome::RerunFailed { marker } => {
                        members.push(("markerBefore".to_string(), Json::Bool(*marker)))
                    }
                    _ => {}
                }
                Json::Object(members)
            })
            .collect();
        let stages = self
            .options
            .stages
            .iter()
            .map(|stage| {
                let gaps = stage_gaps(stage, &self.all, &self.results);
                Json::Object(vec![
                    ("name".to_string(), string(stage)),
                    ("certified".to_string(), Json::Bool(gaps.is_empty())),
                    (
                        "gaps".to_string(),
                        Json::Array(
                            gaps.iter()
                                .map(|(name, why)| {
                                    Json::Object(vec![
                                        ("name".to_string(), string(name)),
                                        ("why".to_string(), string(why)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        Json::Object(vec![
            ("system".to_string(), string(&self.system)),
            ("mode".to_string(), string(self.mode())),
            ("ok".to_string(), Json::Bool(self.ok())),
            ("checks".to_string(), Json::Array(checks)),
            ("stages".to_string(), Json::Array(stages)),
        ])
    }
}

// ---------------------------------------------------------------- nix

/// `nix-store`: beside the `nix` that `$TOPSIDE_NIX` names, when it
/// names a file with a `nix-store` beside it, and from PATH otherwise.
fn nix_store_command() -> Command {
    if let Ok(program) = std::env::var("TOPSIDE_NIX") {
        let beside = std::path::Path::new(&program).with_file_name("nix-store");
        if beside.is_file() {
            return Command::new(beside);
        }
    }
    Command::new("nix-store")
}

fn spawn_failure(command: &Command, e: std::io::Error) -> Failure {
    Failure(format!(
        "topside: cannot run {:?}: {e}",
        command.get_program()
    ))
}

/// The paths of `paths` that are not valid in the local store, in one
/// query: `nix-store --check-validity --print-invalid`.
pub fn invalid_paths(paths: &[String]) -> Result<HashSet<String>, Failure> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let mut command = nix_store_command();
    command.args(["--check-validity", "--print-invalid"]);
    command.args(paths);
    let output = command.output().map_err(|e| spawn_failure(&command, e))?;
    if !output.status.success() {
        return Err(Failure(format!(
            "topside: nix-store --check-validity failed:\n{}",
            String::from_utf8_lossy(&output.stderr).trim_end()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect())
}

/// The system features of the local Nix: `nix config show
/// system-features`.
pub fn system_features() -> Result<Vec<String>, Failure> {
    let mut command = eval::nix_command();
    command.args(["config", "show", "system-features"]);
    let output = command.output().map_err(|e| spawn_failure(&command, e))?;
    if !output.status.success() {
        return Err(Failure(format!(
            "topside: nix config show system-features failed:\n{}",
            String::from_utf8_lossy(&output.stderr).trim_end()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect())
}

/// The arguments of `nix build` for a mode of building, before the
/// installables. `--no-link`, since a check leaves its output in the
/// store and nothing else.
pub fn build_args(how: How) -> Vec<&'static str> {
    let mut args = vec!["build", "--no-link"];
    match how {
        How::Build => args.push("--keep-going"),
        How::Fetch => args.extend(["--max-jobs", "0", "--builders", "", "--keep-going"]),
        How::Run => args.extend(["--option", "substitute", "false"]),
        How::Rerun => args.extend(["--option", "substitute", "false", "--rebuild"]),
    }
    args
}

/// How `nix build` is run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// Build or substitute, and go on past a failure.
    Build,
    /// Substitute only: `--max-jobs 0 --builders ''`.
    Fetch,
    /// Build with substitution off: a volatile check whose marker the
    /// local store lacks.
    Run,
    /// Build again with substitution off, `--rebuild`: a volatile check
    /// whose marker the local store holds.
    Rerun,
}

/// Run `nix build` on `installables`, its progress on the standard
/// error of topside; whether it succeeded.
fn build(how: How, installables: &[String]) -> Result<bool, Failure> {
    if installables.is_empty() {
        return Ok(true);
    }
    let mut command = eval::nix_command();
    command.args(build_args(how));
    command.args(installables);
    command.stdout(Stdio::null());
    let status = command.status().map_err(|e| spawn_failure(&command, e))?;
    Ok(status.success())
}

fn installable(entry: &Entry) -> String {
    format!("{}^*", entry.drv_path.clone().unwrap_or_default())
}

fn all_valid(entry: &Entry, invalid: &HashSet<String>) -> bool {
    !entry.outputs.is_empty() && entry.outputs.iter().all(|o| !invalid.contains(o))
}

/// Run the selected checks as their plans say, and what came of each.
/// Under `--no-run` every check is fetched in one `nix build`. Otherwise
/// the checks to build are built in one `nix build` that goes on past a
/// failure, and then each volatile check to run again is run: its
/// inputs are built with substitution on, and then the check is built
/// with substitution off, with `--rebuild` when its marker is valid in
/// the local store.
pub fn run(selected: Vec<(Entry, Plan)>) -> Result<Vec<(Entry, Outcome)>, Failure> {
    let outputs: Vec<String> = selected
        .iter()
        .flat_map(|(entry, _)| entry.outputs.clone())
        .collect();
    let before = invalid_paths(&outputs)?;
    let to_build: Vec<String> = selected
        .iter()
        .filter(|(entry, plan)| {
            matches!(plan, Plan::Build | Plan::Fetch) && !all_valid(entry, &before)
        })
        .map(|(entry, _)| installable(entry))
        .collect();
    let fetching = selected.iter().any(|(_, plan)| *plan == Plan::Fetch);
    build(if fetching { How::Fetch } else { How::Build }, &to_build)?;
    let after = invalid_paths(&outputs)?;
    let mut results = Vec::new();
    for (entry, plan) in selected {
        let outcome = match &plan {
            Plan::Skip(missing) => {
                eprintln!(
                    "topside: warning: skipping the check `{}`, which needs the system features {} that the local Nix lacks",
                    entry.name,
                    features_text(missing)
                );
                Outcome::Skipped(missing.clone())
            }
            Plan::Refuse(missing) => Outcome::Lacks(missing.clone()),
            Plan::Build | Plan::Fetch if all_valid(&entry, &before) => Outcome::Present,
            Plan::Build if all_valid(&entry, &after) => Outcome::Built,
            Plan::Build => Outcome::Failed,
            Plan::Fetch if all_valid(&entry, &after) => Outcome::Fetched,
            Plan::Fetch => Outcome::NeedsBuild,
            Plan::Rerun => rerun(&entry)?,
        };
        results.push((entry, outcome));
    }
    Ok(results)
}

/// Run a volatile check again: its inputs with substitution on, then
/// the check with substitution off, with `--rebuild` when its marker is
/// valid in the local store and as a plain build otherwise. A pass
/// writes the marker or leaves the marker there; a failure writes
/// nothing.
fn rerun(entry: &Entry) -> Result<Outcome, Failure> {
    if !build(How::Build, &entry.inputs)? {
        return Ok(Outcome::InputsFailed);
    }
    let marker = all_valid(entry, &invalid_paths(&entry.outputs)?);
    let passed = build(
        if marker { How::Rerun } else { How::Run },
        &[installable(entry)],
    )?;
    Ok(if passed {
        Outcome::Passed { marker }
    } else {
        Outcome::RerunFailed {
            marker: all_valid(entry, &invalid_paths(&entry.outputs)?),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, category: &str, stages: &[&str]) -> Entry {
        Entry {
            name: name.to_string(),
            category: category.to_string(),
            stages: stages.iter().map(|s| s.to_string()).collect(),
            ..Entry::default()
        }
    }

    fn names(selected: &[&Entry]) -> Vec<String> {
        selected.iter().map(|e| e.name.clone()).collect()
    }

    fn sample() -> Vec<Entry> {
        vec![
            entry("a-toplevel", "build", &["merge"]),
            entry("lint", "eval", &["pull-request", "merge"]),
            entry("unit", "unit", &["pull-request", "merge"]),
            entry("boots", "vm", &[]),
        ]
    }

    #[test]
    fn nothing_selects_every_check() {
        let entries = sample();
        assert_eq!(names(&select(&entries, &Options::default())).len(), 4);
    }

    #[test]
    fn values_of_a_selector_add_up() {
        let entries = sample();
        let options = Options {
            categories: vec!["eval".into(), "vm".into()],
            ..Options::default()
        };
        assert_eq!(names(&select(&entries, &options)), ["lint", "boots"]);
        let options = Options {
            names: vec!["boots".into(), "unit".into()],
            ..Options::default()
        };
        assert_eq!(names(&select(&entries, &options)), ["unit", "boots"]);
    }

    #[test]
    fn selectors_of_different_kinds_narrow() {
        let entries = sample();
        let options = Options {
            stages: vec!["merge".into()],
            categories: vec!["unit".into(), "build".into()],
            ..Options::default()
        };
        assert_eq!(names(&select(&entries, &options)), ["a-toplevel", "unit"]);
        let options = Options {
            stages: vec!["pull-request".into()],
            names: vec!["boots".into()],
            ..Options::default()
        };
        assert!(select(&entries, &options).is_empty());
    }

    #[test]
    fn stages_select_by_the_record() {
        let entries = sample();
        let options = Options {
            stages: vec!["pull-request".into()],
            ..Options::default()
        };
        assert_eq!(names(&select(&entries, &options)), ["lint", "unit"]);
    }

    fn data() -> Json {
        crate::json::parse(
            r#"{"system":"x86_64-linux","systems":["x86_64-linux"],"categories":{"build":{},"online":{}},"stages":{"merge":{}}}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_system_the_record_does_not_hold_is_refused() {
        let entries = sample();
        let data = crate::json::parse(
            r#"{"system":"x86-64-linux","systems":["x86_64-linux"],"categories":{},"stages":{}}"#,
        )
        .unwrap();
        assert!(check_selectors(&Options::default(), &data, &entries)
            .unwrap_err()
            .contains("no checks for `x86-64-linux`; it records x86_64-linux"));
    }

    #[test]
    fn selectors_that_name_nothing_are_refused() {
        let entries = sample();
        let refused = |options: Options| check_selectors(&options, &data(), &entries);
        assert!(refused(Options {
            names: vec!["nope".into()],
            ..Options::default()
        })
        .unwrap_err()
        .contains("no check `nope` for x86_64-linux; `topside check list --system x86_64-linux`"));
        // A category a check names counts, declared at the top configuration
        // or not.
        assert!(refused(Options {
            categories: vec!["vm".into(), "online".into()],
            ..Options::default()
        })
        .is_ok());
        assert!(refused(Options {
            categories: vec!["hardware".into()],
            ..Options::default()
        })
        .unwrap_err()
        .contains("build, eval, online, unit, vm"));
        assert!(refused(Options {
            stages: vec!["pull-request".into()],
            ..Options::default()
        })
        .unwrap_err()
        .contains("its stages are merge"));
    }

    #[test]
    fn missing_features_are_those_not_available() {
        let available = vec!["kvm".to_string(), "big-parallel".to_string()];
        let required = vec!["kvm".to_string(), "nixos-test".to_string()];
        assert_eq!(missing_features(&required, &available), ["nixos-test"]);
        assert!(missing_features(&[], &available).is_empty());
    }

    #[test]
    fn plans_follow_the_flags() {
        let mut vm = entry("boots", "vm", &[]);
        vm.required_features = vec!["kvm".into()];
        let mut probe = entry("probe", "online", &[]);
        probe.volatile = true;
        let none: Vec<String> = Vec::new();
        let default = Options::default();
        assert_eq!(plan(&vm, &default, &none), Plan::Skip(vec!["kvm".into()]));
        assert_eq!(plan(&vm, &default, &["kvm".to_string()]), Plan::Build);
        let require = Options {
            require_features: true,
            ..Options::default()
        };
        assert_eq!(plan(&vm, &require, &none), Plan::Refuse(vec!["kvm".into()]));
        // A cached pass of a volatile check counts unless the run asks
        // for the volatile checks to run again.
        assert_eq!(plan(&probe, &default, &none), Plan::Build);
        let rerun = Options {
            rerun_volatile: true,
            ..Options::default()
        };
        assert_eq!(plan(&probe, &rerun, &none), Plan::Rerun);
        assert_eq!(plan(&vm, &rerun, &none), Plan::Skip(vec!["kvm".into()]));
        // Fetching needs no feature.
        let no_run = Options {
            no_run: true,
            ..Options::default()
        };
        assert_eq!(plan(&vm, &no_run, &none), Plan::Fetch);
        assert_eq!(plan(&probe, &no_run, &none), Plan::Fetch);
    }

    #[test]
    fn modes_map_to_nix_build_flags() {
        assert_eq!(
            build_args(How::Build),
            ["build", "--no-link", "--keep-going"]
        );
        assert_eq!(
            build_args(How::Fetch),
            [
                "build",
                "--no-link",
                "--max-jobs",
                "0",
                "--builders",
                "",
                "--keep-going"
            ]
        );
        assert_eq!(
            build_args(How::Run),
            ["build", "--no-link", "--option", "substitute", "false"]
        );
        assert_eq!(
            build_args(How::Rerun),
            [
                "build",
                "--no-link",
                "--option",
                "substitute",
                "false",
                "--rebuild"
            ]
        );
    }

    #[test]
    fn a_stage_is_certified_when_every_check_it_selects_passed() {
        let all = sample();
        let pass = |name: &str, outcome: Outcome| {
            (
                all.iter().find(|e| e.name == name).unwrap().clone(),
                outcome,
            )
        };
        let results = vec![pass("lint", Outcome::Present), pass("unit", Outcome::Built)];
        assert!(stage_gaps("pull-request", &all, &results).is_empty());
        let results = vec![
            pass("lint", Outcome::Present),
            pass("unit", Outcome::Skipped(vec!["kvm".into()])),
        ];
        assert_eq!(
            stage_gaps("pull-request", &all, &results),
            [("unit".to_string(), "skipped".to_string())]
        );
        // A rerun that failed leaves the stage uncertified for the run,
        // though the marker of an earlier pass stays.
        let results = vec![
            pass("lint", Outcome::RerunFailed { marker: true }),
            pass("unit", Outcome::Built),
        ];
        assert_eq!(
            stage_gaps("pull-request", &all, &results),
            [("lint".to_string(), "failed".to_string())]
        );
        // A check of the stage the selection left out keeps it
        // uncertified.
        let results = vec![pass("lint", Outcome::Present)];
        assert_eq!(
            stage_gaps("pull-request", &all, &results),
            [("unit".to_string(), "not selected".to_string())]
        );
    }

    #[test]
    fn a_refusal_is_the_last_error_nix_printed() {
        let failure = "topside: nix failed:\nerror:\n       … while evaluating the attribute 'volatile'\n         at /x.nix:3:5:\n\n       (stack trace truncated; use '--show-trace' to show the full trace)\n\n       error: caisson: the check `bad` of the top configuration,\n       declared at /x.nix:3, is of the volatile category\n         `online`.\n";
        assert_eq!(
            refusal_message(failure),
            "caisson: the check `bad` of the top configuration,\ndeclared at /x.nix:3, is of the volatile category\n  `online`."
        );
        assert_eq!(
            refusal_message("topside: no such thing"),
            "topside: no such thing"
        );
    }

    fn refused(name: &str, category: &str, stages: &[&str], undecided: &[&str]) -> Entry {
        Entry {
            refused: Some(String::new()),
            undecided_stages: undecided.iter().map(|s| s.to_string()).collect(),
            ..entry(name, category, stages)
        }
    }

    #[test]
    fn a_selection_holds_the_refused_entries_it_may_select() {
        let mut entries = sample();
        entries.push(refused("probe", "online", &["merge"], &["online"]));
        entries.push(refused("odd", "", &[], &[]));
        let held = |options: Options| names(&refused_in(&entries, &options));
        // Every check, a name, and a category: the category of the
        // entry, or any category for an entry whose category throws.
        assert_eq!(held(Options::default()), ["probe", "odd"]);
        assert_eq!(
            held(Options {
                names: vec!["probe".into(), "lint".into()],
                ..Options::default()
            }),
            ["probe"]
        );
        assert_eq!(
            held(Options {
                categories: vec!["eval".into()],
                ..Options::default()
            }),
            ["odd"]
        );
        // A stage that selects the entry or whose `select` throws for
        // it, and not a stage whose `select` returns false for it.
        assert_eq!(
            held(Options {
                stages: vec!["online".into()],
                ..Options::default()
            }),
            ["probe"]
        );
        assert_eq!(
            held(Options {
                stages: vec!["merge".into()],
                names: vec!["probe".into()],
                ..Options::default()
            }),
            ["probe"]
        );
        assert!(held(Options {
            stages: vec!["pull-request".into()],
            ..Options::default()
        })
        .is_empty());
        assert!(held(Options {
            names: vec!["lint".into()],
            ..Options::default()
        })
        .is_empty());
    }

    #[test]
    fn refusals_replace_the_mark_of_their_entries() {
        let data = crate::json::parse(
            r#"{"checks":[{"name":"fine","refused":null},{"name":"bad","refused":true}],"system":"x86_64-linux"}"#,
        )
        .unwrap();
        assert_eq!(refused_names(&data), ["bad"]);
        let data = with_refusals(data, &[("bad".to_string(), "caisson: no".to_string())]);
        assert_eq!(
            data.compact(),
            r#"{"checks":[{"name":"fine","refused":null},{"name":"bad","refused":"caisson: no"}],"system":"x86_64-linux"}"#
        );
        let entries = entries_of(&data);
        assert_eq!(entries[0].refused, None);
        assert_eq!(entries[1].refused.as_deref(), Some("caisson: no"));
    }

    #[test]
    fn skipped_checks_do_not_fail_the_run() {
        assert!(!Outcome::Skipped(vec![]).fails());
        assert!(Outcome::Lacks(vec![]).fails());
        assert!(Outcome::NeedsBuild.fails());
        assert!(Outcome::RerunFailed { marker: true }.fails());
        assert!(!Outcome::Passed { marker: false }.fails());
    }
}
