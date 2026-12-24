// SPDX-License-Identifier: MIT
//
// The credential an updater receives: the credential Nix would use to
// fetch the dependency, for its host alone. topside keeps no
// credentials; it reads them where Nix and git read them, when the
// updater runs.
//
//   github:, gitlab:, sourcehut:   the entry for the host in the
//                                  `access-tokens` setting of Nix
//   https tarball                  the entry for the host in the file
//                                  the `netrc-file` setting names
//   git+https, https git remote    what the git credential helper returns
//                                  for the host
//   git+ssh, ssh git remote        the ssh agent
//
// The settings are read as `nix config show` reports them, so a token
// declared for Nix is used by the lock and the updater alike.

use crate::remote;
use std::io::Write;
use std::process::{Command, Stdio};

/// A credential for a host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credential {
    pub username: Option<String>,
    pub password: Option<String>,
    /// Pass the socket of the ssh agent.
    pub ssh_agent: bool,
}

/// The token for `host` in the value of the `access-tokens` setting,
/// `host=token` pairs separated by spaces.
pub fn access_token(setting: &str, host: &str) -> Option<String> {
    setting.split_whitespace().find_map(|pair| {
        let (h, token) = pair.split_once('=')?;
        (h == host).then(|| token.to_string())
    })
}

/// The login and password of a netrc file for `host`: those of its
/// `machine <host>` entry, or else those of its `default` entry.
pub fn netrc_entry(text: &str, host: &str) -> Option<(Option<String>, Option<String>)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut found = None;
    let mut default = None;
    let mut i = 0;
    while i < words.len() {
        let entry_host = match words[i] {
            "machine" => {
                i += 2;
                Some(words.get(i - 1).copied().unwrap_or(""))
            }
            "default" => {
                i += 1;
                None
            }
            _ => {
                i += 1;
                continue;
            }
        };
        let mut login = None;
        let mut password = None;
        while i < words.len() && words[i] != "machine" && words[i] != "default" {
            match words[i] {
                "login" => login = words.get(i + 1).map(|s| s.to_string()),
                "password" => password = words.get(i + 1).map(|s| s.to_string()),
                _ => {}
            }
            i += 2;
        }
        match entry_host {
            Some(h) if h == host && found.is_none() => found = Some((login, password)),
            None if default.is_none() => default = Some((login, password)),
            _ => {}
        }
    }
    found.or(default)
}

/// A setting as `nix config show <name>` prints it, empty when Nix
/// fails.
fn nix_setting(name: &str) -> String {
    let mut command = crate::eval::nix_command();
    command.args(["config", "show", name]);
    command
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// What the git credential helper returns for `https://<host>`, asked
/// without a prompt.
fn git_credential(host: &str) -> Option<(String, String)> {
    let mut child = Command::new("git")
        .args(["credential", "fill"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("protocol=https\nhost={host}\n\n").as_bytes());
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .map(str::to_string)
    };
    Some((field("username")?, field("password")?))
}

/// The username a forge token goes with when git uses https.
fn forge_username(url: &str) -> &'static str {
    if url.starts_with("gitlab:") {
        "oauth2"
    } else {
        "x-access-token"
    }
}

/// The credential Nix would use to fetch a dependency from `url`.
pub fn credential_for(url: &str) -> Credential {
    let Some(host) = remote::host_of(url) else {
        return Credential::default();
    };
    if remote::forge_of(url).is_some() {
        return match access_token(&nix_setting("access-tokens"), &host) {
            Some(token) => Credential {
                username: Some(forge_username(url).to_string()),
                password: Some(token),
                ssh_agent: false,
            },
            None => Credential::default(),
        };
    }
    let plain = url.strip_prefix("git+").unwrap_or(url);
    if plain.starts_with("ssh://") || !plain.contains("://") {
        return Credential {
            ssh_agent: true,
            ..Credential::default()
        };
    }
    let git = url.starts_with("git+") || plain.ends_with(".git");
    if git {
        return match git_credential(&host) {
            Some((username, password)) => Credential {
                username: Some(username),
                password: Some(password),
                ssh_agent: false,
            },
            None => Credential::default(),
        };
    }
    let netrc = nix_setting("netrc-file");
    match std::fs::read_to_string(&netrc)
        .ok()
        .and_then(|text| netrc_entry(&text, &host))
    {
        Some((username, password)) => Credential {
            username,
            password,
            ssh_agent: false,
        },
        None => Credential::default(),
    }
}

/// The git settings that give `git` the credential of
/// `TOPSIDE_USERNAME` and `TOPSIDE_PASSWORD` for `host` alone: the
/// helpers of any other configuration are reset, and a helper for
/// `https://<host>` prints the pair.
pub fn credential_settings(host: &str) -> Vec<(String, String)> {
    let helper = "!f() { test \"$1\" = get && printf 'username=%s\\npassword=%s\\n' \"$TOPSIDE_USERNAME\" \"$TOPSIDE_PASSWORD\"; }; f";
    vec![
        ("credential.helper".to_string(), String::new()),
        (
            format!("credential.https://{host}.helper"),
            helper.to_string(),
        ),
    ]
}

/// Whether a git setting says how to reach a proxy: `http.proxy`,
/// `http.proxyAuthMethod`, or either of them for a url,
/// `http.<url>.proxy`.
pub fn is_proxy_setting(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.starts_with("http.") && (key.ends_with(".proxy") || key.ends_with(".proxyauthmethod"))
}

/// The proxy settings in the output of `git config --null
/// --get-regexp`: entries of a key, a newline and a value, each ended
/// by a NUL.
pub fn proxy_settings(output: &str) -> Vec<(String, String)> {
    output
        .split('\0')
        .filter_map(|entry| {
            let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
            is_proxy_setting(key).then(|| (key.to_string(), value.to_string()))
        })
        .collect()
}

/// The proxy settings git applies for the caller, read with `git
/// config` in the caller's environment.
pub fn git_proxy_settings() -> Vec<(String, String)> {
    let output = Command::new("git")
        .args(["config", "--null", "--get-regexp", "^http\\..*proxy"])
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(o) if o.status.success() => proxy_settings(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// Git settings as the environment variables `GIT_CONFIG_COUNT`,
/// `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>`.
pub fn git_config(settings: &[(String, String)]) -> Vec<(String, String)> {
    if settings.is_empty() {
        return Vec::new();
    }
    let mut env = vec![("GIT_CONFIG_COUNT".to_string(), settings.len().to_string())];
    for (i, (key, value)) in settings.iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{i}"), key.clone()));
        env.push((format!("GIT_CONFIG_VALUE_{i}"), value.clone()));
    }
    env
}

/// The environment of an updater given the host of its dependency, the
/// credential for that host, and the proxy settings of git.
pub fn environment(
    path: Option<&str>,
    host: Option<&str>,
    credential: &Credential,
    ssh_auth_sock: Option<&str>,
    proxy: &[(String, String)],
) -> Vec<(String, String)> {
    let mut env = Vec::new();
    if let Some(path) = path {
        env.push(("PATH".to_string(), path.to_string()));
    }
    env.push(("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()));
    env.push(("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()));
    let mut settings = proxy.to_vec();
    if let Some(host) = host {
        env.push(("TOPSIDE_HOST".to_string(), host.to_string()));
        if let Some(password) = &credential.password {
            if let Some(username) = &credential.username {
                env.push(("TOPSIDE_USERNAME".to_string(), username.clone()));
            }
            env.push(("TOPSIDE_PASSWORD".to_string(), password.clone()));
            settings.extend(credential_settings(host));
        }
    }
    env.extend(git_config(&settings));
    if credential.ssh_agent {
        if let Some(sock) = ssh_auth_sock {
            env.push(("SSH_AUTH_SOCK".to_string(), sock.to_string()));
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_tokens_are_read_by_host() {
        let setting = "github.com=ghp_a gitlab.com=PAT:glpat-b";
        assert_eq!(
            access_token(setting, "github.com").as_deref(),
            Some("ghp_a")
        );
        assert_eq!(
            access_token(setting, "gitlab.com").as_deref(),
            Some("PAT:glpat-b")
        );
        assert_eq!(access_token(setting, "example.org"), None);
    }

    #[test]
    fn the_proxy_settings_of_git_are_kept_and_nothing_else() {
        let output = "http.proxy\nhttp://proxy:3128\0http.proxyauthmethod\nbasic\0http.https://example.org.proxy\nhttp://other:8080\0http.sslverify\nfalse\0credential.helper\nstore\0";
        assert_eq!(
            proxy_settings(output),
            [
                ("http.proxy".to_string(), "http://proxy:3128".to_string()),
                ("http.proxyauthmethod".to_string(), "basic".to_string()),
                (
                    "http.https://example.org.proxy".to_string(),
                    "http://other:8080".to_string()
                ),
            ]
        );
        assert!(!is_proxy_setting("credential.http://proxy.helper"));
    }

    #[test]
    fn netrc_entries_are_read_by_machine_then_default() {
        let text = "machine a.org login alice password one\nmachine b.org\n  login bob\n  password two\ndefault login anon password three\n";
        assert_eq!(
            netrc_entry(text, "b.org"),
            Some((Some("bob".into()), Some("two".into())))
        );
        assert_eq!(
            netrc_entry(text, "c.org"),
            Some((Some("anon".into()), Some("three".into())))
        );
        assert_eq!(
            netrc_entry("machine a.org login x password y", "c.org"),
            None
        );
    }

    #[test]
    fn the_environment_holds_the_credential_for_the_host_alone() {
        let credential = Credential {
            username: Some("x-access-token".into()),
            password: Some("t".into()),
            ssh_agent: false,
        };
        let proxy = vec![("http.proxyauthmethod".to_string(), "basic".to_string())];
        let env = environment(
            Some("/bin"),
            Some("github.com"),
            &credential,
            Some("/run/agent"),
            &proxy,
        );
        let get = |k: &str| {
            env.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("PATH"), Some("/bin"));
        assert_eq!(get("TOPSIDE_HOST"), Some("github.com"));
        assert_eq!(get("TOPSIDE_PASSWORD"), Some("t"));
        assert_eq!(get("GIT_CONFIG_COUNT"), Some("3"));
        assert_eq!(get("GIT_CONFIG_KEY_0"), Some("http.proxyauthmethod"));
        assert_eq!(get("GIT_CONFIG_VALUE_0"), Some("basic"));
        assert_eq!(get("GIT_CONFIG_KEY_1"), Some("credential.helper"));
        assert_eq!(get("GIT_CONFIG_VALUE_1"), Some(""));
        assert_eq!(
            get("GIT_CONFIG_KEY_2"),
            Some("credential.https://github.com.helper")
        );
        assert_eq!(get("SSH_AUTH_SOCK"), None);
        let ssh = Credential {
            ssh_agent: true,
            ..Credential::default()
        };
        let env = environment(
            Some("/bin"),
            Some("example.org"),
            &ssh,
            Some("/run/agent"),
            &[],
        );
        assert!(!env.iter().any(|(k, _)| k == "GIT_CONFIG_COUNT"));
        assert!(env.contains(&("SSH_AUTH_SOCK".to_string(), "/run/agent".to_string())));
        assert!(!env.iter().any(|(k, _)| k == "TOPSIDE_PASSWORD"));
    }
}
