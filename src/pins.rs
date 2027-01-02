// SPDX-License-Identifier: MIT
//
// The pin files, read as data for `dependency upgrade`: a flake's lock, as
// `nix flake metadata --json` reports it under `locks` and as flake.lock
// holds it, and npins' sources.json. The record of the top configuration
// names each dependency and its pin files; these functions read where
// each pin stands in those files. Everything here is pure.

use crate::json::Json;

/// Where a pin stands: the ref it follows, where it names one, the
/// revision it is locked to, and the hash of the tree it is locked to.
/// A `path` or `tarball` flake input can lock a tree with no revision,
/// so its hash alone tells where it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub reference: Option<String>,
    pub rev: Option<String>,
    pub nar_hash: Option<String>,
}

/// A revision in short, as the plan prints it.
pub fn short_rev(rev: &str) -> String {
    let short: String = rev.chars().take(4).collect();
    if short.len() < rev.len() {
        format!("{short}…")
    } else {
        short
    }
}

/// A hash in short, as the plan prints it: the algorithm, and the
/// digest shortened as `short_rev` shortens a revision.
pub fn short_hash(hash: &str) -> String {
    match hash.split_once('-') {
        Some((algorithm, digest)) => format!("{algorithm}-{}", short_rev(digest)),
        None => short_rev(hash),
    }
}

impl Point {
    /// The ref and the revision in short, two spaces apart:
    /// `nixos-unstable  rev 8a1c…`, `rev 71ab…` for a pin without a
    /// ref, `v0.5.0` for a pin without a revision. A pin with no
    /// revision and a hash shows the hash: `narHash sha256-yRFA…`.
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if let Some(reference) = &self.reference {
            parts.push(reference.clone());
        }
        if let Some(rev) = &self.rev {
            parts.push(format!("rev {}", short_rev(rev)));
        } else if let Some(hash) = &self.nar_hash {
            parts.push(format!("narHash {}", short_hash(hash)));
        }
        if parts.is_empty() {
            "(none)".to_string()
        } else {
            parts.join("  ")
        }
    }

    pub fn json(&self) -> Json {
        let text = |v: &Option<String>| match v {
            Some(s) => Json::String(s.clone()),
            None => Json::Null,
        };
        Json::Object(vec![
            ("ref".to_string(), text(&self.reference)),
            ("rev".to_string(), text(&self.rev)),
            ("narHash".to_string(), text(&self.nar_hash)),
        ])
    }
}

// ------------------------------------------------------------- flake lock

/// An input of the root node of a flake lock: the node it lands on,
/// with its `original` and `locked` attrs, or the input path it
/// follows.
#[derive(Clone, Debug, PartialEq)]
pub enum LockInput {
    Node { original: Json, locked: Json },
    Follows(Vec<String>),
}

/// The inputs of the root node of a lock, by name.
pub fn lock_inputs(lock: &Json) -> Vec<(String, LockInput)> {
    let nodes = lock.get("nodes");
    let root_name = lock.get("root").as_str().unwrap_or("root");
    let root = nodes.get(root_name);
    root.get("inputs")
        .members()
        .iter()
        .map(|(name, spec)| {
            let input = match spec {
                Json::Array(path) => LockInput::Follows(
                    path.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect(),
                ),
                node => {
                    let node = nodes.get(&node.text());
                    LockInput::Node {
                        original: node.get("original").clone(),
                        locked: node.get("locked").clone(),
                    }
                }
            };
            (name.clone(), input)
        })
        .collect()
}

/// The input named `name` of a lock.
pub fn lock_input(lock: &Json, name: &str) -> Option<LockInput> {
    lock_inputs(lock)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, input)| input)
}

/// Where a locked flake input stands: the ref its `original` names, and
/// the revision and the `narHash` its `locked` holds.
pub fn flake_point(input: &LockInput) -> Point {
    match input {
        LockInput::Node { original, locked } => Point {
            reference: original.get("ref").as_str().map(str::to_string),
            rev: locked.get("rev").as_str().map(str::to_string),
            nar_hash: locked.get("narHash").as_str().map(str::to_string),
        },
        LockInput::Follows(_) => Point::default(),
    }
}

// ------------------------------------------------------------------ npins

/// The pins of an npins sources.json, by name.
pub fn npins_pins(sources: &Json) -> &[(String, Json)] {
    sources.get("pins").members()
}

/// The pin named `name` of a sources.json.
pub fn npins_pin<'a>(sources: &'a Json, name: &str) -> Option<&'a Json> {
    npins_pins(sources)
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, pin)| pin)
}

/// Where an npins pin stands: the release version, branch or channel
/// it follows, its revision, and its hash, which npins names `hash`.
pub fn npins_point(pin: &Json) -> Point {
    let reference = ["version", "branch", "name"]
        .iter()
        .find_map(|key| pin.get(key).as_str())
        .map(str::to_string);
    Point {
        reference,
        rev: pin.get("revision").as_str().map(str::to_string),
        nar_hash: pin.get("hash").as_str().map(str::to_string),
    }
}

/// Whether `npins update` leaves the pin alone.
pub fn npins_frozen(pin: &Json) -> bool {
    pin.get("frozen").as_bool() == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    const LOCK: &str = r#"{
      "nodes": {
        "nixpkgs": {
          "locked": { "rev": "8a1c000000000000000000000000000000000000", "type": "github" },
          "original": { "owner": "NixOS", "ref": "nixos-unstable", "repo": "nixpkgs", "type": "github" }
        },
        "hw": {
          "locked": { "rev": "71ab000000000000000000000000000000000000", "type": "github" },
          "original": { "owner": "o", "repo": "hw", "type": "github" }
        },
        "root": { "inputs": { "nixpkgs": "nixpkgs", "my-hardware": "hw", "lib": [ "nixpkgs" ] } }
      },
      "root": "root",
      "version": 7
    }"#;

    #[test]
    fn a_lock_names_each_input_with_its_node_or_what_it_follows() {
        let lock = json::parse(LOCK).unwrap();
        let inputs = lock_inputs(&lock);
        let names: Vec<&str> = inputs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["nixpkgs", "my-hardware", "lib"]);
        assert_eq!(
            lock_input(&lock, "lib"),
            Some(LockInput::Follows(vec!["nixpkgs".to_string()]))
        );
        assert_eq!(
            flake_point(&lock_input(&lock, "nixpkgs").unwrap()).text(),
            "nixos-unstable  rev 8a1c…"
        );
        assert_eq!(
            flake_point(&lock_input(&lock, "my-hardware").unwrap()).text(),
            "rev 71ab…"
        );
        assert!(lock_input(&lock, "nope").is_none());
    }

    #[test]
    fn npins_pins_stand_at_a_version_branch_or_channel() {
        let sources = json::parse(
            r#"{ "pins": {
              "caisson": { "type": "GitRelease", "version": "v0.4.1", "revision": "c3e7000000000000000000000000000000000000" },
              "nixpkgs": { "type": "Git", "branch": "nixos-unstable", "revision": "8a1c000000000000000000000000000000000000", "frozen": true },
              "channel": { "type": "Channel", "name": "nixos-25.05" }
            }, "version": 8 }"#,
        )
        .unwrap();
        let caisson = npins_pin(&sources, "caisson").unwrap();
        assert_eq!(npins_point(caisson).text(), "v0.4.1  rev c3e7…");
        assert!(!npins_frozen(caisson));
        let nixpkgs = npins_pin(&sources, "nixpkgs").unwrap();
        assert_eq!(npins_point(nixpkgs).text(), "nixos-unstable  rev 8a1c…");
        assert!(npins_frozen(nixpkgs));
        assert_eq!(
            npins_point(npins_pin(&sources, "channel").unwrap()).text(),
            "nixos-25.05"
        );
    }

    #[test]
    fn a_path_input_stands_at_its_nar_hash() {
        let lock = json::parse(
            r#"{
              "nodes": {
                "local": {
                  "locked": { "lastModified": 1, "narHash": "sha256-yRFAScH0000000000000000000000000000000000=", "path": "/w/local", "type": "path" },
                  "original": { "path": "/w/local", "type": "path" }
                },
                "root": { "inputs": { "local": "local" } }
              },
              "root": "root",
              "version": 7
            }"#,
        )
        .unwrap();
        let point = flake_point(&lock_input(&lock, "local").unwrap());
        assert_eq!(point.rev, None);
        assert_eq!(point.text(), "narHash sha256-yRFA…");
        assert_eq!(
            point.json().get("narHash").as_str(),
            Some("sha256-yRFAScH0000000000000000000000000000000000=")
        );
    }

    #[test]
    fn short_revisions_keep_four_characters() {
        assert_eq!(short_rev("8a1c2b3d"), "8a1c…");
        assert_eq!(short_rev("8a1"), "8a1");
    }
}
