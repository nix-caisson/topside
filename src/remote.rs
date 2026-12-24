// SPDX-License-Identifier: MIT
//
// Where a dependency is fetched from, read from the url its pin files
// write: the forge and repository of a `github:`, `gitlab:` or
// `sourcehut:` flake url, the git remote that `git ls-remote` reaches,
// and the host, which picks the credential an updater receives. The
// urls are those of flake inputs (`github:o/r/v1?host=…`,
// `git+https://…?ref=…`) and of npins pins (`https://github.com/o/r.git`).
// Pure.

/// A repository of a git forge with a releases API.
#[derive(Clone, Debug, PartialEq)]
pub enum Forge {
    GitHub {
        host: String,
        owner: String,
        repo: String,
    },
    GitLab {
        host: String,
        /// The project path, `owner/repo` or deeper, unescaped.
        path: String,
    },
    SourceHut {
        host: String,
        owner: String,
        repo: String,
    },
}

/// The url without its query, and the value of `key` in the query.
fn split_query(url: &str) -> (&str, Vec<(String, String)>) {
    match url.split_once('?') {
        Some((base, query)) => (
            base,
            query
                .split('&')
                .filter_map(|pair| {
                    let (k, v) = pair.split_once('=')?;
                    Some((k.to_string(), percent_decode(v)))
                })
                .collect(),
        ),
        None => (url, Vec::new()),
    }
}

fn query_value(query: &[(String, String)], key: &str) -> Option<String> {
    query.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

/// `%2F` and its kin decoded, as Nix decodes a flake url.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The forge repository of a flake url of a forge scheme.
pub fn forge_of(url: &str) -> Option<Forge> {
    let (scheme, rest) = url.split_once(':')?;
    let (path, query) = split_query(rest);
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() < 2 {
        return None;
    }
    let host = query_value(&query, "host");
    match scheme {
        "github" => Some(Forge::GitHub {
            host: host.unwrap_or_else(|| "github.com".to_string()),
            owner: percent_decode(segments[0]),
            repo: percent_decode(segments[1]),
        }),
        "gitlab" => Some(Forge::GitLab {
            host: host.unwrap_or_else(|| "gitlab.com".to_string()),
            path: format!(
                "{}/{}",
                percent_decode(segments[0]),
                percent_decode(segments[1])
            ),
        }),
        "sourcehut" => Some(Forge::SourceHut {
            host: host.unwrap_or_else(|| "git.sr.ht".to_string()),
            owner: percent_decode(segments[0]),
            repo: percent_decode(segments[1]),
        }),
        _ => None,
    }
}

impl Forge {
    pub fn host(&self) -> &str {
        match self {
            Forge::GitHub { host, .. }
            | Forge::GitLab { host, .. }
            | Forge::SourceHut { host, .. } => host,
        }
    }

    /// The https remote of the repository.
    pub fn remote(&self) -> String {
        match self {
            Forge::GitHub { host, owner, repo } => format!("https://{host}/{owner}/{repo}.git"),
            Forge::GitLab { host, path } => format!("https://{host}/{path}.git"),
            Forge::SourceHut { host, owner, repo } => {
                let owner = if owner.starts_with('~') {
                    owner.clone()
                } else {
                    format!("~{owner}")
                };
                format!("https://{host}/{owner}/{repo}")
            }
        }
    }
}

/// The git remote a url names: the https remote of the forge for a forge
/// scheme, the url without `git+` and its query for a `git+` url, and a
/// plain git url as written. None for a url that names no repository.
pub fn git_remote(url: &str) -> Option<String> {
    if let Some(forge) = forge_of(url) {
        return Some(forge.remote());
    }
    if let Some(rest) = url.strip_prefix("git+") {
        let (base, _) = split_query(rest);
        return Some(base.to_string());
    }
    let plain = ["https://", "http://", "ssh://", "file://", "git://"]
        .iter()
        .any(|p| url.starts_with(p));
    if plain || url.contains('@') && url.contains(':') {
        return Some(url.to_string());
    }
    None
}

/// The host a url reaches: the forge host, or the host of the remote or
/// tarball url. None for a file url.
pub fn host_of(url: &str) -> Option<String> {
    if let Some(forge) = forge_of(url) {
        return Some(forge.host().to_string());
    }
    let url = url.strip_prefix("git+").unwrap_or(url);
    let after = match url.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest,
        None => url.split_once('@').map(|(_, rest)| rest)?,
    };
    let authority = after.split(['/', '?']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = authority.split(':').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_urls_name_their_repository() {
        assert_eq!(
            forge_of("github:zhaofengli/colmena/v0.4.0"),
            Some(Forge::GitHub {
                host: "github.com".into(),
                owner: "zhaofengli".into(),
                repo: "colmena".into()
            })
        );
        assert_eq!(
            forge_of("github:o/r?host=git.example.org&dir=sub")
                .unwrap()
                .remote(),
            "https://git.example.org/o/r.git"
        );
        assert_eq!(
            forge_of("gitlab:group%2Fsub/proj/v1").unwrap(),
            Forge::GitLab {
                host: "gitlab.com".into(),
                path: "group/sub/proj".into()
            }
        );
        assert_eq!(
            forge_of("sourcehut:~alice/tool").unwrap().remote(),
            "https://git.sr.ht/~alice/tool"
        );
        assert_eq!(forge_of("git+https://example.org/r"), None);
        assert_eq!(forge_of("github:o"), None);
    }

    #[test]
    fn git_remotes_drop_the_scheme_prefix_and_the_query() {
        assert_eq!(
            git_remote("git+https://example.org/r.git?ref=v1&rev=abc").as_deref(),
            Some("https://example.org/r.git")
        );
        assert_eq!(
            git_remote("git+file:///tmp/alpha?ref=v1.0.0").as_deref(),
            Some("file:///tmp/alpha")
        );
        assert_eq!(
            git_remote("https://github.com/NixOS/nixpkgs.git").as_deref(),
            Some("https://github.com/NixOS/nixpkgs.git")
        );
        assert_eq!(
            git_remote("github:NixOS/nixpkgs/nixos-unstable").as_deref(),
            Some("https://github.com/NixOS/nixpkgs.git")
        );
        assert_eq!(git_remote("path:/x"), None);
    }

    #[test]
    fn hosts_come_from_the_forge_or_the_authority() {
        assert_eq!(host_of("github:o/r").as_deref(), Some("github.com"));
        assert_eq!(
            host_of("git+ssh://git@git.example.org:2222/r.git").as_deref(),
            Some("git.example.org")
        );
        assert_eq!(
            host_of("git+https://user@example.org/r?ref=x").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            host_of("https://example.org/a.tar.gz").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            host_of("git@example.org:r.git").as_deref(),
            Some("example.org")
        );
        assert_eq!(host_of("git+file:///tmp/alpha"), None);
    }

    #[test]
    fn percent_escapes_decode() {
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
