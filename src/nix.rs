// SPDX-License-Identifier: MIT
//
// Nix syntax: names quoted the way `lib.strings.escapeNixIdentifier` of
// nixpkgs quotes them, strings the way `escapeNixString` writes them, attribute
// paths parsed and printed, and plain data written as a Nix expression.

use crate::json::Json;

const KEYWORDS: [&str; 10] = [
    "assert", "else", "if", "in", "inherit", "let", "or", "rec", "then", "with",
];

/// Whether `s` is a Nix identifier, by the rule of the Nix lexer that
/// `escapeNixIdentifier` applies: `[a-zA-Z_][a-zA-Z0-9_'-]*` and no keyword.
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let first_ok = matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_');
    first_ok
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '\'' | '-'))
        && !KEYWORDS.contains(&s)
}

/// A string as a Nix string literal: `escapeNixString`, which is
/// `toJSON` with every `$` escaped.
pub fn escape_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '$' => out.push_str("\\$"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A string as a Nix string literal for a person to read: as
/// `escape_string` writes it, but with `$` escaped only where it would
/// start an interpolation, as `nix repl` prints a string.
pub fn display_string(s: &str) -> String {
    escape_string(s).replace("\\$", "$").replace("${", "\\${")
}

/// A name as an attribute path segment: bare when it is an identifier,
/// quoted otherwise.
pub fn escape_identifier(s: &str) -> String {
    if is_identifier(s) {
        s.to_string()
    } else {
        escape_string(s)
    }
}

/// Segments as an attribute path, each quoted where it needs to be.
pub fn attr_path<S: AsRef<str>>(segments: &[S]) -> String {
    segments
        .iter()
        .map(|s| escape_identifier(s.as_ref()))
        .collect::<Vec<_>>()
        .join(".")
}

/// The location of an option as the manual writes it: the placeholders
/// `<name>` and `*` of submodule options stay bare.
pub fn option_path<S: AsRef<str>>(segments: &[S]) -> String {
    segments
        .iter()
        .map(|s| match s.as_ref() {
            p @ ("<name>" | "*") => p.to_string(),
            other => escape_identifier(other),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Parse an attribute path: segments separated by `.`, each bare or a
/// double-quoted Nix string. The empty path and `.` are the caisson top.
pub fn parse_attr_path(text: &str) -> Result<Vec<String>, String> {
    let text = text.trim();
    if text.is_empty() || text == "." {
        return Ok(Vec::new());
    }
    let chars: Vec<char> = text.chars().collect();
    let mut segments = Vec::new();
    let mut i = 0;
    loop {
        let mut segment = String::new();
        if chars.get(i) == Some(&'"') {
            i += 1;
            loop {
                match chars.get(i) {
                    None => return Err(format!("unterminated quote in `{text}`")),
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some('$') if chars.get(i + 1) == Some(&'{') => {
                        return Err(format!(
                            "`{text}`: an attribute path takes no interpolation"
                        ));
                    }
                    Some('\\') => {
                        let escaped = chars
                            .get(i + 1)
                            .ok_or_else(|| format!("unterminated escape in `{text}`"))?;
                        segment.push(match escaped {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            other => *other,
                        });
                        i += 2;
                    }
                    Some(c) => {
                        segment.push(*c);
                        i += 1;
                    }
                }
            }
        } else {
            while let Some(c) = chars.get(i) {
                if *c == '.' {
                    break;
                }
                if *c == '"' {
                    return Err(format!("`{text}`: a quote may only open a segment"));
                }
                segment.push(*c);
                i += 1;
            }
            if segment.is_empty() {
                return Err(format!("`{text}` has an empty segment"));
            }
        }
        segments.push(segment);
        match chars.get(i) {
            None => return Ok(segments),
            Some('.') => {
                i += 1;
                if i == chars.len() {
                    return Err(format!("`{text}` ends with `.`"));
                }
            }
            Some(_) => return Err(format!("`{text}`: expected `.` after a quoted segment")),
        }
    }
}

/// A list of strings as a Nix list expression, for the queries.
pub fn string_list<S: AsRef<str>>(items: &[S]) -> String {
    let inner: Vec<String> = items.iter().map(|s| escape_string(s.as_ref())).collect();
    if inner.is_empty() {
        "[ ]".to_string()
    } else {
        format!("[ {} ]", inner.join(" "))
    }
}

/// Plain data as a Nix expression on one line. The queries mark what
/// JSON cannot hold with `{ __topside = <kind>; }`: a function is
/// `«lambda»`, a derivation `«derivation <name>»`, a part cut short
/// `…`, a path a path literal.
pub fn value(json: &Json) -> String {
    let mut out = String::new();
    write_value(&mut out, json);
    out
}

/// `value`, cut short at `limit` characters.
pub fn value_short(json: &Json, limit: usize) -> String {
    let full = value(json);
    if full.chars().count() <= limit {
        full
    } else {
        let cut: String = full.chars().take(limit).collect();
        format!("{cut}…")
    }
}

fn write_value(out: &mut String, json: &Json) {
    match json {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(n) => out.push_str(n),
        Json::String(s) => out.push_str(&escape_string(s)),
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[ ]");
                return;
            }
            out.push('[');
            for item in items {
                out.push(' ');
                write_value(out, item);
            }
            out.push_str(" ]");
        }
        Json::Object(_) if json.has("__topside") => match json.get("__topside").as_str() {
            Some("lambda") => out.push_str("«lambda»"),
            Some("derivation") => {
                out.push_str(&format!("«derivation {}»", json.get("name").text()))
            }
            Some("path") => out.push_str(json.get("path").as_str().unwrap_or("«path»")),
            Some("cut") => out.push('…'),
            Some("error") => out.push_str("«error»"),
            Some("manifest") => {
                let path = json.at(&["manifest", "path"]).strings();
                if path.is_empty() {
                    out.push_str("«manifest»");
                } else {
                    out.push_str(&format!("«manifest {}»", attr_path(&path)));
                }
            }
            _ => out.push_str("«unknown»"),
        },
        Json::Object(members) => {
            if members.is_empty() {
                out.push_str("{ }");
                return;
            }
            out.push('{');
            for (key, item) in members {
                out.push(' ');
                if key == "__topsideMore" {
                    out.push('…');
                    continue;
                }
                out.push_str(&escape_identifier(key));
                out.push_str(" = ");
                write_value(out, item);
                out.push(';');
            }
            out.push_str(" }");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn display_strings_escape_a_dollar_only_before_a_brace() {
        assert_eq!(display_string("^v[0-9]+\\.$"), "\"^v[0-9]+\\\\.$\"");
        assert_eq!(display_string("a${b}"), "\"a\\${b}\"");
    }

    #[test]
    fn identifiers_stay_bare() {
        for name in [
            "laptop",
            "x86_64-linux",
            "home-manager",
            "a'b",
            "_x",
            "nixos",
        ] {
            assert_eq!(escape_identifier(name), name);
        }
    }

    #[test]
    fn other_names_are_quoted() {
        assert_eq!(escape_identifier("alice@laptop"), "\"alice@laptop\"");
        assert_eq!(escape_identifier("a.b/c"), "\"a.b/c\"");
        assert_eq!(escape_identifier("caisson/default"), "\"caisson/default\"");
        assert_eq!(escape_identifier("1abc"), "\"1abc\"");
        assert_eq!(escape_identifier(""), "\"\"");
        assert_eq!(escape_identifier("in"), "\"in\"");
        assert_eq!(escape_identifier("a$b"), "\"a\\$b\"");
        assert_eq!(escape_identifier("a\"b\n"), "\"a\\\"b\\n\"");
    }

    #[test]
    fn attr_paths_round_trip() {
        let text = "children.home-manager.\"a.b/c\"";
        let segments = parse_attr_path(text).unwrap();
        assert_eq!(segments, ["children", "home-manager", "a.b/c"]);
        assert_eq!(attr_path(&segments), text);
        let exported = parse_attr_path("exports.homeConfigurations.\"alice@laptop\"").unwrap();
        assert_eq!(exported, ["exports", "homeConfigurations", "alice@laptop"]);
        assert_eq!(parse_attr_path("\"a\\\"b\"").unwrap(), ["a\"b"]);
        assert_eq!(parse_attr_path("\"x\\$y\"").unwrap(), ["x$y"]);
    }

    #[test]
    fn the_caisson_top_has_no_path() {
        assert!(parse_attr_path("").unwrap().is_empty());
        assert!(parse_attr_path(".").unwrap().is_empty());
    }

    #[test]
    fn malformed_paths_are_refused() {
        for text in ["a..b", "a.", "\"a", "a\"b\"", "\"a\"b", ".a", "\"${x}\""] {
            assert!(parse_attr_path(text).is_err(), "{text:?} parsed");
        }
    }

    #[test]
    fn option_placeholders_stay_bare() {
        assert_eq!(
            option_path(&["users", "users", "<name>", "home"]),
            "users.users.<name>.home"
        );
        assert_eq!(option_path(&["a", "*", "b.c"]), "a.*.\"b.c\"");
    }

    #[test]
    fn values_print_as_nix() {
        let json = parse(r#"{"a":[1,"x",null],"b c":{},"d":true,"e":[]}"#).unwrap();
        assert_eq!(
            value(&json),
            "{ a = [ 1 \"x\" null ]; \"b c\" = { }; d = true; e = [ ]; }"
        );
        let marked = parse(
            r#"[{"__topside":"lambda"},{"__topside":"derivation","name":"hello-2.12"},{"__topside":"cut"},{"__topside":"path","path":"/etc/x"}]"#,
        )
        .unwrap();
        assert_eq!(
            value(&marked),
            "[ «lambda» «derivation hello-2.12» … /etc/x ]"
        );
        assert_eq!(value_short(&parse("\"abcdef\"").unwrap(), 4), "\"abc…");
        let wide = parse(r#"{"a":1,"__topsideMore":3}"#).unwrap();
        assert_eq!(value(&wide), "{ a = 1; … }");
    }

    #[test]
    fn string_lists_are_nix_lists() {
        assert_eq!(string_list(&["a", "b$c"]), "[ \"a\" \"b\\$c\" ]");
        assert_eq!(string_list::<&str>(&[]), "[ ]");
    }
}
