// SPDX-License-Identifier: MIT
//
// The `release` updater topside ships picks the newest release of the
// forge repository of the dependency that is not a preview. It reads the
// releases API of GitHub and GitLab, newest first, and the tags of a
// SourceHut repository, which has no releases API, greatest first in
// `builtins.compareVersions` order. A release is a preview when the
// forge flags it as a prerelease, a draft, or an upcoming release, or
// when its tag, in lower case, matches the preview pattern.
//
// Its arguments, each a string interpreted in a fixed way, are those of
// the release tracking of npins, with the meanings npins gives them:
//
//   prefix          a tag must start with it (npins --release-prefix)
//   upperBound      the version, the tag after the prefix and a leading
//                   `v`, must be lower than it in compareVersions order
//                   (npins --upper-bound)
//   previewPattern  replaces the default preview pattern, a regular
//                   expression as `builtins.match` reads it
//
// The host comes from the url of the dependency, and the credential from
// $TOPSIDE_PASSWORD, which topside sets to the token Nix would use for
// that host. $TOPSIDE_TEST_FORGE_API replaces the API base, for tests.

#[allow(dead_code)]
#[path = "../json.rs"]
mod json;
#[allow(dead_code)]
#[path = "../nix.rs"]
mod nix;
#[allow(dead_code)]
#[path = "../remote.rs"]
mod remote;
#[allow(dead_code)]
#[path = "../updater_kit.rs"]
mod updater_kit;

use json::Json;
use remote::Forge;
use std::process::{Command, ExitCode};
use updater_kit::Request;

/// The tags that name a preview, unless the previewPattern argument
/// replaces it: rc, alpha, beta, pre, dev, or nightly, standing apart
/// from other letters, in the tag in lower case.
const PREVIEW_PATTERN: &str = "(.*[^a-z])?(rc|alpha|beta|pre|dev|nightly)([^a-z].*)?";

/// The entries a forge lists per page, the most its API gives.
const PAGE_SIZE: usize = 100;

/// A release as the forge lists it.
#[derive(Clone, Debug, PartialEq)]
struct Release {
    tag: String,
    /// Whether the forge marks it as a prerelease, draft, or upcoming
    /// release.
    flagged: bool,
    /// The commit, when the listing of the forge names it.
    commit: Option<String>,
}

struct Selection<'a> {
    prefix: &'a str,
    upper_bound: Option<&'a str>,
    preview_pattern: &'a str,
    /// Greatest version first rather than the order of the forge.
    by_version: bool,
}

/// The Nix expression that picks the tag of the first release that
/// `selection` keeps, or null.
fn selection_expr(releases: &[Release], selection: &Selection) -> String {
    let entries: Vec<String> = releases
        .iter()
        .map(|r| {
            format!(
                "{{ tag = {}; lower = {}; flagged = {}; }}",
                nix::escape_string(&r.tag),
                nix::escape_string(&r.tag.to_lowercase()),
                r.flagged
            )
        })
        .collect();
    format!(
        "let
  releases = [ {} ];
  prefix = {};
  upperBound = {};
  previewPattern = {};
  byVersion = {};
  hasPrefix = t: builtins.substring 0 (builtins.stringLength prefix) t == prefix;
  version = t:
    let
      rest = builtins.substring (builtins.stringLength prefix) (-1) t;
    in
    if builtins.match \"[vV][0-9].*\" rest != null then builtins.substring 1 (-1) rest else rest;
  keep = r:
    hasPrefix r.tag
    && !r.flagged
    && builtins.match previewPattern r.lower == null
    && (upperBound == null || builtins.compareVersions (version r.tag) upperBound < 0);
  kept = builtins.filter keep releases;
  ordered =
    if byVersion then
      builtins.sort (a: b: builtins.compareVersions (version a.tag) (version b.tag) > 0) kept
    else
      kept;
in
if ordered == [ ] then null else (builtins.head ordered).tag
",
        entries.join(" "),
        nix::escape_string(selection.prefix),
        selection
            .upper_bound
            .map(nix::escape_string)
            .unwrap_or_else(|| "null".to_string()),
        nix::escape_string(selection.preview_pattern),
        selection.by_version
    )
}

/// The API base of a forge, or the base $TOPSIDE_TEST_FORGE_API names.
fn api_base(forge: &Forge) -> String {
    if let Ok(base) = std::env::var("TOPSIDE_TEST_FORGE_API") {
        if !base.is_empty() {
            return base.trim_end_matches('/').to_string();
        }
    }
    match forge {
        Forge::GitHub { host, .. } if host == "github.com" => "https://api.github.com".to_string(),
        Forge::GitHub { host, .. } => format!("https://{host}/api/v3"),
        Forge::GitLab { host, .. } => format!("https://{host}/api/v4"),
        Forge::SourceHut { host, .. } => format!("https://{host}/api"),
    }
}

/// The header that carries the token of $TOPSIDE_PASSWORD to the
/// API of the forge, as Nix sends an `access-tokens` entry: a GitHub token
/// as a bearer token, and a GitLab token prefixed `PAT:` (or bare) as a
/// private token and `OAuth2:` as a bearer token.
fn auth_header(forge: &Forge, token: &str) -> String {
    match forge {
        Forge::GitLab { .. } => match token.split_once(':') {
            Some(("OAuth2", t)) => format!("Authorization: Bearer {t}"),
            Some(("PAT", t)) => format!("PRIVATE-TOKEN: {t}"),
            _ => format!("PRIVATE-TOKEN: {token}"),
        },
        _ => format!("Authorization: Bearer {token}"),
    }
}

/// A string as a curl config value.
fn curl_quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// GET `url` with curl. The headers, the token among them, go to curl
/// on its standard input as a config, so no token is on a command line.
fn get(forge: &Forge, url: &str, accept: &str) -> Result<String, String> {
    let mut config = format!(
        "url = {}\nheader = {}\n",
        curl_quoted(url),
        curl_quoted(&format!("Accept: {accept}"))
    );
    if let Ok(token) = std::env::var("TOPSIDE_PASSWORD") {
        if !token.is_empty() && std::env::var("TOPSIDE_TEST_FORGE_API").is_err() {
            config.push_str(&format!(
                "header = {}\n",
                curl_quoted(&auth_header(forge, &token))
            ));
        }
    }
    let mut command = Command::new("curl");
    command.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--config",
        "-",
    ]);
    updater_kit::output(command, &format!("curl {url}"), Some(&config))
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The releases on a page of the GitHub API.
fn github_releases(page: &Json) -> Vec<Release> {
    page.as_array()
        .iter()
        .map(|r| Release {
            tag: r.get("tag_name").text(),
            flagged: r.get("prerelease").as_bool() == Some(true)
                || r.get("draft").as_bool() == Some(true),
            commit: None,
        })
        .collect()
}

/// The releases on a page of the GitLab API.
fn gitlab_releases(page: &Json) -> Vec<Release> {
    page.as_array()
        .iter()
        .map(|r| Release {
            tag: r.get("tag_name").text(),
            flagged: r.get("upcoming_release").as_bool() == Some(true),
            commit: r.get("commit").get("id").as_str().map(str::to_string),
        })
        .collect()
}

fn choose(request: &Request) -> Result<(String, String), String> {
    request.check_args("release", &["prefix", "upperBound", "previewPattern"])?;
    let prefix = request.string_arg("prefix")?.unwrap_or_default();
    let upper_bound = request.string_arg("upperBound")?;
    let preview_pattern = request
        .string_arg("previewPattern")?
        .unwrap_or_else(|| PREVIEW_PATTERN.to_string());
    let forge = remote::forge_of(&request.url).ok_or_else(|| {
        format!(
            "release reads the releases of a github:, gitlab:, or sourcehut: repository, and the dependency {} is fetched from {}",
            request.name, request.url
        )
    })?;
    let mut selection = Selection {
        prefix: &prefix,
        upper_bound: upper_bound.as_deref(),
        preview_pattern: &preview_pattern,
        by_version: false,
    };
    let base = api_base(&forge);
    let pick = |releases: &[Release], selection: &Selection| -> Result<Option<String>, String> {
        let chosen = updater_kit::nix_value(&selection_expr(releases, selection))?;
        Ok(chosen.as_str().map(str::to_string))
    };
    match &forge {
        Forge::GitHub { owner, repo, .. } => {
            let repo_url = format!(
                "{base}/repos/{}/{}",
                percent_encode(owner),
                percent_encode(repo)
            );
            for page in 1.. {
                let text = get(
                    &forge,
                    &format!("{repo_url}/releases?per_page={PAGE_SIZE}&page={page}"),
                    "application/vnd.github+json",
                )?;
                let data =
                    json::parse(&text).map_err(|e| format!("the releases API printed {e}"))?;
                let releases = github_releases(&data);
                if let Some(tag) = pick(&releases, &selection)? {
                    let sha = get(
                        &forge,
                        &format!("{repo_url}/commits/{}", percent_encode(&tag)),
                        "application/vnd.github.sha",
                    )?;
                    return Ok((tag, sha.trim().to_string()));
                }
                if releases.len() < PAGE_SIZE {
                    break;
                }
            }
        }
        Forge::GitLab { path, .. } => {
            let project_url = format!("{base}/projects/{}", percent_encode(path));
            for page in 1.. {
                let text = get(
                    &forge,
                    &format!("{project_url}/releases?per_page={PAGE_SIZE}&page={page}"),
                    "application/json",
                )?;
                let data =
                    json::parse(&text).map_err(|e| format!("the releases API printed {e}"))?;
                let releases = gitlab_releases(&data);
                if let Some(tag) = pick(&releases, &selection)? {
                    let commit = releases
                        .iter()
                        .find(|r| r.tag == tag)
                        .and_then(|r| r.commit.clone())
                        .ok_or_else(|| format!("the release {tag} names no commit"))?;
                    return Ok((tag, commit));
                }
                if releases.len() < PAGE_SIZE {
                    break;
                }
            }
        }
        Forge::SourceHut { .. } => {
            let tags = updater_kit::remote_tags(&forge.remote())?;
            let releases: Vec<Release> = tags
                .iter()
                .map(|(tag, rev)| Release {
                    tag: tag.clone(),
                    flagged: false,
                    commit: Some(rev.clone()),
                })
                .collect();
            selection.by_version = true;
            if let Some(tag) = pick(&releases, &selection)? {
                let rev = releases
                    .iter()
                    .find(|r| r.tag == tag)
                    .and_then(|r| r.commit.clone())
                    .unwrap_or_default();
                return Ok((tag, rev));
            }
        }
    }
    Err(format!(
        "{} has no release that is not a preview{}{}",
        forge.remote(),
        if prefix.is_empty() {
            String::new()
        } else {
            format!(", whose tag starts with {}", nix::display_string(&prefix))
        },
        match &upper_bound {
            Some(bound) => format!(", below {bound}"),
            None => String::new(),
        }
    ))
}

fn main() -> ExitCode {
    updater_kit::main_with("release", choose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forges_list_releases_with_their_preview_flags() {
        let page = json::parse(
            r#"[ { "tag_name": "v0.5.0-rc1", "prerelease": true, "draft": false },
                 { "tag_name": "v0.4.1", "prerelease": false, "draft": false } ]"#,
        )
        .unwrap();
        let releases = github_releases(&page);
        assert!(releases[0].flagged);
        assert_eq!(releases[1].tag, "v0.4.1");
        let page = json::parse(
            r#"[ { "tag_name": "v2", "upcoming_release": false, "commit": { "id": "abc" } } ]"#,
        )
        .unwrap();
        assert_eq!(gitlab_releases(&page)[0].commit.as_deref(), Some("abc"));
    }

    #[test]
    fn the_selection_keeps_the_prefix_the_bound_and_no_previews() {
        let releases = [Release {
            tag: "v1.0".to_string(),
            flagged: false,
            commit: None,
        }];
        let text = selection_expr(
            &releases,
            &Selection {
                prefix: "release/",
                upper_bound: Some("2"),
                preview_pattern: PREVIEW_PATTERN,
                by_version: false,
            },
        );
        assert!(text.contains("{ tag = \"v1.0\"; lower = \"v1.0\"; flagged = false; }"));
        assert!(text.contains("prefix = \"release/\";"));
        assert!(text.contains("upperBound = \"2\";"));
    }

    #[test]
    fn tokens_go_in_the_header_the_forge_reads() {
        let github = Forge::GitHub {
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
        };
        let gitlab = Forge::GitLab {
            host: "gitlab.com".into(),
            path: "o/r".into(),
        };
        assert_eq!(auth_header(&github, "t"), "Authorization: Bearer t");
        assert_eq!(auth_header(&gitlab, "PAT:t"), "PRIVATE-TOKEN: t");
        assert_eq!(auth_header(&gitlab, "OAuth2:t"), "Authorization: Bearer t");
        assert_eq!(api_base(&gitlab), "https://gitlab.com/api/v4");
    }

    #[test]
    fn names_are_percent_encoded_in_api_paths() {
        assert_eq!(percent_encode("group/proj"), "group%2Fproj");
        assert_eq!(percent_encode("v1.0"), "v1.0");
    }
}
