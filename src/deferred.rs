// SPDX-License-Identifier: MIT
//
// Deferred configurations: configurations whose evaluation waits for
// args, values a deployment tool supplies after the flake is evaluated.
// topside finalizes a deferred configuration by calling the `finalize` of its entry with the
// args it has, merged from the args it cached earlier and
// the args the discovery program of the configuration prints when
// `--discover-deferred` is given, which win. caisson-core, the
// library that caisson builds configurations and their manifests with,
// fills each arg the configuration needs and topside lacks with an
// error that
// carries the marker `caisson-deferred: needs <path>`. An evaluation
// blocked on an arg names the arg in its error, which is where topside
// reads it.
//
// The cache keeps only the args the configuration marks cacheable, in
// a file only its user can read, under `$XDG_CACHE_HOME/topside`. No
// arg goes into the Nix store: topside passes the args to `nix eval`
// inline, in the `--apply` expression.

use crate::eval::{Failure, Source};
use crate::json::{self, Json};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The marker of the error caisson-core puts in place of an arg that
/// was not given.
const MARKER: &str = "caisson-deferred: needs ";

/// The arg an evaluation is blocked on, read from the error nix printed.
/// Nix prints the thrown message last, after a trace that may quote the
/// source of the `throw`, which holds the marker too, so the last
/// occurrence of the marker is the occurrence read.
pub fn blocked_on(message: &str) -> Option<String> {
    let start = message.rfind(MARKER)? + MARKER.len();
    let rest = &message[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == '`')
        .unwrap_or(rest.len());
    let arg = &rest[..end];
    (!arg.is_empty()).then(|| arg.to_string())
}

/// The system topside runs on, as Nix names it.
pub fn current_system() -> String {
    let arch = std::env::consts::ARCH;
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{arch}-{os}")
}

/// The args of a source, with the sentence that says where they came
/// from.
#[derive(Clone, Debug)]
pub struct Layer {
    pub args: Json,
    pub source: String,
}

/// The args of `layers` merged, the first lowest: an object merges with
/// an object name by name, and any other value replaces the value of the
/// lower layers. Beside them, the same structure with the sentence of the
/// source a value came from in place of each value, which topside
/// passes as `argsSource` when it finalizes.
pub fn merge(layers: &[Layer]) -> (Json, Json) {
    fn sourced(args: &Json, source: &str) -> Json {
        match args {
            Json::Object(members) => Json::Object(
                members
                    .iter()
                    .map(|(name, sub)| (name.clone(), sourced(sub, source)))
                    .collect(),
            ),
            _ => Json::String(source.to_string()),
        }
    }
    fn over(lower: &Json, upper: &Json) -> Json {
        match (lower, upper) {
            (Json::Object(below), Json::Object(above)) => {
                let mut members = below.clone();
                for (name, value) in above {
                    match members.iter_mut().find(|(known, _)| known == name) {
                        Some((_, kept)) => *kept = over(kept, value),
                        None => members.push((name.clone(), value.clone())),
                    }
                }
                Json::Object(members)
            }
            _ => upper.clone(),
        }
    }
    let mut args = Json::Object(Vec::new());
    let mut sources = Json::Object(Vec::new());
    for layer in layers {
        args = over(&args, &layer.args);
        sources = over(&sources, &sourced(&layer.args, &layer.source));
    }
    (args, sources)
}

/// Whether the sources that `merge` returns hold `source` for any value.
pub fn gave(sources: &Json, source: &str) -> bool {
    match sources {
        Json::Object(members) => members.iter().any(|(_, sub)| gave(sub, source)),
        other => other.as_str() == Some(source),
    }
}

/// A date and time in UTC, to the minute.
pub fn utc_minute(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3_600,
        (rest % 3_600) / 60
    )
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The directory the cache lives in.
fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("topside").join("deferred"))
}

/// FNV-1a, 64 bits: the name of a cache file, from the top configuration and the
/// attribute path of the configuration.
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn cache_file(top: &str, path_json: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!(
        "{:016x}.json",
        fnv1a(&format!("{top}\n{path_json}"))
    )))
}

/// The args cached for the configuration at `path_json` of `top`, with
/// when they were found.
pub fn read_cache(top: &str, path_json: &str) -> Option<(Json, u64)> {
    let text = std::fs::read_to_string(cache_file(top, path_json)?).ok()?;
    let data = json::parse(&text).ok()?;
    if data.get("top").as_str() != Some(top) || data.get("path").as_str() != Some(path_json) {
        return None;
    }
    let found = u64::try_from(data.get("found").as_i64()?).ok()?;
    Some((data.get("args").clone(), found))
}

/// The cache files there are, of any top configuration.
fn cache_files() -> Vec<PathBuf> {
    let Some(dir) = cache_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

/// Whether the cache holds args of any top configuration.
pub fn cache_holds_any() -> bool {
    !cache_files().is_empty()
}

/// The args cached for each deferred configuration of `top`: the JSON
/// of its attribute path, the args, and when they were found.
pub fn read_cache_of(top: &str) -> Vec<(String, Json, u64)> {
    let mut found: Vec<(String, Json, u64)> = cache_files()
        .iter()
        .filter_map(|file| {
            let data = json::parse(&std::fs::read_to_string(file).ok()?).ok()?;
            if data.get("top").as_str() != Some(top) {
                return None;
            }
            let path_json = data.get("path").as_str()?.to_string();
            // A file is read as `read_cache` reads it, under the name the
            // top configuration and the path give it.
            if cache_file(top, &path_json).as_ref() != Some(file) {
                return None;
            }
            let when = u64::try_from(data.get("found").as_i64()?).ok()?;
            Some((path_json, data.get("args").clone(), when))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Keep the cacheable args, by the name paths `cacheable` lists, in a
/// file only its user can read.
pub fn write_cache(
    top: &str,
    path_json: &str,
    args: &Json,
    cacheable: &[Vec<String>],
    found: u64,
) -> Result<(), String> {
    let file = cache_file(top, path_json)
        .ok_or("no cache directory: neither XDG_CACHE_HOME nor HOME is set")?;
    let dir = file.parent().ok_or("no cache directory")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    restrict(dir, 0o700)?;
    let record = Json::Object(vec![
        ("top".to_string(), Json::String(top.to_string())),
        ("path".to_string(), Json::String(path_json.to_string())),
        ("found".to_string(), Json::Number(found.to_string())),
        ("args".to_string(), only(args, cacheable)),
    ]);
    let temporary = file.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut out = options
        .open(&temporary)
        .map_err(|e| format!("{}: {e}", temporary.display()))?;
    restrict(&temporary, 0o600)?;
    out.write_all(record.pretty().as_bytes())
        .and_then(|()| out.write_all(b"\n"))
        .map_err(|e| format!("{}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, &file).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

/// The parts of `args` at the name paths `keep` lists.
pub fn only(args: &Json, keep: &[Vec<String>]) -> Json {
    fn walk(value: &Json, keep: &[&[String]]) -> Option<Json> {
        if keep.iter().any(|path| path.is_empty()) {
            return Some(value.clone());
        }
        let members: Vec<(String, Json)> = value
            .members()
            .iter()
            .filter_map(|(name, sub)| {
                let below: Vec<&[String]> = keep
                    .iter()
                    .filter(|path| path.first() == Some(name))
                    .map(|path| &path[1..])
                    .collect();
                if below.is_empty() {
                    None
                } else {
                    walk(sub, &below).map(|kept| (name.clone(), kept))
                }
            })
            .collect();
        (!members.is_empty()).then_some(Json::Object(members))
    }
    let keep: Vec<&[String]> = keep.iter().map(Vec::as_slice).collect();
    walk(args, &keep).unwrap_or(Json::Object(Vec::new()))
}

/// The name paths of a list of lists of strings, as a query returns
/// them.
pub fn name_paths(json: &Json) -> Vec<Vec<String>> {
    json.as_array()
        .iter()
        .map(|path| path.strings().into_iter().map(str::to_string).collect())
        .collect()
}

/// The directory a discovery program runs in. A deployment tool may
/// find its flake from the working directory, so a program runs in the
/// directory of the top configuration, which has to be a local directory.
pub fn working_directory(source: &Source) -> Result<PathBuf, String> {
    match source {
        Source::Flake(reference) => {
            let local = if let Some(rest) = reference.strip_prefix("path:") {
                Some(rest)
            } else if let Some(rest) = reference.strip_prefix("git+file://") {
                Some(rest)
            } else if !reference.contains(':') {
                Some(reference.as_str())
            } else {
                None
            };
            match local.map(|l| Path::new(l.split(['?', '#']).next().unwrap_or(l))) {
                Some(path) if path.is_dir() => Ok(path.to_path_buf()),
                _ => Err(format!(
                    "a discovery program runs in the directory of the top configuration, and the top configuration `{reference}` is not a local directory"
                )),
            }
        }
        Source::File { path, .. } => Ok(Path::new(path)
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))),
    }
}

/// Build the discovery program and run it: the args it prints, as JSON.
/// `overrides` are passed to it as `--override-input` flags, for a
/// program that evaluates the flake again.
pub fn discover(
    drv_path: &str,
    program: &str,
    directory: &Path,
    overrides: &[(String, String)],
) -> Result<Json, String> {
    let nix = std::env::var("TOPSIDE_NIX").unwrap_or_else(|_| "nix".to_string());
    let built = Command::new(&nix)
        .args(["--extra-experimental-features", "nix-command flakes"])
        .args(["build", "--no-link", "--print-out-paths"])
        .arg(format!("{drv_path}^out"))
        .output()
        .map_err(|e| format!("cannot run {nix}: {e}"))?;
    if !built.status.success() {
        return Err(format!(
            "building its discovery program failed: {}",
            first_error_line(&String::from_utf8_lossy(&built.stderr))
        ));
    }
    let out = String::from_utf8_lossy(&built.stdout).trim().to_string();
    let executable = Path::new(&out).join("bin").join(program);
    let mut command = Command::new(&executable);
    command.current_dir(directory);
    for (input, reference) in overrides {
        command.args(["--override-input", input, reference]);
    }
    let ran = command
        .output()
        .map_err(|e| format!("cannot run {}: {e}", executable.display()))?;
    if !ran.status.success() {
        return Err(format!(
            "its discovery program failed: {}",
            first_error_line(&String::from_utf8_lossy(&ran.stderr))
        ));
    }
    json::parse(&String::from_utf8_lossy(&ran.stdout))
        .map_err(|e| format!("its discovery program printed {e}"))
}

/// The first line of an error output that says something, for a note,
/// without its `error: ` prefix.
pub fn first_error_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with("error:") && line.len() > "error:".len())
        .or_else(|| text.lines().map(str::trim).find(|line| !line.is_empty()))
        .map(|line| line.strip_prefix("error: ").unwrap_or(line))
        .unwrap_or("no message")
        .to_string()
}

/// What stopped a deferred evaluation: an arg it is blocked on, or
/// another error.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Blocked(String),
    Failed(String),
}

pub fn outcome(failure: &Failure) -> Outcome {
    match blocked_on(&failure.0) {
        Some(arg) => Outcome::Blocked(arg),
        None => Outcome::Failed(
            crate::checks::refusal_message(&failure.0)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocking_arg_is_read_from_the_error() {
        let stderr = "error:\n       … while evaluating\n       error: caisson-deferred: needs outputs.db.address\n";
        assert_eq!(blocked_on(stderr).as_deref(), Some("outputs.db.address"));
        assert_eq!(blocked_on("error: attribute 'x' missing"), None);
        let quoted = "error:\n       … while calling the 'throw' builtin\n         at /nix/store/x-source/lib.nix:12:15:\n           12|               or (builtins.throw \"caisson-deferred: needs ${builtins.concatStringsSep \".\" path}\")\n             |               ^\n\n       error: caisson-deferred: needs outputs.web.address\n";
        assert_eq!(blocked_on(quoted).as_deref(), Some("outputs.web.address"));
    }

    /// A failure is the whole last `error:` block, on one line and
    /// without the prefix, so a refusal keeps its remedy.
    #[test]
    fn a_failure_keeps_every_line_of_its_last_error() {
        let stderr = "error:\n       … while evaluating the attribute 'tree'\n\n       error: caisson.nixos: the configuration `box` has no source.\n       Select such a source with `ecosystemSrc`.\n";
        assert_eq!(
            outcome(&Failure(stderr.to_string())),
            Outcome::Failed(
                "caisson.nixos: the configuration `box` has no source. Select such a source with `ecosystemSrc`."
                    .to_string()
            )
        );
    }

    #[test]
    fn the_first_error_line_loses_its_prefix() {
        assert_eq!(
            first_error_line("warning: x\nerror: attribute 'x' missing\n"),
            "attribute 'x' missing"
        );
    }

    #[test]
    fn dates_are_utc_minutes() {
        assert_eq!(utc_minute(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_minute(1_793_000_520), "2026-10-26 07:42 UTC");
        assert_eq!(utc_minute(951_782_400), "2000-02-29 00:00 UTC");
    }

    #[test]
    fn only_the_cacheable_args_are_kept() {
        let args = json::parse(
            r#"{"system":"x86_64-linux","outputs":{"db":{"address":"10.0.0.5","token":"not-cacheable"}}}"#,
        )
        .unwrap();
        let keep = vec![
            vec!["system".to_string()],
            vec![
                "outputs".to_string(),
                "db".to_string(),
                "address".to_string(),
            ],
        ];
        assert_eq!(
            only(&args, &keep).compact(),
            r#"{"system":"x86_64-linux","outputs":{"db":{"address":"10.0.0.5"}}}"#
        );
        assert_eq!(only(&args, &[]).compact(), "{}");
    }

    fn layer(args: &str, source: &str) -> Layer {
        Layer {
            args: json::parse(args).unwrap(),
            source: source.to_string(),
        }
    }

    /// What the discovery program printed wins over the cache, name by
    /// name, and the sources follow the values.
    #[test]
    fn discovered_args_win_over_cached_ones_name_by_name() {
        let (args, sources) = merge(&[
            layer(
                r#"{"system":"x86_64-linux","outputs":{"web":{"port":80,"address":"cached"}}}"#,
                "cached",
            ),
            layer(r#"{"outputs":{"web":{"port":8080}}}"#, "discovered"),
        ]);
        assert_eq!(
            args.compact(),
            r#"{"system":"x86_64-linux","outputs":{"web":{"port":8080,"address":"cached"}}}"#
        );
        assert_eq!(
            sources.compact(),
            r#"{"system":"cached","outputs":{"web":{"port":"discovered","address":"cached"}}}"#
        );
    }

    #[test]
    fn a_value_that_is_no_object_replaces_the_lower_layers() {
        let (args, sources) = merge(&[
            layer(r#"{"a":{"b":1,"c":2}}"#, "cached"),
            layer(r#"{"a":null}"#, "discovered"),
        ]);
        assert_eq!(args.compact(), r#"{"a":null}"#);
        assert_eq!(sources.compact(), r#"{"a":"discovered"}"#);
        let (args, _) = merge(&[
            layer(r#"{"a":1}"#, "cached"),
            layer(r#"{"a":{"b":2}}"#, "discovered"),
        ]);
        assert_eq!(args.compact(), r#"{"a":{"b":2}}"#);
    }

    /// A source whose every value a later source replaced gave nothing.
    #[test]
    fn a_source_gave_what_survives_the_merge() {
        let (_, sources) = merge(&[
            layer(r#"{"system":"x86_64-linux"}"#, "cached"),
            layer(r#"{"system":"aarch64-linux","a":{"b":1}}"#, "discovered"),
        ]);
        assert!(!gave(&sources, "cached"));
        assert!(gave(&sources, "discovered"));
    }

    #[test]
    fn the_cache_is_readable_by_its_user_alone() {
        let root = std::env::temp_dir().join(format!("topside-cache-{}", std::process::id()));
        std::env::set_var("XDG_CACHE_HOME", &root);
        assert!(!cache_holds_any());
        let args = json::parse(r#"{"system":"x86_64-linux","secret":"s"}"#).unwrap();
        write_cache("top", "[\"a\"]", &args, &[vec!["system".to_string()]], 42).unwrap();
        assert!(cache_holds_any());
        let (cached, found) = read_cache("top", "[\"a\"]").unwrap();
        assert_eq!(cached.compact(), r#"{"system":"x86_64-linux"}"#);
        assert_eq!(found, 42);
        assert!(read_cache("other", "[\"a\"]").is_none());
        // Every configuration of a top configuration is read at once, and only
        // those of that top configuration.
        write_cache("top", "[\"b\"]", &args, &[], 43).unwrap();
        write_cache("other", "[\"a\"]", &args, &[], 44).unwrap();
        let all: Vec<(String, String, u64)> = read_cache_of("top")
            .into_iter()
            .map(|(path, args, found)| (path, args.compact(), found))
            .collect();
        assert_eq!(
            all,
            vec![
                (
                    "[\"a\"]".to_string(),
                    r#"{"system":"x86_64-linux"}"#.to_string(),
                    42
                ),
                ("[\"b\"]".to_string(), "{}".to_string(), 43),
            ]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let file = cache_file("top", "[\"a\"]").unwrap();
            assert_eq!(
                std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_remote_top_configuration_has_no_working_directory() {
        assert!(working_directory(&Source::Flake("github:a/b".to_string())).is_err());
        assert!(working_directory(&Source::Flake(".".to_string())).is_ok());
    }
}
