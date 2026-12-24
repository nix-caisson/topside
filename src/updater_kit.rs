// SPDX-License-Identifier: MIT
//
// What the updaters topside ships share: reading the request of the
// updater contract from standard input, writing the answer, reading
// the tags of a git remote, and choosing with `builtins.match` and
// `builtins.compareVersions`.
//
// The contract: an updater reads a JSON object on standard input,
//
//   { "name": "<dependency>",
//     "identity": { "url": …, "ref": …, "rev": …, "hash": … },
//     "args": { "<key>": <value>, … } }
//
// and writes `{ "ref": "<ref>", "rev": "<revision>" }` on standard
// output, or exits nonzero with its reason on standard error. It does
// not write the repository, compute hashes, or build anything.

use crate::json::{self, Json};
use crate::nix;
use std::io::{Read, Write};
use std::process::{Command, ExitCode, Stdio};

/// The request an updater reads.
pub struct Request {
    pub name: String,
    pub url: String,
    pub reference: Option<String>,
    pub rev: Option<String>,
    pub args: Vec<(String, Json)>,
}

pub fn parse_request(text: &str) -> Result<Request, String> {
    let data = json::parse(text).map_err(|e| format!("the request is not JSON: {e}"))?;
    let identity = data.get("identity");
    let name = data
        .get("name")
        .as_str()
        .ok_or("the request names no dependency")?
        .to_string();
    Ok(Request {
        name,
        url: identity.get("url").as_str().unwrap_or("").to_string(),
        reference: identity.get("ref").as_str().map(str::to_string),
        rev: identity.get("rev").as_str().map(str::to_string),
        args: data.get("args").members().to_vec(),
    })
}

impl Request {
    /// Refuse an argument the updater does not take.
    pub fn check_args(&self, updater: &str, known: &[&str]) -> Result<(), String> {
        for (key, _) in &self.args {
            if !known.contains(&key.as_str()) {
                return Err(format!(
                    "{updater} takes the arguments {}; {key} is not one of them",
                    known.join(", ")
                ));
            }
        }
        Ok(())
    }

    /// The string argument `key`, refusing another type.
    pub fn string_arg(&self, key: &str) -> Result<Option<String>, String> {
        match self.args.iter().find(|(k, _)| k == key).map(|(_, v)| v) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(s)) => Ok(Some(s.clone())),
            Some(Json::Number(n)) => Ok(Some(n.clone())),
            Some(other) => Err(format!(
                "the argument {key} is a string, and {} is not",
                other.compact()
            )),
        }
    }
}

/// The answer an updater writes.
pub fn answer_text(reference: &str, rev: &str) -> String {
    format!(
        "{}\n",
        Json::Object(vec![
            ("ref".to_string(), Json::String(reference.to_string())),
            ("rev".to_string(), Json::String(rev.to_string())),
        ])
        .compact()
    )
}

/// Read the request, run `choose`, and print its answer or its reason.
pub fn main_with(
    updater: &str,
    choose: fn(&Request) -> Result<(String, String), String>,
) -> ExitCode {
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        eprintln!("{updater}: reading the request: {e}");
        return ExitCode::FAILURE;
    }
    let result = parse_request(&text).and_then(|request| choose(&request));
    match result {
        Ok((reference, rev)) => {
            print!("{}", answer_text(&reference, &rev));
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{updater}: {reason}");
            ExitCode::FAILURE
        }
    }
}

/// Run a program and return its standard output, or its error output.
pub fn output(mut command: Command, shown: &str, input: Option<&str>) -> Result<String, String> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot run {shown}: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("writing to {shown}: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("running {shown}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "{shown} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim_end()
        ))
    }
}

/// The tags of `git ls-remote --tags` output, each with the commit it
/// names: the peeled commit of an annotated tag.
pub fn parse_tags(text: &str) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let Some((rev, name)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = name.strip_prefix("refs/tags/") else {
            continue;
        };
        let (tag, peeled) = match tag.strip_suffix("^{}") {
            Some(tag) => (tag, true),
            None => (tag, false),
        };
        match tags.iter_mut().find(|(t, _)| t == tag) {
            Some(entry) if peeled => entry.1 = rev.to_string(),
            Some(_) => {}
            None => tags.push((tag.to_string(), rev.to_string())),
        }
    }
    tags
}

/// The tags of a git remote, with the commit each names.
pub fn remote_tags(remote: &str) -> Result<Vec<(String, String)>, String> {
    let mut command = Command::new("git");
    command.args(["ls-remote", "--tags", "--", remote]);
    let text = output(command, &format!("git ls-remote --tags {remote}"), None)?;
    Ok(parse_tags(&text))
}

/// Evaluate a pure Nix expression with no store and return its value
/// as JSON. The shipped updaters choose with `builtins.match` and
/// `builtins.compareVersions`, so a pattern means what it means to Nix
/// and the greatest version is the one Nix calls greatest.
pub fn nix_value(expr: &str) -> Result<Json, String> {
    let program = std::env::var("TOPSIDE_NIX").unwrap_or_else(|_| "nix".to_string());
    let mut command = Command::new(program);
    command.args([
        "--extra-experimental-features",
        "nix-command",
        "eval",
        "--json",
        "--store",
        "dummy://",
        "--expr",
        expr,
    ]);
    let text = output(command, "nix", None)?;
    json::parse(&text).map_err(|e| format!("nix printed {e}"))
}

/// A list of strings as a Nix expression.
pub fn nix_strings(items: &[String]) -> String {
    nix::string_list(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_carry_the_identity_and_the_arguments() {
        let request = parse_request(
            r#"{ "name": "colmena", "identity": { "url": "github:z/colmena/v0.4.0", "ref": "v0.4.0", "rev": "0c9a", "hash": "sha256-x" }, "args": { "pattern": "^v.*$" } }"#,
        )
        .unwrap();
        assert_eq!(request.name, "colmena");
        assert_eq!(request.reference.as_deref(), Some("v0.4.0"));
        assert_eq!(
            request.string_arg("pattern").unwrap().as_deref(),
            Some("^v.*$")
        );
        assert!(request.check_args("tag", &["pattern"]).is_ok());
        assert!(request
            .check_args("tag", &["other"])
            .unwrap_err()
            .contains("pattern is not one of them"));
        assert!(parse_request("{}").is_err());
    }

    #[test]
    fn answers_are_a_ref_and_a_revision() {
        assert_eq!(
            answer_text("v1", "abc"),
            "{\"ref\":\"v1\",\"rev\":\"abc\"}\n"
        );
    }

    #[test]
    fn annotated_tags_name_their_peeled_commit() {
        let text = "aaa\trefs/tags/v1.0.0\nbbb\trefs/tags/v1.1.0\nccc\trefs/tags/v1.1.0^{}\n";
        assert_eq!(
            parse_tags(text),
            [
                ("v1.0.0".to_string(), "aaa".to_string()),
                ("v1.1.0".to_string(), "ccc".to_string())
            ]
        );
    }
}
