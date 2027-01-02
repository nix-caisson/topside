// SPDX-License-Identifier: MIT
//
// Running nix: the top configuration a command names (`--flake` or `--file`),
// the queries topside evaluates against its manifest, and the reference
// the top configuration prints as.

use crate::json::{self, Json};
use crate::nix;
use std::process::Command;

/// Where the top configuration comes from, as the command line named it.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Flake(String),
    File { path: String, attr: Option<String> },
}

#[derive(Clone, Debug)]
pub struct Top {
    pub source: Source,
    /// `--override-input <input> <ref>` pairs, passed through to nix.
    pub overrides: Vec<(String, String)>,
}

/// A failure, with the message to print.
#[derive(Debug)]
pub struct Failure(pub String);

const PRELUDE: &str = include_str!("prelude.nix");

/// A value of the `args` of a query, written as Nix.
pub enum Arg {
    Str(String),
    List(Vec<String>),
    Bool(bool),
}

pub fn args_expr(args: &[(&str, Arg)]) -> String {
    let mut out = String::from("{");
    for (name, value) in args {
        let text = match value {
            Arg::Str(s) => nix::escape_string(s),
            Arg::List(items) => nix::string_list(items),
            Arg::Bool(b) => b.to_string(),
        };
        out.push_str(&format!(" {} = {};", nix::escape_identifier(name), text));
    }
    out.push_str(" }");
    out
}

/// The function `nix eval --apply` receives: the prelude applied to the
/// arguments, the top configuration located in what nix evaluated, the manifest at
/// the attribute path, and the body of the query applied to all of it.
/// The prelude is applied a second time with the located manifest as
/// `topManifest`, so the paths it prints are relative to that manifest.
pub fn apply_expr(args: &str, body: &str) -> String {
    format!(
        "root:\nlet\n  args0 = {args};\n  prelude0 = (\n{PRELUDE}\n  ) args0;\n  top = prelude0.locate root;\n  args = args0 // {{ topManifest = prelude0.manifestAt top; }};\n  prelude = (\n{PRELUDE}\n  ) args;\n  target = prelude.at top args.manifestPath;\n  scope = prelude // {{\n    inherit args top target;\n    manifest = prelude.manifestAt target;\n  }};\nin\n(\n{body}\n) scope\n"
    )
}

/// `nix`, or the program `$TOPSIDE_NIX` names, with flakes enabled.
pub fn nix_command() -> Command {
    let program = std::env::var("TOPSIDE_NIX").unwrap_or_else(|_| "nix".to_string());
    let mut command = Command::new(program);
    command.args(["--extra-experimental-features", "nix-command flakes"]);
    command
}

impl Top {
    fn add_overrides(&self, command: &mut Command) {
        for (input, reference) in &self.overrides {
            command.args(["--override-input", input, reference]);
        }
    }

    /// Evaluate `apply` against what the top configuration evaluates to, returning the
    /// JSON nix printed.
    pub fn eval_raw(&self, apply: &str) -> Result<String, Failure> {
        let mut command = nix_command();
        command.args(["eval", "--json"]);
        match &self.source {
            Source::Flake(reference) => {
                command.arg("--no-write-lock-file");
                command.arg(format!("{reference}#caisson.manifest"));
            }
            Source::File { path, attr } => {
                command.args(["--impure", "--file", path]);
                if let Some(attr) = attr {
                    command.arg(attr);
                }
            }
        }
        command.args(["--apply", apply]);
        self.add_overrides(&mut command);
        run(command)
    }

    pub fn eval(&self, apply: &str) -> Result<Json, Failure> {
        let text = self.eval_raw(apply)?;
        json::parse(&text).map_err(|e| Failure(format!("topside: nix printed {e}")))
    }

    /// The top configuration as it is printed, and the name the cache of
    /// deferred args keeps it under. A flake prints as the reference Nix
    /// locks it to, and the cache keeps it under the reference Nix
    /// resolves it to, without the revision, so the args outlive a
    /// commit. A file prints as the flags that named it, and the cache
    /// keeps it under its absolute path, so the same file is the same
    /// top configuration from any directory.
    pub fn label_and_identity(&self) -> Result<(String, String), Failure> {
        match &self.source {
            Source::Flake(reference) => {
                let mut command = nix_command();
                command.args([
                    "flake",
                    "metadata",
                    "--json",
                    "--no-write-lock-file",
                    reference,
                ]);
                self.add_overrides(&mut command);
                let text = run(command)?;
                let metadata = json::parse(&text)
                    .map_err(|e| Failure(format!("topside: nix flake metadata printed {e}")))?;
                for (input, _) in &self.overrides {
                    check_override(metadata.get("locks"), input, reference)?;
                }
                let label = metadata
                    .get("url")
                    .as_str()
                    .or_else(|| metadata.get("resolvedUrl").as_str())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        Failure(format!(
                            "topside: nix flake metadata gave no locked URL for {reference}"
                        ))
                    })?;
                let identity = metadata
                    .get("resolvedUrl")
                    .as_str()
                    .or_else(|| metadata.get("originalUrl").as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| label.clone());
                Ok((label, identity))
            }
            Source::File { path, attr } => {
                let label = match attr {
                    Some(attr) => format!("--file {path} --attr {attr}"),
                    None => format!("--file {path}"),
                };
                let absolute = std::fs::canonicalize(path)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| path.clone());
                let identity = match attr {
                    Some(attr) => format!("--file {absolute} --attr {attr}"),
                    None => format!("--file {absolute}"),
                };
                Ok((label, identity))
            }
        }
    }
}

/// Refuse an `--override-input` name that names no input of the flake
/// whose lock is `locks`. The name is a path of input names split on
/// `/`, read from the root node: each segment is an input of the node
/// the segments before it name. An input that is a string names a
/// node, and an input that is a list follows a path of input names
/// from the root.
pub fn check_override(locks: &Json, input: &str, reference: &str) -> Result<(), Failure> {
    let nodes = locks.get("nodes");
    // A Nix that prints no lock with the metadata leaves the check to
    // Nix.
    if nodes.is_null() {
        return Ok(());
    }
    let root = locks.get("root").as_str().unwrap_or("root").to_string();
    // The names of the inputs of `node`, sorted and joined.
    let inputs_of = |node: &str| {
        let mut names: Vec<&str> = nodes
            .get(node)
            .get("inputs")
            .members()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        names.sort_unstable();
        names.join(", ")
    };
    // The node an input of `node` leads to, or None when `node` has no
    // such input or the input leads nowhere.
    fn step(nodes: &Json, root: &str, node: &str, segment: &str) -> Option<String> {
        match nodes.get(node).get("inputs").get(segment) {
            Json::String(next) => Some(next.clone()),
            Json::Array(path) => {
                let mut here = root.to_string();
                for name in path {
                    here = step(nodes, root, &here, name.as_str()?)?;
                }
                Some(here)
            }
            _ => None,
        }
    }
    let segments: Vec<&str> = input.split('/').collect();
    let mut node = root.clone();
    for (i, segment) in segments.iter().enumerate() {
        match step(nodes, &root, &node, segment) {
            Some(next) => node = next,
            None if segments.len() == 1 => {
                return Err(Failure(format!(
                    "topside: --override-input {input} names no input of the flake {reference}; its inputs are {}",
                    inputs_of(&root)
                )))
            }
            None => {
                let above = segments[..i].join("/");
                let what = if i == 0 {
                    format!("the flake {reference} has no input `{segment}`")
                } else {
                    format!("the input `{above}` has no input `{segment}`")
                };
                return Err(Failure(format!(
                    "topside: --override-input {input} names no input of the flake {reference}: {what}; its inputs are {}",
                    inputs_of(&node)
                )));
            }
        }
    }
    Ok(())
}

fn run(mut command: Command) -> Result<String, Failure> {
    let output = command.output().map_err(|e| {
        Failure(format!(
            "topside: cannot run {:?}: {e}",
            command.get_program()
        ))
    })?;
    if output.status.success() {
        return String::from_utf8(output.stdout)
            .map_err(|_| Failure("topside: nix printed invalid UTF-8".to_string()));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(Failure(failure_message(&stderr)))
}

/// What to print of the error output of nix: the message of a refusal
/// the query threw, every line of it, or else everything nix said from
/// its error on.
pub fn failure_message(stderr: &str) -> String {
    if stderr
        .lines()
        .any(|line| line.trim_start().starts_with("error: topside: "))
    {
        return crate::checks::refusal_message(stderr);
    }
    let kept: Vec<&str> = stderr
        .lines()
        .skip_while(|line| !line.starts_with("error"))
        .collect();
    let text = if kept.is_empty() {
        stderr.trim_end().to_string()
    } else {
        kept.join("\n")
    };
    format!("topside: nix failed:\n{text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_nix() {
        let text = args_expr(&[
            (
                "manifestPath",
                Arg::List(vec!["children".into(), "a.b".into()]),
            ),
            ("manifestPathText", Arg::Str("x$y".into())),
            ("describe", Arg::Bool(false)),
        ]);
        assert_eq!(
            text,
            "{ manifestPath = [ \"children\" \"a.b\" ]; manifestPathText = \"x\\$y\"; describe = false; }"
        );
    }

    #[test]
    fn refusals_print_alone() {
        let stderr = "warning: x\nerror:\n       … while calling\n       error: topside: no manifest at the attribute path `a`: the manifest of the top configuration has no attribute `a`\n";
        assert_eq!(
            failure_message(stderr),
            "topside: no manifest at the attribute path `a`: the manifest of the top configuration has no attribute `a`"
        );
    }

    #[test]
    fn a_refusal_keeps_every_line() {
        let stderr = "error:\n       … while calling the 'throw' builtin\n         at «string»:12:5:\n\n       (stack trace truncated; use '--show-trace' to show the full, detailed trace)\n\n       error: topside: caisson refuses the configuration `box`.\n       Select a source with `ecosystemSrc`.\n         It is indented.\n\n";
        assert_eq!(
            failure_message(stderr),
            "topside: caisson refuses the configuration `box`.\nSelect a source with `ecosystemSrc`.\n  It is indented."
        );
    }

    #[test]
    fn other_failures_print_from_the_error() {
        let stderr = "warning: not writing modified lock file\nerror: flake 'x' does not provide attribute 'caisson'\n";
        assert_eq!(
            failure_message(stderr),
            "topside: nix failed:\nerror: flake 'x' does not provide attribute 'caisson'"
        );
    }

    fn locks() -> Json {
        json::parse(
            r#"{"root":"root","nodes":{
              "root":{"inputs":{"caisson":"caisson","nixpkgs":"nixpkgs","hm":"hm"}},
              "caisson":{"inputs":{"nixpkgs":"nixpkgs_2"}},
              "nixpkgs":{},"nixpkgs_2":{},
              "hm":{"inputs":{"nixpkgs":["nixpkgs"]}}}}"#,
        )
        .unwrap()
    }

    #[test]
    fn overrides_name_inputs_of_the_lock() {
        let locks = locks();
        for name in ["caisson", "nixpkgs", "caisson/nixpkgs", "hm/nixpkgs"] {
            assert!(check_override(&locks, name, ".").is_ok(), "{name}");
        }
    }

    #[test]
    fn an_override_that_names_no_input_is_refused() {
        let locks = locks();
        let Err(Failure(message)) = check_override(&locks, "nixpkgz", "path:.") else {
            panic!("nixpkgz was not refused");
        };
        assert_eq!(
            message,
            "topside: --override-input nixpkgz names no input of the flake path:.; its inputs are caisson, hm, nixpkgs"
        );
        let Err(Failure(message)) = check_override(&locks, "caisson/nixpkgz", "path:.") else {
            panic!("caisson/nixpkgz was not refused");
        };
        assert_eq!(
            message,
            "topside: --override-input caisson/nixpkgz names no input of the flake path:.: the input `caisson` has no input `nixpkgz`; its inputs are nixpkgs"
        );
        let Err(Failure(message)) = check_override(&locks, "nixpkgz/x", "path:.") else {
            panic!("nixpkgz/x was not refused");
        };
        assert_eq!(
            message,
            "topside: --override-input nixpkgz/x names no input of the flake path:.: the flake path:. has no input `nixpkgz`; its inputs are caisson, hm, nixpkgs"
        );
        assert!(check_override(&locks, "hm/nixpkgs/x", "path:.").is_err());
    }
}
