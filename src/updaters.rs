// SPDX-License-Identifier: MIT
//
// Updaters: the programs that decide where a dependency goes next. A
// name resolves against the updaters file, then against `tag` and
// `release`, which topside ships in its closure; `native` runs no
// program. An updater runs under the updater contract: topside writes a
// JSON request on its standard input and reads a JSON answer, a ref and
// a revision, from its standard output, or its reason from its standard
// error when it exits nonzero. It runs in a cleared environment that
// holds the credential Nix would use for its dependency and no other.
//
// The updaters file, $XDG_CONFIG_HOME/topside/updaters (by default
// ~/.config/topside/updaters), is a JSON object from each updater name
// to the absolute path of the program that runs under it:
//
//   { "hydra": "/nix/store/…-hydra-updater/bin/hydra-updater" }
//
// The home-manager module of this flake writes it from
// `programs.topside.updaters`, and a user without home-manager writes it
// by hand. A name in it replaces a shipped updater of the same name;
// `native` names the updater of the pin system and cannot be mapped.

use crate::credentials;
use crate::json::{self, Json};
use crate::remote;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What an updater name resolves to.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolved {
    Native,
    Program {
        path: PathBuf,
        origin: String,
    },
    /// No updater has the name; the hint says how to install one.
    Missing {
        hint: String,
    },
}

/// The updaters topside ships.
pub const SHIPPED: [&str; 2] = ["tag", "release"];

/// The program of a shipped updater: `libexec/topside/<name>` beside
/// the directory of the topside binary, as the package installs it, or
/// `topside-updater-<name>` beside the binary, as cargo builds it.
fn shipped_program(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join("../libexec/topside").join(name),
        dir.join(format!("topside-updater-{name}")),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// The path of the updaters file.
pub fn updaters_file() -> Option<PathBuf> {
    let config = match std::env::var("XDG_CONFIG_HOME") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var("HOME").ok()?).join(".config"),
    };
    Some(config.join("topside").join("updaters"))
}

/// A path as the plan prints it, with `~` for $HOME.
pub fn shown_path(path: &Path) -> String {
    let text = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() => match text.strip_prefix(&home) {
            Some(rest) if rest.starts_with('/') => format!("~{rest}"),
            _ => text,
        },
        _ => text,
    }
}

/// The entries of an updaters file.
pub fn parse_updaters(text: &str) -> Result<Vec<(String, PathBuf)>, String> {
    let data = json::parse(text).map_err(|e| format!("it is not JSON: {e}"))?;
    let Json::Object(members) = data else {
        return Err("it is not a JSON object from updater names to programs".to_string());
    };
    let mut out = Vec::new();
    for (name, value) in members {
        if name == "native" {
            return Err(
                "it maps native, which names the updater of the pin system and runs no program"
                    .to_string(),
            );
        }
        let Some(path) = value.as_str().filter(|p| p.starts_with('/')) else {
            return Err(format!(
                "it maps {name} to {}, which is not the absolute path of a program",
                value.compact()
            ));
        };
        out.push((name, PathBuf::from(path)));
    }
    Ok(out)
}

/// The updaters installed on this machine: the entries of the updaters
/// file, and the file as the plan prints it.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub entries: Vec<(String, PathBuf)>,
    pub file: String,
}

impl Installed {
    /// Read the updaters file; a missing file installs nothing.
    pub fn load() -> Result<Installed, String> {
        let Some(path) = updaters_file() else {
            return Ok(Installed::default());
        };
        let file = shown_path(&path);
        let entries = match std::fs::read_to_string(&path) {
            Ok(text) => parse_updaters(&text).map_err(|e| format!("topside: {file}: {e}"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("topside: reading {file}: {e}")),
        };
        Ok(Installed { entries, file })
    }

    /// Resolve an updater name: `native`, an entry of the updaters
    /// file, a shipped updater, or nothing.
    pub fn resolve(&self, name: &str) -> Resolved {
        if name == "native" {
            return Resolved::Native;
        }
        if let Some((_, path)) = self.entries.iter().find(|(n, _)| n == name) {
            return Resolved::Program {
                path: path.clone(),
                origin: format!("installed in {}", self.file),
            };
        }
        if SHIPPED.contains(&name) {
            if let Some(path) = shipped_program(name) {
                return Resolved::Program {
                    path,
                    origin: format!("shipped with topside {}", env!("CARGO_PKG_VERSION")),
                };
            }
        }
        let file = if self.file.is_empty() {
            "$XDG_CONFIG_HOME/topside/updaters".to_string()
        } else {
            self.file.clone()
        };
        Resolved::Missing {
            hint: format!(
                "programs.topside.updaters.{} = <package>;   in the home-manager configuration, or the same name in {file}",
                crate::nix::escape_identifier(name)
            ),
        }
    }
}

/// The request of the contract.
pub struct Request<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub reference: Option<&'a str>,
    pub rev: Option<&'a str>,
    pub hash: Option<&'a str>,
    pub args: &'a [(String, Json)],
}

fn text_or_null(value: Option<&str>) -> Json {
    value
        .map(|s| Json::String(s.to_string()))
        .unwrap_or(Json::Null)
}

impl Request<'_> {
    pub fn json(&self) -> Json {
        Json::Object(vec![
            ("name".to_string(), Json::String(self.name.to_string())),
            (
                "identity".to_string(),
                Json::Object(vec![
                    ("url".to_string(), Json::String(self.url.to_string())),
                    ("ref".to_string(), text_or_null(self.reference)),
                    ("rev".to_string(), text_or_null(self.rev)),
                    ("hash".to_string(), text_or_null(self.hash)),
                ]),
            ),
            ("args".to_string(), Json::Object(self.args.to_vec())),
        ])
    }
}

/// The answer of the contract: the ref an updater chose and the
/// revision it resolved to.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub reference: String,
    pub rev: String,
}

pub fn parse_answer(text: &str) -> Result<Answer, String> {
    let data = json::parse(text).map_err(|e| format!("its answer is not JSON: {e}"))?;
    let field = |key: &str| {
        data.get(key)
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| format!("its answer has no {key}"))
    };
    let rev = field("rev")?;
    if rev.len() != 40 || !rev.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("the rev {rev} in its answer is not a git revision"));
    }
    Ok(Answer {
        reference: field("ref")?,
        rev,
    })
}

/// Run an updater program on a request, in an environment cleared to
/// `env`. The reason it gave, its first line of error output or its
/// exit status, when it failed.
pub fn run(
    program: &PathBuf,
    request: &Request,
    env: &[(String, String)],
) -> Result<Answer, String> {
    let mut command = Command::new(program);
    command
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(request.json().compact().as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("running {}: {e}", program.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.trim();
        return Err(if reason.is_empty() {
            format!("it exited with {}", output.status)
        } else {
            reason.lines().collect::<Vec<_>>().join("; ")
        });
    }
    parse_answer(&String::from_utf8_lossy(&output.stdout))
}

/// The variables of the caller's environment that say how to reach the
/// network: the proxies and the certificate bundles that curl, git and
/// Nix read. An updater talks to the network, and on a machine whose
/// traffic goes through a proxy it reaches nothing without them.
pub const NETWORK: [&str; 12] = [
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "NIX_SSL_CERT_FILE",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
];

/// The environment an updater runs in for a dependency fetched from
/// `url`: the caller's PATH, the host, the credential Nix would use for
/// that host and no other, the ssh agent for an ssh remote, and the
/// variables of `NETWORK` the caller sets. $TOPSIDE_TEST_FORGE_API, which
/// points the release updater at a test forge, is passed on, and then
/// no credential is.
pub fn environment(url: &str) -> Vec<(String, String)> {
    let host = remote::host_of(url);
    let test_forge = std::env::var("TOPSIDE_TEST_FORGE_API").ok();
    let credential = if test_forge.is_some() {
        credentials::Credential::default()
    } else {
        credentials::credential_for(url)
    };
    let path = std::env::var("PATH").ok();
    let sock = std::env::var("SSH_AUTH_SOCK").ok();
    let proxy = credentials::git_proxy_settings();
    let mut env = credentials::environment(
        path.as_deref(),
        host.as_deref(),
        &credential,
        sock.as_deref(),
        &proxy,
    );
    for name in NETWORK {
        if let Ok(value) = std::env::var(name) {
            env.push((name.to_string(), value));
        }
    }
    if let Some(base) = test_forge {
        env.push(("TOPSIDE_TEST_FORGE_API".to_string(), base));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve_against_the_file_then_the_shipped_updaters() {
        let installed = Installed {
            entries: vec![("hydra".to_string(), PathBuf::from("/bin/hydra-updater"))],
            file: "~/.config/topside/updaters".to_string(),
        };
        assert_eq!(installed.resolve("native"), Resolved::Native);
        assert_eq!(
            installed.resolve("hydra"),
            Resolved::Program {
                path: PathBuf::from("/bin/hydra-updater"),
                origin: "installed in ~/.config/topside/updaters".to_string()
            }
        );
        assert_eq!(
            installed.resolve("index"),
            Resolved::Missing {
                hint: "programs.topside.updaters.index = <package>;   in the home-manager configuration, or the same name in ~/.config/topside/updaters".to_string()
            }
        );
    }

    #[test]
    fn the_updaters_file_maps_names_to_absolute_programs() {
        assert_eq!(
            parse_updaters(r#"{ "hydra": "/nix/store/x-hydra/bin/hydra" }"#).unwrap(),
            [(
                "hydra".to_string(),
                PathBuf::from("/nix/store/x-hydra/bin/hydra")
            )]
        );
        assert!(parse_updaters(r#"{ "hydra": "bin/hydra" }"#)
            .unwrap_err()
            .contains("absolute path"));
        assert!(parse_updaters(r#"{ "native": "/bin/x" }"#)
            .unwrap_err()
            .contains("native"));
        assert!(parse_updaters("[]").is_err());
    }

    #[test]
    fn the_request_carries_the_identity_and_the_arguments() {
        let args = vec![("pattern".to_string(), Json::String("^v.*$".to_string()))];
        let request = Request {
            name: "colmena",
            url: "github:z/colmena/v0.4.0",
            reference: Some("v0.4.0"),
            rev: Some("0c9a"),
            hash: None,
            args: &args,
        };
        assert_eq!(
            request.json().compact(),
            r#"{"name":"colmena","identity":{"url":"github:z/colmena/v0.4.0","ref":"v0.4.0","rev":"0c9a","hash":null},"args":{"pattern":"^v.*$"}}"#
        );
    }

    #[test]
    fn answers_need_a_ref_and_a_full_revision() {
        let rev = "6b21000000000000000000000000000000000000";
        assert_eq!(
            parse_answer(&format!(r#"{{ "ref": "v0.5.1", "rev": "{rev}" }}"#)).unwrap(),
            Answer {
                reference: "v0.5.1".to_string(),
                rev: rev.to_string()
            }
        );
        assert!(parse_answer(r#"{ "ref": "v1", "rev": "6b21" }"#)
            .unwrap_err()
            .contains("not a git revision"));
        assert!(parse_answer(r#"{ "rev": "x" }"#).is_err());
        assert!(parse_answer("nope").is_err());
    }
}
