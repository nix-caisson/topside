// SPDX-License-Identifier: MIT
//
// The `tag` updater topside ships picks the greatest tag of the git
// remote of the dependency whose name matches the `pattern` argument. The pattern is
// a regular expression as `builtins.match` reads it, matched against
// the whole name, and greatest is `builtins.compareVersions` order, so
// what a pattern selects is what Nix calls the newest. It runs `git
// ls-remote --tags` against the remote the url of the dependency names and
// talks to nothing else; the answer is the tag and the commit it names.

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

use std::process::ExitCode;
use updater_kit::Request;

/// The Nix expression that picks the greatest of `tags` matching
/// `pattern`, or null.
fn selection(tags: &[String], pattern: &str) -> String {
    format!(
        "let\n  tags = {};\n  matching = builtins.filter (t: builtins.match {} t != null) tags;\nin\nbuiltins.foldl' (a: b: if a == null || builtins.compareVersions b a > 0 then b else a) null matching\n",
        updater_kit::nix_strings(tags),
        nix::escape_string(pattern)
    )
}

fn choose(request: &Request) -> Result<(String, String), String> {
    request.check_args("tag", &["pattern"])?;
    let pattern = request
        .string_arg("pattern")?
        .ok_or("tag takes the argument pattern, the regular expression a tag name must match")?;
    let remote = remote::git_remote(&request.url).ok_or_else(|| {
        format!(
            "the dependency {} is fetched from {}, which names no git repository",
            request.name, request.url
        )
    })?;
    let tags = updater_kit::remote_tags(&remote)?;
    let names: Vec<String> = tags.iter().map(|(t, _)| t.clone()).collect();
    let chosen = updater_kit::nix_value(&selection(&names, &pattern))?;
    let Some(tag) = chosen.as_str() else {
        return Err(format!(
            "no tag of {remote} matches the pattern {}",
            nix::display_string(&pattern)
        ));
    };
    let rev = tags
        .iter()
        .find(|(t, _)| t == tag)
        .map(|(_, rev)| rev.clone())
        .unwrap_or_default();
    Ok((tag.to_string(), rev))
}

fn main() -> ExitCode {
    updater_kit::main_with("tag", choose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selection_is_nix_that_matches_and_compares_versions() {
        let text = selection(&["v1.0".to_string(), "v1.10".to_string()], "^v[0-9.]+$");
        assert!(text.contains("tags = [ \"v1.0\" \"v1.10\" ];"));
        assert!(text.contains("builtins.match \"^v[0-9.]+\\$\" t"));
        assert!(text.contains("builtins.compareVersions b a > 0"));
    }
}
