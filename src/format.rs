// SPDX-License-Identifier: MIT
//
// The text each command prints, from the plain data its query returned.
// Every function here is pure: it takes the data and the label of the
// top configuration and returns the text, so the tests format captured data
// without nix.

use crate::json::Json;
use crate::nix;

/// What every formatter needs beside the data: the top configuration as it prints.
pub struct Ctx {
    pub top: String,
}

/// Options of `history show`, and `paths` of `configuration tree`.
#[derive(Default)]
pub struct HistoryOptions {
    pub ancestors: bool,
    pub recursive: bool,
    pub operation: Option<String>,
    pub paths: bool,
}

/// The text of a command other than `value show`, by the command's key,
/// from the data its query returned. `path` is the attribute path
/// `package show` was given.
pub fn render(
    ctx: &Ctx,
    key: &str,
    data: &Json,
    history_options: &HistoryOptions,
    path: &[String],
) -> Result<String, String> {
    Ok(match key {
        "tree" => tree(ctx, data, history_options.paths),
        "record" => record(ctx, data),
        "ancestors" => ancestors(ctx, data),
        "dependencies" => dependencies(data),
        "exports" => exports(ctx, data),
        "history" => history(ctx, data, history_options),
        "selections" => selections(ctx, data),
        "ecosystems" => ecosystems(ctx, data),
        "tags" => tags(ctx, data),
        "pkgsets" => pkgsets(ctx, data),
        "namespace" => namespace(ctx, data),
        "options" => options(data),
        "option" => option(ctx, data),
        "package" => package(ctx, data, path)?,
        "profiles" => profiles(ctx, data),
        "checks" => crate::checks::list(&ctx.top, data),
        other => return Err(format!("topside: `{other}` has no text format")),
    })
}

// ---------------------------------------------------------------- helpers

/// The attribute path of a manifest as `manifestPathOf` returns it,
/// printed: the manifest topside was given as its reference, and another
/// manifest as its attribute path relative to the given one.
pub fn path_text(ctx: &Ctx, a: &Json) -> String {
    match a.get("kind").as_str() {
        Some("path") => nix::attr_path(&a.get("path").strings()),
        Some("system") if !a.get("path").as_array().is_empty() => format!(
            "{}  (system {})",
            ctx.top,
            a.get("path").strings().join(".")
        ),
        _ => ctx.top.clone(),
    }
}

/// A heading line: the attribute path and, as an annotation, the type.
fn heading(ctx: &Ctx, a: &Json) -> String {
    format!("{}  ({})", path_text(ctx, a), a.get("type").text())
}

/// A name path (`[ { type; name; } … ]`) in short, as `short` prints
/// the attribute path of its manifest. `ty` is the type of the manifest, which
/// names the top configuration when the path is empty.
fn short_name_path(path: &Json, ty: &str) -> String {
    let segments: Vec<(String, String)> = path
        .as_array()
        .iter()
        .map(|s| (s.get("type").text(), s.get("name").text()))
        .collect();
    if segments.is_empty() {
        format!("top configuration ({ty})")
    } else {
        short_segments(&segments)
    }
}

/// `type name`, with the system it is evaluated for and the
/// configuration it sits inside, from the `(type, name)` segments
/// from the outermost manifest down: `home-manager alice (x86_64-linux) in nixos laptop`.
fn short_segments(segments: &[(String, String)]) -> String {
    let n = segments.len();
    let (ty, name) = &segments[n - 1];
    if ty == "system" {
        return format!("system {name}");
    }
    let mut out = format!("{ty} {}", nix::escape_identifier(name));
    let mut rest = &segments[..n - 1];
    if let Some((parent_ty, system)) = rest.last() {
        if parent_ty == "system" {
            out.push_str(&format!(" ({system})"));
            rest = &rest[..rest.len() - 1];
        }
    }
    if let Some((parent_ty, parent)) = rest.last() {
        out.push_str(&format!(
            " in {parent_ty} {}",
            nix::escape_identifier(parent)
        ));
    }
    out
}

/// A manifest in short, as `manifest show` names it, from where it
/// stands in its project (`at`), whatever path prints it: `lib`,
/// `top configuration` and its integration, `system <system>`, a
/// configuration by its integration and name with the system above it
/// and the configuration it sits in, `pkgSets.<name>`, or a package set
/// by its integration and system in its `pkgSets.<name>`. The full
/// attribute path of a manifest is printed once, where the record of
/// that manifest starts.
pub fn short(a: &Json) -> String {
    let at = if a.get("at").is_null() {
        a
    } else {
        a.get("at")
    };
    let path = at.get("path").strings();
    if a.get("type").as_str() == Some("lib") {
        return "lib".to_string();
    }
    // `children.<type>.<name>` triples, read as segments.
    let triples = |p: &[&str]| -> Option<String> {
        (p.len() >= 3 && p.len() % 3 == 0).then(|| {
            let segments: Vec<(String, String)> = p
                .chunks(3)
                .map(|c| (c[1].to_string(), c[2].to_string()))
                .collect();
            short_segments(&segments)
        })
    };
    match at.get("kind").as_str() {
        Some("lib") => "lib".to_string(),
        Some("system") => format!("system {}", path.join(".")),
        Some("path") if path.first() == Some(&"pkgSets") && path.len() > 2 => {
            match triples(&path[2..]) {
                Some(set) => format!("{set} in {}", nix::attr_path(&path[..2])),
                None => nix::attr_path(&path),
            }
        }
        Some("path") => triples(&path).unwrap_or_else(|| nix::attr_path(&path)),
        _ => format!("top configuration ({})", a.get("type").text()),
    }
}

/// A name path (`[ { type; name; } … ]`) as the attribute path of its
/// manifest under the top configuration.
pub fn name_path_manifest_path(path: &Json) -> Vec<String> {
    let mut out = Vec::new();
    for segment in path.as_array() {
        out.push("children".to_string());
        out.push(segment.get("type").text());
        out.push(segment.get("name").text());
    }
    out
}

fn name_path_text(ctx: &Ctx, path: &Json) -> String {
    let segments = name_path_manifest_path(path);
    if segments.is_empty() {
        ctx.top.clone()
    } else {
        nix::attr_path(&segments)
    }
}

/// Rows of columns, every column but the last padded to its widest
/// cell, columns three spaces apart, each row indented by `indent`.
pub fn table(rows: &[Vec<String>], indent: usize) -> String {
    table_with_gap(rows, indent, 3)
}

/// `table` with the columns `gap` spaces apart.
pub fn table_with_gap(rows: &[Vec<String>], indent: usize, gap: usize) -> String {
    let mut widths: Vec<usize> = Vec::new();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i + 1 == row.len() {
                break;
            }
            let width = cell.chars().count();
            if widths.len() <= i {
                widths.push(width);
            } else if widths[i] < width {
                widths[i] = width;
            }
        }
    }
    let mut out = String::new();
    for row in rows {
        let mut line = " ".repeat(indent);
        for (i, cell) in row.iter().enumerate() {
            line.push_str(cell);
            if i + 1 < row.len() {
                let pad = widths[i] - cell.chars().count();
                line.push_str(&" ".repeat(pad + gap));
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// Words joined by two spaces, the first `limit` of them and then a
/// count of the rest.
/// Items joined on one line: at most `limit` of them, and no more than
/// fit in `WIDTH` columns, with a count of all of them when some are
/// left out. `WIDTH` leaves room on a line of about 100 columns for the
/// field name before the items and the count and command after them.
fn words(items: &[String], limit: usize) -> String {
    const WIDTH: usize = 52;
    if items.is_empty() {
        return "(none)".to_string();
    }
    // A list that nearly fits prints whole: cutting it would save fewer
    // columns than the count it adds.
    let whole = items.join("  ");
    if items.len() <= limit && whole.chars().count() <= WIDTH + 24 {
        return whole;
    }
    let mut shown = 0;
    let mut used = 0;
    for item in items.iter().take(limit) {
        let wide = item.chars().count() + if shown == 0 { 0 } else { 2 };
        if shown > 0 && used + wide > WIDTH {
            break;
        }
        used += wide;
        shown += 1;
    }
    if shown == items.len() {
        return items.join("  ");
    }
    format!("{}  … ({} in all)", items[..shown].join("  "), items.len())
}

fn strings(json: &Json) -> Vec<String> {
    json.strings().into_iter().map(str::to_string).collect()
}

/// A file as the project it lies in and the file within it,
/// `<project>: <file>`, when it lies in a store path the query named.
pub fn located(projects: &Json, file: &str) -> String {
    for project in projects.as_array() {
        let Some(prefix) = project.get("prefix").as_str() else {
            continue;
        };
        if let Some(rest) = file.strip_prefix(prefix) {
            if let Some(rest) = rest.strip_prefix('/') {
                return format!("{}: {}", project.get("name").text(), rest);
            }
            if rest.is_empty() {
                return format!("{}: .", project.get("name").text());
            }
        }
    }
    file.to_string()
}

/// The file of a position as the project it lies in and the file within
/// it, `<project>: <file>`. caisson writes the project whose source holds
/// the file in `project`, and a null `project` for a file in no source it
/// records, which prints as it is. A position from a caisson that writes no
/// `project` is placed by the store path of its file (`located`).
pub fn position_file(projects: &Json, p: &Json) -> String {
    let file = p.get("file").text();
    if !p.has("project") {
        return located(projects, &file);
    }
    match p.get("project").as_str() {
        Some(project) => format!("{project}: {file}"),
        None => file,
    }
}

/// A position as `<project>: <file>:<line>:<column>` (`position_file`),
/// without the line or the column where the position has none.
pub fn position(projects: &Json, p: &Json) -> String {
    let file = position_file(projects, p);
    match (p.get("line").as_i64(), p.get("column").as_i64()) {
        (Some(line), Some(column)) => format!("{file}:{line}:{column}"),
        (Some(line), None) => format!("{file}:{line}"),
        _ => file,
    }
}

/// A registry key in the syntax of an attribute path:
/// `modules.<class>.<name>` and `configs.<class>.<name>`, or
/// `<registry>.<name>`, each name quoted where it needs to be.
pub fn registry_key(key: &str) -> String {
    let Some((registry, rest)) = key.split_once('.') else {
        return nix::escape_identifier(key);
    };
    if matches!(registry, "modules" | "configs") {
        if let Some((class, name)) = rest.split_once('.') {
            return nix::attr_path(&[registry, class, name]);
        }
    }
    nix::attr_path(&[registry, rest])
}

/// The key of an event in the syntax of what the key is: a registry key
/// as an attribute path, a module declared as a path as a path literal,
/// an ecosystem unit as its bare name, a layer as the name of its
/// entry, and an inline module as `«inline <index>»`.
pub fn event_key(operation: &str, key: Option<&str>) -> String {
    let Some(key) = key else {
        return "«no key»".to_string();
    };
    if let Some(index) = key.strip_prefix("inline/") {
        return format!("«inline {index}»");
    }
    match operation {
        "registry" => registry_key(key),
        "layer" => nix::escape_identifier(key),
        _ => {
            if key.starts_with("modules.") || key.starts_with("configs.") {
                registry_key(key)
            } else if key.starts_with("caisson.") {
                nix::attr_path(&key.split('.').collect::<Vec<_>>())
            } else if key.contains('/') {
                if ["/", "./", "../", "~/"].iter().any(|p| key.starts_with(p)) {
                    key.to_string()
                } else {
                    format!("./{key}")
                }
            } else {
                nix::escape_identifier(key)
            }
        }
    }
}

fn event_annotation(operation: &str, key: Option<&str>) -> Option<&'static str> {
    let key = key?;
    if operation != "declaration" || key.starts_with("inline/") {
        return None;
    }
    if !key.contains('.') && !key.contains('/') {
        return Some("(one unit)");
    }
    if key.starts_with("modules.") && (key.ends_with(".default") || key.ends_with("/default")) {
        return Some("(class default)");
    }
    None
}

/// A file inside a store path, written relative to that store path, the
/// way the record writes the files of a project; any other file as it is.
fn in_source(file: &str) -> &str {
    file.strip_prefix("/nix/store/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, inside)| inside)
        .unwrap_or(file)
}

fn origin(o: &Json) -> String {
    let project = o.get("project").as_str();
    let file = o.get("file").as_str().map(in_source);
    match (project, file) {
        (Some(p), Some(f)) => format!("{p}: {f}"),
        (Some(p), None) => p.to_string(),
        (None, Some(f)) => f.to_string(),
        (None, None) => "(no origin)".to_string(),
    }
}

/// The declaration event whose module holds `file`: the event of the
/// same project whose file, or directory for a file ending in `.nix`,
/// is the longest that contains it. An event with no file holds every
/// file of its project. Where no event's file or directory contains
/// `file`, it is the event whose module imports `file`, as `holders`
/// gives the files of each module of the import graph by key, and of
/// several such modules, the one that holds the fewest files.
fn tag_of(events: &Json, holders: &Json, projects: &Json, file: &str) -> Option<String> {
    let tag = |event: &Json| {
        let operation = event.get("operation").text();
        let key = event_key(&operation, event.get("key").as_str());
        match event_annotation(&operation, event.get("key").as_str()) {
            Some(note) => format!("{key}   {note}"),
            None => key,
        }
    };
    let located = located(projects, file);
    let mut best: Option<(usize, String)> = None;
    if let Some((project, rel)) = located.split_once(": ") {
        for event in events.as_array() {
            let o = event.get("origin");
            if o.get("project").as_str() != Some(project) {
                continue;
            }
            let event_file = o.get("file").as_str().unwrap_or("");
            let prefix = if event_file.ends_with(".nix") {
                event_file.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
            } else {
                event_file
            };
            let holds = rel == event_file
                || prefix.is_empty()
                || rel.strip_prefix(prefix).is_some_and(|r| r.starts_with('/'));
            if holds && best.as_ref().is_none_or(|(len, _)| prefix.len() > *len) {
                best = Some((prefix.len(), tag(event)));
            }
        }
    }
    best.map(|(_, tag)| tag).or_else(|| {
        let holder = holders
            .as_array()
            .iter()
            .filter(|h| h.get("files").strings().contains(&file))
            .min_by_key(|h| h.get("files").as_array().len())?;
        let key = holder.get("key").as_str()?;
        let event = events
            .as_array()
            .iter()
            .find(|e| e.get("key").as_str() == Some(key))?;
        Some(tag(event))
    })
}

// ---------------------------------------------------------------- tree

/// `configuration tree`: the configurations as a tree, drawn the way
/// coreutils `tree` draws directories. The first line is the root. Each
/// configuration is a line under its parent, joined to it by `├──`,
/// `└──`, and `│`, and holds its name, then its integration and system
/// in parentheses. The names it is published under follow in a column
/// aligned across the tree, `configurations.<integration>.<name>`
/// first, then the names derived from it. With `paths` the attribute
/// path of its manifest follows, which the other commands take, then
/// what stopped or deferred it. A system is not drawn: the configurations evaluated
/// for it carry it in their parentheses. A path that names a system
/// draws that system as the root, and the configurations evaluated for
/// it carry it in their parentheses.
///
/// The top configuration as the root is its name and integration, then the
/// reference that names the top configuration, and stands outside the columns,
/// so a long reference does not widen the lines under it. A
/// configuration as the root is a line of the columns.
pub fn tree(ctx: &Ctx, data: &Json, paths: bool) -> String {
    let root = data.get("root");
    let top_path = data.get("manifest");
    let exported = exported_names(data.get("exportRecord"));
    let mut out = String::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    // A system with no status as the root: its line holds its name and
    // `system`, and the configurations under it carry its name.
    let system_root = top_path.get("kind").as_str() == Some("path")
        && root.get("type").as_str() == Some("system")
        && root.get("status").is_null();
    if system_root {
        rows.push(tree_row(String::new(), root, None, &exported, paths));
    } else if top_path.get("kind").as_str() == Some("path") {
        rows.push(tree_row(
            String::new(),
            root,
            root.get("system").as_str(),
            &exported,
            paths,
        ));
    } else {
        let name = match root.get("name").as_str() {
            Some(name) => nix::escape_identifier(name),
            None => "top configuration".to_string(),
        };
        out.push_str(&format!(
            "{name} ({})   {}\n",
            top_path.get("type").text(),
            path_text(ctx, top_path)
        ));
    }
    let children = drawn_children(
        root,
        if system_root {
            root.get("name").as_str()
        } else {
            None
        },
    );
    let count = children.len();
    for (i, (child, system)) in children.into_iter().enumerate() {
        tree_rows(
            &mut rows,
            child,
            system,
            "",
            i + 1 == count,
            &exported,
            paths,
        );
    }
    out.push_str(&table(&rows, 0));
    out
}

/// The output attribute path an entry of an export record is published
/// under. An entry carries it as `path`, whatever the depth of the
/// output: `configurations.<integration>.<name>`, `colmenaHive`,
/// `nixosConfigurations.<name>` or `packages.<system>.<name>`.
fn published_path(entry: &Json) -> String {
    let segments: Vec<&str> = entry.get("path").strings();
    nix::attr_path(&segments)
}

/// The path in `configurations` that the output of an entry is derived
/// from, as `configurations.nixos.laptop`, or None for an entry of
/// `configurations` itself.
fn derived_from(entry: &Json) -> Option<String> {
    let segments: Vec<&str> = entry.get("derivedFrom").strings();
    if segments.is_empty() {
        None
    } else {
        Some(nix::attr_path(&segments))
    }
}

fn exported_names(record: &Json) -> Vec<(Vec<String>, String)> {
    record
        .as_array()
        .iter()
        .map(|entry| {
            (
                name_path_manifest_path(entry.at(&["from", "namePath"])),
                published_path(entry),
            )
        })
        .collect()
}

/// The names a manifest is published under, joined, or empty when it
/// is not published.
fn published_names(exported: &[(Vec<String>, String)], path: &Json) -> String {
    let path = strings(path);
    exported
        .iter()
        .filter(|(p, _)| *p == path)
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name a manifest that is not published is reached by, through the
/// nearest manifest above it that is: the published name followed by
/// the names of the configurations between, a level each, as
/// `deployment.web`. A system between them counts as no level.
/// Empty when nothing above it is published. Of the names of that
/// manifest, the first is continued: the export record lists the
/// names in `configurations` first, so the name continued is
/// `configurations.<integration>.<name>` rather than a name derived
/// from it.
fn continued_name(exported: &[(Vec<String>, String)], path: &Json) -> String {
    let path = strings(path);
    let best = exported
        .iter()
        .filter(|(p, _)| !p.is_empty() && p.len() < path.len() && path.starts_with(p))
        .fold(
            None,
            |best: Option<&(Vec<String>, String)>, candidate| match best {
                Some(kept) if kept.0.len() >= candidate.0.len() => Some(kept),
                _ => Some(candidate),
            },
        );
    let Some((prefix, name)) = best else {
        return String::new();
    };
    let rest = &path[prefix.len()..];
    if rest.len() % 3 != 0 {
        return String::new();
    }
    let mut names = vec![name.clone()];
    for step in rest.chunks(3) {
        if step[0] != "children" {
            return String::new();
        }
        if step[1] != "system" {
            names.push(nix::escape_identifier(&step[2]));
        }
    }
    names.join(".")
}

/// The children of a node as the tree draws them, each with the system
/// it is evaluated for: a system with no status is replaced by the
/// configurations evaluated for it, which carry its name. A system with
/// a status has no configurations listed and is drawn itself.
/// `system` is the system the children of the node are evaluated for,
/// when the node is a system.
fn drawn_children<'a>(node: &'a Json, system: Option<&'a str>) -> Vec<(&'a Json, Option<&'a str>)> {
    let mut out = Vec::new();
    for child in node.get("children").as_array() {
        if child.get("type").as_str() == Some("system") && child.get("status").is_null() {
            out.extend(drawn_children(child, child.get("name").as_str()));
        } else {
            out.push((child, system));
        }
    }
    out
}

/// The line of a configuration: `prefix`, the connectors that join it
/// to its parent, then its name with its integration and system, its
/// published name, with `paths` its attribute path, and its status.
fn tree_row(
    prefix: String,
    node: &Json,
    system: Option<&str>,
    exported: &[(Vec<String>, String)],
    paths: bool,
) -> Vec<String> {
    let name = nix::escape_identifier(node.get("name").text().as_str());
    let ty = node.get("type").text();
    let label = match system {
        Some(system) => format!("{prefix}{name} ({ty}, {system})"),
        None => format!("{prefix}{name} ({ty})"),
    };
    let published = published_names(exported, node.get("path"));
    let mut row = vec![
        label,
        if published.is_empty() {
            continued_name(exported, node.get("path"))
        } else {
            published
        },
    ];
    if paths {
        row.push(nix::attr_path(&strings(node.get("path"))));
    }
    if let Some(status) = node.get("status").as_str() {
        row.push(format!("({status})"));
    }
    row
}

/// The lines of a configuration and of the configurations under it.
/// `indent` is what the lines above draw in front of this one, and
/// `last` says whether it is the last child of its parent.
fn tree_rows(
    rows: &mut Vec<Vec<String>>,
    node: &Json,
    system: Option<&str>,
    indent: &str,
    last: bool,
    exported: &[(Vec<String>, String)],
    paths: bool,
) {
    let connector = if last { "└── " } else { "├── " };
    rows.push(tree_row(
        format!("{indent}{connector}"),
        node,
        system,
        exported,
        paths,
    ));
    let inner = format!("{indent}{}", if last { "    " } else { "│   " });
    let children = drawn_children(node, None);
    let count = children.len();
    for (i, (child, system)) in children.into_iter().enumerate() {
        tree_rows(rows, child, system, &inner, i + 1 == count, exported, paths);
    }
}

// ---------------------------------------------------------------- record

/// The fields `manifest show` prints first, in this order; any other field
/// follows in the order of its name.
const RECORD_ORDER: &[&str] = &[
    "type",
    "name",
    "system",
    "parent",
    "childless",
    "childlessManifest",
    "value",
    "outputs",
    "ancestors",
    "nearest",
    "root",
    "dependencies",
    "projects",
    "moduleProjects",
    "systems",
    "ecosystems",
    "defaultEcosystemSrc",
    "entries",
    "libOverlays",
    "pkgOverlays",
    "modules",
    "configs",
    "pkgSets",
    "pkgSet",
    "defaultPkgs",
    "defaultModuleImports",
    "libOverlayImports",
    "moduleImports",
    "inputs",
    "children",
    "exports",
    "exportRecord",
    "checks",
    "checkRecord",
    "checkCategories",
    "checkCategoryRecord",
    "checkStages",
    "history",
    "namespaces",
];

pub fn record(ctx: &Ctx, data: &Json) -> String {
    let fields = data.get("fields");
    let mut names: Vec<&str> = RECORD_ORDER
        .iter()
        .copied()
        .filter(|name| fields.has(name))
        .collect();
    let mut rest: Vec<&str> = fields
        .members()
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !RECORD_ORDER.contains(k))
        .collect();
    rest.sort_unstable();
    names.extend(rest);
    // The manifest by its short name, then its full attribute path once,
    // which the other commands take, aligned with the fields.
    let a = data.get("manifest");
    let mut rows = vec![vec!["path".to_string(), path_text(ctx, a)]];
    for name in names {
        let field = fields.get(name);
        let (text, command) = record_field(ctx, name, field.get("summary"), field.get("special"));
        let text = match command {
            Some(command) => format!("{text}   ({command})"),
            None => text,
        };
        rows.push(vec![name.to_string(), text]);
    }
    format!("{}\n{}", short(a), table(&rows, 2))
}

/// The text of a field of a record, and the command that prints the
/// field in full when the text cuts it short.
fn record_field(ctx: &Ctx, name: &str, s: &Json, special: &Json) -> (String, Option<&'static str>) {
    if matches!(name, "type" | "name" | "system") {
        if let Some(text) = s.get("value").as_str() {
            return (nix::escape_identifier(text), None);
        }
    }
    if special.as_bool() != Some(true) {
        return (summary(ctx, s), None);
    }
    match name {
        "parent" => (
            if s.is_null() {
                "(none)".to_string()
            } else {
                short(s)
            },
            None,
        ),
        "ancestors" => (
            words(&s.as_array().iter().map(short).collect::<Vec<_>>(), 8),
            Some("ancestor list"),
        ),
        "nearest" => (
            words(
                &s.members()
                    .iter()
                    .map(|(_, a)| short(a))
                    .collect::<Vec<_>>(),
                8,
            ),
            Some("ancestor list"),
        ),
        "inputs" => (
            words(
                &s.as_array()
                    .iter()
                    .map(|i| {
                        let mut text = short(i.get("manifest"));
                        if i.get("childless").as_bool() == Some(true) {
                            text.push_str(", childless");
                        }
                        text
                    })
                    .collect::<Vec<_>>(),
                8,
            ),
            None,
        ),
        "childlessManifest" => (format!("{}, childless", short(s.get("manifest"))), None),
        "children" => {
            let mut items = Vec::new();
            for (_, names) in s.members() {
                for (_, a) in names.members() {
                    items.push(short(a));
                }
            }
            (words(&items, 8), Some("configuration tree"))
        }
        "exports" => {
            let items: Vec<String> = s
                .as_array()
                .iter()
                .map(|path| nix::attr_path(&path.strings()))
                .collect();
            (words(&items, 8), Some("export list"))
        }
        "exportRecord" => {
            let items: Vec<String> = s
                .as_array()
                .iter()
                .map(|entry| match derived_from(entry) {
                    Some(source) => format!("{} derived from {source}", published_path(entry)),
                    None => format!(
                        "{} from {}",
                        published_path(entry),
                        name_path_text(ctx, entry.at(&["from", "namePath"]))
                    ),
                })
                .collect();
            (words(&items, 4), Some("export list"))
        }
        "root" => {
            let rev = s.get("rev");
            let dirty = s.get("dirtyRev");
            // The revision in short; `dependency list` prints the root in
            // full.
            let revision = if let Some(rev) = rev.as_str() {
                format!("rev {}", rev.chars().take(7).collect::<String>())
            } else if let Some(dirty) = dirty.as_str() {
                format!("rev {}, dirty", dirty.chars().take(7).collect::<String>())
            } else {
                "no revision".to_string()
            };
            (revision, Some("dependency list"))
        }
        "dependencies" => (
            words(
                &s.members()
                    .iter()
                    .map(|(k, v)| {
                        if v.get("overridden").as_bool() == Some(true) {
                            format!("{k} (overridden)")
                        } else if is_error(v.get("overridden")) {
                            format!("{k} (overridden «error»)")
                        } else {
                            k.clone()
                        }
                    })
                    .collect::<Vec<_>>(),
                12,
            ),
            Some("dependency list"),
        ),
        "ecosystems" => (
            words(
                &s.members()
                    .iter()
                    .map(|(k, e)| {
                        let source = e.get("source").as_str().unwrap_or("(built)");
                        format!("{k}: {source}, {}", e.get("from").text())
                    })
                    .collect::<Vec<_>>(),
                8,
            ),
            Some("ecosystem list"),
        ),
        "entries" => {
            let count = s.as_array().len();
            (
                if count == 0 {
                    "(none registered)".to_string()
                } else {
                    format!("{count} entries")
                },
                None,
            )
        }
        "libOverlays" => {
            let items = strings(s);
            (
                if items.is_empty() {
                    "(none registered)".to_string()
                } else {
                    format!("{} entries", items.len())
                },
                None,
            )
        }
        "pkgOverlays" => {
            let items = strings(s);
            (
                if items.is_empty() {
                    "(none registered)".to_string()
                } else {
                    words(&items, 8)
                },
                None,
            )
        }
        "modules" | "configs" | "checkRecord" => {
            let items: Vec<String> = s
                .members()
                .iter()
                .map(|(class, names)| format!("{class} {}", names.as_array().len()))
                .collect();
            (
                words(&items, 6),
                (name == "checkRecord").then_some("check list"),
            )
        }
        "projects" | "pkgSets" | "outputs" => (
            words(&strings(s), 8),
            if name == "pkgSets" {
                Some("pkgset list")
            } else {
                None
            },
        ),
        "systems" => (words(&strings(s), 8), None),
        "pkgSet" => (pkg_set_text(s), Some("pkgset list")),
        "defaultModuleImports" => (
            words(
                &s.members()
                    .iter()
                    .map(|(class, n)| format!("{class}: {} added", n.text()))
                    .collect::<Vec<_>>(),
                8,
            ),
            Some("selection show"),
        ),
        "moduleImports" => (
            format!(
                "({}) {}",
                s.get("act").text(),
                words(
                    &s.get("selected")
                        .as_array()
                        .iter()
                        .map(|k| k
                            .as_str()
                            .map(registry_key)
                            .unwrap_or("«not registered»".into()))
                        .collect::<Vec<_>>(),
                    6
                )
            ),
            Some("selection show"),
        ),
        "history" => (
            format!(
                "{} events here after {} inherited{}, {} in the list",
                s.get("own").text(),
                s.get("inherited").text(),
                match s.get("nested").as_i64() {
                    Some(0) | None => String::new(),
                    Some(nested) => format!(" and before {nested} of nested configurations"),
                },
                s.get("total").text()
            ),
            Some("history show"),
        ),
        "namespaces" => (
            format!(
                "lib.caisson: {} names  lib.caisson-core: {} names",
                s.get("caisson").text(),
                s.get("caisson-core").text()
            ),
            Some("namespace show"),
        ),
        "argsNeeded" => {
            let items: Vec<String> = s
                .as_array()
                .iter()
                .map(|arg| {
                    let path = nix::attr_path(&arg.get("path").strings());
                    if arg.get("cacheable").as_bool() == Some(true) {
                        format!("{path} (cacheable)")
                    } else {
                        path
                    }
                })
                .collect();
            (words(&items, 8), None)
        }
        // Each arg with its source, grouped by source and not cut,
        // since where the args came from is what the field is read for.
        "argsSource" => {
            let mut groups: Vec<(String, Vec<String>)> = Vec::new();
            for arg in s.as_array() {
                let source = arg.get("source").text();
                let path = nix::attr_path(&arg.get("path").strings());
                match groups.iter_mut().find(|(known, _)| *known == source) {
                    Some((_, paths)) => paths.push(path),
                    None => groups.push((source, vec![path])),
                }
            }
            let items: Vec<String> = groups
                .iter()
                .map(|(source, paths)| format!("{}: {source}", paths.join(", ")))
                .collect();
            (
                if items.is_empty() {
                    "(none)".to_string()
                } else {
                    items.join("; ")
                },
                None,
            )
        }
        "value" => (summary(ctx, s), Some("value show")),
        _ => (summary(ctx, s), None),
    }
}

/// A short account of a field as `summaryOf` describes it.
fn summary(ctx: &Ctx, s: &Json) -> String {
    match s.get("kind").as_str() {
        Some("manifest") => {
            let mut text = path_text(ctx, s.get("manifest"));
            if s.get("childless").as_bool() == Some(true) {
                text.push_str("  (childless)");
            }
            text
        }
        Some("lambda") => "«lambda»".to_string(),
        Some("error") => "«error»".to_string(),
        Some("set") => {
            let names = strings(s.get("names"));
            if names.is_empty() {
                "{ }".to_string()
            } else {
                words(
                    &names
                        .iter()
                        .map(|n| nix::escape_identifier(n))
                        .collect::<Vec<_>>(),
                    8,
                )
            }
        }
        Some("list") => {
            let items: Vec<String> = s
                .get("items")
                .as_array()
                .iter()
                .map(|item| match item {
                    Json::String(text) => text.clone(),
                    other if other.has("manifest") => path_text(ctx, other.get("manifest")),
                    other => format!("«{}»", other.get("kind").text()),
                })
                .collect();
            if items.is_empty() {
                "[ ]".to_string()
            } else {
                words(&items, 8)
            }
        }
        Some("scalar") => nix::value_short(s.get("value"), 100),
        _ => nix::value_short(s, 100),
    }
}

/// The configuration that made a package set selection, by the name
/// path of its `level`, in short: the top configuration or a configuration.
fn level_text(level: &Json) -> String {
    if level.as_array().is_empty() {
        "the top configuration".to_string()
    } else {
        short_name_path(level, "")
    }
}

fn pkg_set_text(s: &Json) -> String {
    let name = s.get("name").as_str();
    let level = s.get("level");
    match (name, level.is_null()) {
        (Some(name), true) => format!(
            "{}, the default, since nothing selects",
            nix::attr_path(&["pkgSets", name])
        ),
        (Some(name), false) => format!(
            "{}, selected by {}",
            nix::attr_path(&["pkgSets", name]),
            level_text(level)
        ),
        (None, true) => "no single set: evaluated once for every system".to_string(),
        (None, false) => format!(
            "a set the selection builds, selected by {}",
            level_text(level)
        ),
    }
}

// ---------------------------------------------------------------- ancestors

pub fn ancestors(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!(
        "{}\n  ancestors, outermost first\n",
        heading(ctx, data.get("manifest"))
    );
    // The type comes first, so the reference to the top configuration, which may be
    // long, stands last on its line.
    let rows: Vec<Vec<String>> = data
        .get("ancestors")
        .as_array()
        .iter()
        .map(|a| vec![a.get("type").text(), path_text(ctx, a)])
        .collect();
    if rows.is_empty() {
        out.push_str("    (none)\n");
    } else {
        out.push_str(&table(&rows, 4));
    }
    out.push_str("  nearest, by integration\n");
    let rows: Vec<Vec<String>> = data
        .get("nearest")
        .members()
        .iter()
        .map(|(integration, a)| vec![integration.clone(), path_text(ctx, a)])
        .collect();
    if rows.is_empty() {
        out.push_str("    (none)\n");
    } else {
        out.push_str(&table(&rows, 4));
    }
    out
}

// ----------------------------------------------------------- dependencies

/// The note on an overridden pin, which says what replaced the source
/// under the pin's system. `NPINS_OVERRIDE_<name>` names the pin with
/// each byte that is not an ASCII letter or digit written as `_`, as
/// npins reads the variable.
fn overridden_note(name: &str, pin: &Json) -> String {
    match pin.get("system").as_str() {
        Some("npins") => {
            let variable: String = name
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() {
                        b as char
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("overridden for this evaluation: NPINS_OVERRIDE_{variable} replaced the pin")
        }
        _ => "overridden for this evaluation: the source differs from the lock".to_string(),
    }
}

pub fn dependencies(data: &Json) -> String {
    let dependencies = data.get("dependencies");
    let mut systems: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for (_, dependency) in dependencies.members() {
        let pin = dependency.get("pin");
        // A dependency without a pin system, such as a path, has no pin
        // files.
        if pin.get("system").is_null() {
            continue;
        }
        let system = pin.get("system").text();
        if !systems.contains(&system) {
            systems.push(system);
        }
        let f = pin.get("files");
        let text = format!(
            "refs in {}, revisions in {}",
            f.get("refs").text(),
            f.get("revisions").text()
        );
        if !files.contains(&text) {
            files.push(text);
        }
    }
    let mut out = String::new();
    if systems.is_empty() {
        out.push_str("no pinned dependencies\n");
    } else {
        out.push_str(&format!(
            "pins from {}   ({})\n",
            systems.join(", "),
            files.join("; ")
        ));
    }
    let root = data.get("root");
    let name = data.get("name").as_str().unwrap_or("(unnamed)").to_string();
    // A library built without a root, such as one composed inside a
    // test, records `root` as null.
    let mut rows = if root.is_null() {
        vec![vec!["root".to_string(), name, "(no root)".to_string()]]
    } else {
        let revision = if let Some(rev) = root.get("rev").as_str() {
            format!("rev {rev}")
        } else if let Some(dirty) = root.get("dirtyRev").as_str() {
            format!("dirtyRev {dirty}")
        } else {
            "no revision".to_string()
        };
        // The location of the tree, or the store path when the root
        // records no location.
        let location = root
            .get("path")
            .as_str()
            .or_else(|| root.get("storePath").as_str())
            .unwrap_or("(no path)")
            .to_string();
        vec![vec!["root".to_string(), name, location, revision]]
    };
    out.push_str(&table(&rows, 0));
    rows.clear();
    for (name, dependency) in dependencies.members() {
        let pin = dependency.get("pin");
        if pin.get("system").is_null() {
            rows.push(vec![nix::escape_identifier(name), "(no pin)".to_string()]);
            continue;
        }
        // The default updater that `upgrades.<name>` of `mkLib` names, recorded at
        // `upgrade` with its arguments and the position that declared
        // it; a null position is the native default.
        let upgrade = dependency.get("upgrade");
        let updater = upgrade
            .get("updater")
            .as_str()
            .unwrap_or("(no default recorded)")
            .to_string();
        let mut row = vec![
            nix::escape_identifier(name),
            updater,
            if is_error(pin.get("url")) {
                nix::value(pin.get("url"))
            } else {
                pin.get("url").text()
            },
            match pin.get("rev").as_str() {
                Some(rev) => format!("rev {rev}"),
                None => "no revision".to_string(),
            },
            match pin.get("narHash").as_str() {
                Some(hash) => format!("narHash {hash}"),
                None => "no narHash".to_string(),
            },
        ];
        let mut notes = Vec::new();
        let args: Vec<String> = upgrade
            .get("args")
            .members()
            .iter()
            .map(|(key, value)| crate::upgrade::arg_text(key, value))
            .collect();
        if !args.is_empty() {
            notes.push(args.join("  "));
        }
        let declared = upgrade.get("position");
        if declared.get("file").as_str().is_some() {
            notes.push(format!(
                "default declared in {}",
                position(&Json::Null, declared)
            ));
        }
        if pin.get("overridden").as_bool() == Some(true) {
            notes.push(overridden_note(name, pin));
        } else if is_error(pin.get("overridden")) {
            notes.push(format!("overridden {}", nix::value(pin.get("overridden"))));
        }
        if !pin.get("follows").is_null() {
            notes.push(format!("follows {}", nix::value(pin.get("follows"))));
        }
        if !notes.is_empty() {
            row.push(format!("({})", notes.join("; ")));
        }
        rows.push(row);
    }
    out.push_str(&table(&rows, 2));
    for error in data.get("errors").as_array() {
        let names: Vec<String> = error
            .get("dependencies")
            .strings()
            .into_iter()
            .map(|name| format!("`{}`", nix::escape_identifier(name)))
            .collect();
        let (subject, verb) = match names.as_slice() {
            [one] => (format!("the pin of {one}"), "does"),
            [first, second] => (format!("the pins of {first} and {second}"), "do"),
            [rest @ .., last] => (format!("the pins of {}, and {last}", rest.join(", ")), "do"),
            [] => continue,
        };
        out.push_str(&format!(
            "topside: {subject} {verb} not evaluate: {}\n",
            error.get("message").text()
        ));
    }
    out
}

/// Whether a value is the mark of a value that threw when the query
/// forced it, which `plainOf` writes.
pub fn is_error(json: &Json) -> bool {
    json.get("__topside").as_str() == Some("error")
}

// ---------------------------------------------------------------- exports

/// `export list`: each name of the export record, in the order the
/// query gives, the names in `configurations` first. A name is followed
/// by the manifest it came from, then its notes and code, and, for a
/// name in an output derived from `configurations`, the path there it
/// is derived from.
pub fn exports(ctx: &Ctx, data: &Json) -> String {
    let record = data.get("exportRecord");
    if record.is_null() {
        return format!(
            "{}\n  (no export record)\n",
            heading(ctx, data.get("manifest"))
        );
    }
    let projects = data.get("projects");
    let entries: Vec<(String, &Json)> = record
        .as_array()
        .iter()
        .map(|entry| (published_path(entry), entry))
        .collect();
    let width = entries
        .iter()
        .map(|(n, _)| n.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (name, entry) in entries {
        let pad = width - name.chars().count();
        out.push_str(&format!(
            "{name}{}   from {}\n",
            " ".repeat(pad),
            name_path_text(ctx, entry.at(&["from", "namePath"]))
        ));
        for note in entry.get("notes").strings() {
            out.push_str(&format!("  {note}\n"));
        }
        for code in entry.get("code").as_array() {
            out.push_str(&format!("  code: {}\n", position(projects, code)));
        }
        if let Some(source) = derived_from(entry) {
            out.push_str(&format!("  derived from {source}\n"));
        }
    }
    if out.is_empty() {
        out.push_str("(nothing exported)\n");
    }
    out
}

// ---------------------------------------------------------------- history

#[derive(PartialEq, Clone)]
struct Key {
    ty: String,
    path: Json,
}

fn key_of(event: &Json) -> Key {
    Key {
        ty: event.get("type").text(),
        path: event.get("manifest").clone(),
    }
}

/// Whether the name path `path` is of a configuration nested in the
/// configuration at `base`.
fn is_inside(path: &Json, base: &Json) -> bool {
    let (p, b) = (path.as_array(), base.as_array());
    p.len() > b.len() && p[..b.len()] == *b
}

pub fn history(_ctx: &Ctx, data: &Json, options: &HistoryOptions) -> String {
    let events = data.get("events").as_array();
    let this = data.get("self");
    let self_key = Key {
        ty: this.get("type").text(),
        path: this.get("namePath").clone(),
    };
    // The blocks to print, each a key and its heading.
    let mut blocks: Vec<(Key, String)> = Vec::new();
    if options.ancestors {
        for a in data.get("ancestors").as_array() {
            blocks.push((
                Key {
                    ty: a.get("type").text(),
                    path: a.get("namePath").clone(),
                },
                short(a.get("manifest")),
            ));
        }
    }
    blocks.push((self_key.clone(), short(this.get("manifest"))));
    if options.recursive {
        for event in events {
            let key = key_of(event);
            if is_inside(&key.path, &self_key.path) && !blocks.iter().any(|(k, _)| *k == key) {
                let heading = short_name_path(&key.path, &key.ty);
                blocks.push((key, heading));
            }
        }
    }
    let mut out = String::new();
    for (key, title) in blocks {
        let block: Vec<&Json> = events
            .iter()
            .filter(|e| key_of(e) == key)
            .filter(|e| {
                options
                    .operation
                    .as_ref()
                    .is_none_or(|op| e.get("operation").as_str() == Some(op))
            })
            .collect();
        if block.is_empty() && key != self_key {
            continue;
        }
        out.push_str(&title);
        out.push('\n');
        if block.is_empty() {
            out.push_str("  (no events)\n");
            continue;
        }
        let mut operations: Vec<String> = Vec::new();
        for e in &block {
            let op = e.get("operation").text();
            if !operations.contains(&op) {
                operations.push(op);
            }
        }
        for op in operations {
            out.push_str(&format!("  {op}\n"));
            let rows: Vec<Vec<String>> = block
                .iter()
                .filter(|e| e.get("operation").as_str() == Some(op.as_str()))
                .map(|e| {
                    let key = e.get("key").as_str();
                    let mut row = vec![event_key(&op, key), origin(e.get("origin"))];
                    if let Some(note) = event_annotation(&op, key) {
                        row.push(note.to_string());
                    }
                    row
                })
                .collect();
            out.push_str(&table(&rows, 4));
        }
    }
    out
}

// ---------------------------------------------------------------- selections

pub fn selections(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    let mut rows = Vec::new();
    let lib_imports = data.get("libOverlayImports");
    if !lib_imports.is_null() {
        rows.push(vec![
            "libOverlayImports".to_string(),
            nix::value_short(lib_imports, 100),
        ]);
    }
    let imports = data.get("moduleImports");
    if imports.is_null() {
        rows.push(vec![
            "moduleImports".to_string(),
            "(none: this configuration selects no modules from a class)".to_string(),
        ]);
    } else {
        let selected: Vec<String> = imports
            .get("selected")
            .as_array()
            .iter()
            .map(|k| {
                k.as_str()
                    .map(registry_key)
                    .unwrap_or("«not registered»".into())
            })
            .collect();
        let mut row = vec![
            "moduleImports".to_string(),
            imports.get("act").text(),
            if selected.is_empty() {
                "(none)".to_string()
            } else {
                selected.join(" ")
            },
        ];
        let p = imports.get("position");
        if !p.is_null() {
            row.push(position(&Json::Null, p));
        }
        rows.push(row);
    }
    out.push_str(&table(&rows, 2));
    if !imports.is_null() {
        out.push_str("  default selection here\n");
        let rows: Vec<Vec<String>> = imports
            .get("default")
            .as_array()
            .iter()
            .map(|entry| {
                let key = entry
                    .get("key")
                    .as_str()
                    .map(registry_key)
                    .unwrap_or("«not registered»".into());
                if entry.get("level").is_null() {
                    vec![key, "the registry entry named default".to_string()]
                } else {
                    vec![
                        key,
                        format!("from {}", name_path_text(ctx, entry.get("level"))),
                        position_file(&Json::Null, entry),
                    ]
                }
            })
            .collect();
        if rows.is_empty() {
            out.push_str("    (none)\n");
        } else {
            out.push_str(&table(&rows, 4));
        }
    }
    out.push_str("  added above, by class\n");
    let mut rows = Vec::new();
    for (class, entries) in data.get("defaultModuleImports").members() {
        for entry in entries.as_array() {
            let option = if entry.get("nearest").as_bool() == Some(true) {
                "caisson.forNearestChildren"
            } else if entry.get("direct").as_bool() == Some(true) {
                "caisson.forDirectChildren"
            } else {
                "caisson.forChildren"
            };
            rows.push(vec![
                class.clone(),
                format!("from {}", name_path_text(ctx, entry.get("level"))),
                position_file(&Json::Null, entry),
                format!("through {option}"),
            ]);
        }
    }
    if rows.is_empty() {
        out.push_str("    (none)\n");
    } else {
        out.push_str(&table(&rows, 4));
    }
    out.push_str("  added to the defaults of its descendants\n");
    let mut rows = Vec::new();
    for (field, option) in [
        ("addedForChildren", "caisson.forChildren"),
        ("addedForNearestChildren", "caisson.forNearestChildren"),
        ("addedForDirectChildren", "caisson.forDirectChildren"),
    ] {
        for (class, entries) in data.get(field).members() {
            for entry in entries.as_array() {
                rows.push(vec![
                    class.clone(),
                    position_file(&Json::Null, entry),
                    format!("through {option}"),
                ]);
            }
        }
    }
    if rows.is_empty() {
        out.push_str("    (none)\n");
    } else {
        out.push_str(&table(&rows, 4));
    }
    out
}

// ---------------------------------------------------------------- ecosystems

pub fn ecosystems(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    let pins = data.get("pins");
    let mut rows = Vec::new();
    let mut libraries = Vec::new();
    for (name, e) in data.get("ecosystems").members() {
        let source = e.get("source").as_str();
        let pin = source.map(|s| pins.get(s)).unwrap_or(&Json::Null);
        let from = match e.get("from").as_str() {
            Some("ecosystemSrc") => "ecosystemSrc of this configuration".to_string(),
            Some("defaultEcosystemSrc") => format!(
                "root default, {}",
                nix::attr_path(&["defaultEcosystemSrc", name.as_str()])
            ),
            Some("dependencies") => "the dependency of that name".to_string(),
            other => other.unwrap_or("(unrecorded)").to_string(),
        };
        let mut row = vec![
            nix::escape_identifier(name),
            source
                .map(nix::escape_identifier)
                .unwrap_or("(built by the selection)".into()),
            match pin.get("rev").as_str() {
                Some(rev) => format!("rev {rev}"),
                None if is_error(pin.get("rev")) => "«error»".to_string(),
                None => "(no pin)".to_string(),
            },
            from,
        ];
        if pin.get("overridden").as_bool() == Some(true) {
            row.push("(overridden)".to_string());
        } else if is_error(pin.get("overridden")) {
            row.push("(overridden «error»)".to_string());
        }
        rows.push(row);
        if e.has("libraries") {
            libraries.push((
                name.clone(),
                words(&strings(e.get("libraries")), usize::MAX),
            ));
        }
    }
    if rows.is_empty() {
        out.push_str("  (none recorded)\n");
    } else {
        out.push_str(&table(&rows, 2));
    }
    for (name, list) in libraries {
        out.push_str(&format!("  the package-set libraries of {name}: {list}\n"));
    }
    out
}

// ------------------------------------------------------------------- tags

/// The tags of a child, joined by two spaces, or a mark that it has none
/// or that its manifest records no declaration (null).
fn tag_words(tags: &Json) -> String {
    if tags.is_null() {
        return "(no declaration)".to_string();
    }
    let tags = strings(tags);
    if tags.is_empty() {
        "(no tags)".to_string()
    } else {
        tags.join("  ")
    }
}

pub fn tags(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    let mut rows = Vec::new();
    for (integration, children) in data.get("children").members() {
        for (name, entry) in children.members() {
            let child = format!(
                "{} {}",
                nix::escape_identifier(integration),
                nix::escape_identifier(name)
            );
            if entry.get("declared").as_bool() == Some(false) {
                rows.push(vec![child, "(no declaration)".to_string()]);
            } else if entry.has("systems") {
                for (system, tags) in entry.get("systems").members() {
                    rows.push(vec![format!("{child} ({system})"), tag_words(tags)]);
                }
            } else {
                rows.push(vec![child, tag_words(entry.get("tags"))]);
            }
        }
    }
    if rows.is_empty() {
        out.push_str("  (no child configurations)\n");
    } else {
        out.push_str(&table(&rows, 2));
    }
    out
}

// --------------------------------------------------------------- profiles

/// What sets a profile, in words: the activation of the configuration,
/// or a switch to the NixOS, nix-darwin, or system-manager configuration
/// above it. caisson records a switch as the `setBy` value
/// `systemConfiguration`.
fn set_by_text(set_by: &str, system_configuration: &Json) -> String {
    match set_by {
        "activation" => "the activation".to_string(),
        "systemConfiguration" if !system_configuration.is_null() => {
            format!("a switch of {}", short(system_configuration))
        }
        "systemConfiguration" => "a switch of the configuration above".to_string(),
        other => other.to_string(),
    }
}

pub fn profiles(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    out.push_str(&format!(
        "  activated by   {}\n",
        data.get("activate").text()
    ));
    let system_configuration = data.get("systemConfiguration");
    let mut rows = vec![vec![
        "profile".to_string(),
        "set by".to_string(),
        "path".to_string(),
    ]];
    let mut holds = Vec::new();
    for (name, profile) in data.get("profiles").members() {
        rows.push(vec![
            nix::escape_identifier(name),
            set_by_text(&profile.get("setBy").text(), system_configuration),
            profile.get("path").text(),
        ]);
        holds.push(vec![
            nix::escape_identifier(name),
            profile.get("holds").text(),
        ]);
    }
    if holds.is_empty() {
        out.push_str("  (no profiles)\n");
        return out;
    }
    out.push_str(&table(&rows, 2));
    out.push_str("  what each holds once the configuration is applied\n");
    out.push_str(&table(&holds, 4));
    out
}

// ---------------------------------------------------------------- pkgsets

pub fn pkgsets(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    let selected = data.get("pkgSet");
    let selected_name = selected.get("name").as_str();
    let mut rows = Vec::new();
    for (name, config) in data.get("pkgSets").members() {
        let overlays = strings(config.get("overlays"));
        let mut row = vec![
            nix::attr_path(&["pkgSets", name.as_str()]),
            format!("systems {}", words(&strings(config.get("systems")), 8)),
            format!(
                "overlays {}",
                if overlays.is_empty() {
                    "(none)".to_string()
                } else {
                    overlays.join(" ")
                }
            ),
        ];
        if selected_name == Some(name.as_str()) {
            let level = selected.get("level");
            row.push(if level.is_null() {
                "selected (the default, since nothing selects)".to_string()
            } else {
                format!("selected by {}", level_text(level))
            });
        }
        rows.push(row);
    }
    if rows.is_empty() {
        out.push_str("  (no package configs)\n");
    } else {
        out.push_str(&table(&rows, 2));
    }
    if selected.is_null() {
        out.push_str("  selects no package set\n");
    } else if selected_name.is_none_or(|n| !data.get("pkgSets").has(n)) {
        out.push_str(&format!("  runs on {}\n", pkg_set_text(selected)));
    }
    out
}

// ---------------------------------------------------------------- namespace

pub fn namespace(ctx: &Ctx, data: &Json) -> String {
    let mut out = format!("{}\n", heading(ctx, data.get("manifest")));
    let namespaces = data.get("namespaces");
    let mut rows = Vec::new();
    let mut values = Vec::new();
    for (name, names) in namespaces.get("caisson").members() {
        if names.is_null() {
            values.push(nix::escape_identifier(name));
        } else {
            let list: Vec<String> = names
                .strings()
                .into_iter()
                .map(nix::escape_identifier)
                .collect();
            rows.push(vec![
                nix::attr_path(&["lib", "caisson", name.as_str()]),
                if list.is_empty() {
                    "(none)".to_string()
                } else {
                    list.join("  ")
                },
            ]);
        }
    }
    if !values.is_empty() {
        rows.push(vec![
            "lib.caisson".to_string(),
            format!(
                "{}   (values that are not attribute sets)",
                values.join("  ")
            ),
        ]);
    }
    let core: Vec<String> = namespaces
        .get("caisson-core")
        .strings()
        .into_iter()
        .map(nix::escape_identifier)
        .collect();
    rows.push(vec!["lib.caisson-core".to_string(), core.join("  ")]);
    out.push_str(&table(&rows, 2));
    out
}

// ---------------------------------------------------------------- options

pub fn options(data: &Json) -> String {
    let projects = data.get("projects");
    let events = data.get("events");
    let holders = data.get("holders");
    let rows: Vec<Vec<String>> = data
        .get("options")
        .as_array()
        .iter()
        .map(|o| {
            let ty = o.get("type").text();
            let ty = if ty.chars().count() > 40 {
                format!("{}…", ty.chars().take(40).collect::<String>())
            } else {
                ty
            };
            let declarations = o.get("declarations").as_array();
            let mut row = vec![nix::option_path(&o.get("loc").strings()), ty];
            if let Some(first) = declarations.first() {
                let mut place = position(projects, &without_column(first));
                if declarations.len() > 1 {
                    place.push_str(&format!(" (+{})", declarations.len() - 1));
                }
                row.push(place);
                row.push(
                    tag_of(events, holders, projects, &first.get("file").text())
                        .unwrap_or_default(),
                );
            }
            row
        })
        .collect();
    if rows.is_empty() {
        return "(no options match)\n".to_string();
    }
    table(&rows, 0)
}

fn without_column(p: &Json) -> Json {
    Json::Object(
        p.members()
            .iter()
            .filter(|(k, _)| k != "column")
            .cloned()
            .collect(),
    )
}

// ---------------------------------------------------------------- option

/// A labelled line of `option`, the text in a separate column, with
/// the lines of a multi-line text one under another.
fn labelled(label: &str, text: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        let lead = if i == 0 { label } else { "" };
        out.push_str(format!("  {lead:<9}  {line}").trim_end());
        out.push('\n');
    }
    if out.is_empty() {
        out.push_str(&format!("  {label}\n"));
    }
    out
}

fn documented(text: &Json) -> String {
    if let Some(literal) = text.get("literal").as_str() {
        literal.trim_end().to_string()
    } else if let Some(markdown) = text.get("markdown").as_str() {
        markdown.trim_end().to_string()
    } else {
        nix::value_short(text.get("value"), 100)
    }
}

pub fn option(ctx: &Ctx, data: &Json) -> String {
    let projects = data.get("projects");
    let events = data.get("events");
    let holders = data.get("holders");
    let mut out = format!(
        "{}  in {}\n",
        nix::attr_path(&data.get("path").strings()),
        path_text(ctx, data.get("manifest"))
    );
    out.push_str(&labelled("type", &data.get("type").text()));
    let default = data.get("default");
    out.push_str(&labelled(
        "default",
        &if default.is_null() {
            "(none)".to_string()
        } else {
            documented(default)
        },
    ));
    let example = data.get("example");
    if !example.is_null() {
        out.push_str(&labelled("example", &documented(example)));
    }
    if let Some(description) = data.get("description").as_str() {
        for line in description.trim_end().lines() {
            out.push_str(format!("  {line}").trim_end());
            out.push('\n');
        }
    }
    let value = data.get("value");
    let value_text = if data.get("isDefined").as_bool() == Some(false) {
        "(not defined)".to_string()
    } else if value.is_null()
        && data.get("isDefined").is_null()
        && data.get("crossed").as_array().is_empty()
    {
        "(not evaluated)".to_string()
    } else {
        nix::value_short(value, 120)
    };
    out.push_str(&labelled("value", &value_text));
    out.push_str("  declared\n");
    let rows: Vec<Vec<String>> = data
        .get("declarations")
        .as_array()
        .iter()
        .map(|d| {
            vec![
                position(projects, d),
                tag_of(events, holders, projects, &d.get("file").text()).unwrap_or_default(),
            ]
        })
        .collect();
    if rows.is_empty() {
        out.push_str("    (no declaration recorded)\n");
    } else {
        out.push_str(&table(&rows, 4));
    }
    let crossed = data.get("crossed").as_array();
    if let Some(through) = crossed.last() {
        let option = nix::option_path(&through.strings());
        let manifest = data.get("manifest");
        let at = match manifest.get("kind").as_str() {
            Some("path") => nix::attr_path(&manifest.get("path").strings()),
            _ => ".".to_string(),
        };
        out.push_str(&format!(
            "  defined in the submodules of {option}, whose definitions this declaration does not hold; `option show {at} {option}` prints them\n"
        ));
        return out;
    }
    let priority = data.get("highestPrio");
    let names: Vec<String> = data
        .get("priorityNames")
        .as_array()
        .iter()
        .filter(|n| n.get("priority") == priority)
        .map(|n| n.get("name").text())
        .collect();
    let priority_text = if names.is_empty() {
        priority.text()
    } else {
        format!("{} ({})", priority.text(), names.join(", "))
    };
    let definitions = data.get("definitions").as_array();
    if definitions.is_empty() {
        out.push_str("  defined nowhere\n");
        return out;
    }
    out.push_str(&format!("  defined, highest priority {priority_text}\n"));
    let rows: Vec<Vec<String>> = definitions
        .iter()
        .map(|d| {
            let file = d.get("file").text();
            vec![
                nix::value_short(d.get("value"), 60),
                located(projects, &file),
                tag_of(events, holders, projects, &file).unwrap_or_default(),
            ]
        })
        .collect();
    out.push_str(&table(&rows, 4));
    out
}

// ---------------------------------------------------------------- package

pub fn package(ctx: &Ctx, data: &Json, path: &[String]) -> Result<String, String> {
    let projects = data.get("projects");
    let set_path = path_text(ctx, data.get("manifest"));
    let attr = nix::attr_path(path);
    let drv = data.get("drvPath");
    if drv.is_null() {
        return Err(format!("topside: {attr} in {set_path} is not a derivation"));
    }
    if data.get("tracedDrvPath") != drv {
        return Err(format!(
            "topside: {attr} differs between the set and its traced evaluation ({} against {}), so the trace is not of this package; topside prints no chain for it",
            drv.text(),
            data.get("tracedDrvPath").text()
        ));
    }
    let chain = data.get("chain").as_array();
    if chain.is_empty() {
        return Err(format!(
            "topside: {attr} in {set_path} carries no trace: no traced callPackage of the set made it"
        ));
    }
    let mut out = format!("{attr}  in {set_path}\n");
    out.push_str(&table(&[vec!["drvPath".to_string(), drv.text()]], 2));
    out.push_str("  made by\n");
    let mut rows = Vec::new();
    let mut bottom = None;
    for step in chain {
        let name = step.get("step").text();
        let place = if step.get("position").is_null() {
            "(no position)".to_string()
        } else {
            position(projects, step.get("position"))
        };
        if name == "callPackage" {
            let set = step.get("set");
            let from_set = nix::attr_path(&[
                "pkgSets",
                &set.get("config").text(),
                "children",
                "nixpkgs",
                &set.get("system").text(),
            ]);
            let file = match step.get("file").as_str() {
                Some(file) => located(projects, file),
                None => "(a function, not a file)".to_string(),
            };
            let mut row = vec![name, file, format!("in {from_set}")];
            if !step.get("position").is_null() {
                row.push(format!("called at {place}"));
            }
            rows.push(row);
            bottom = Some(step);
        } else {
            let touched = match step.get("touched") {
                Json::Null => "(a function)".to_string(),
                t if t.as_array().is_empty() => "(none)".to_string(),
                t => strings(t).join(" "),
            };
            rows.push(vec![name, place, touched]);
        }
    }
    out.push_str(&table(&rows, 4));
    if let Some(step) = bottom {
        let resolved = strings(step.get("resolved"));
        let passed = strings(step.get("touched"));
        out.push_str(&table(
            &[
                vec![
                    "from its scope".to_string(),
                    if resolved.is_empty() {
                        "(none)".to_string()
                    } else {
                        resolved.join(" ")
                    },
                ],
                vec![
                    "passed".to_string(),
                    if passed.is_empty() {
                        "(none)".to_string()
                    } else {
                        passed.join(" ")
                    },
                ],
            ],
            6,
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_keys_are_attribute_paths() {
        assert_eq!(
            registry_key("modules.nixos.caisson/default"),
            "modules.nixos.\"caisson/default\""
        );
        assert_eq!(registry_key("configs.nixos.laptop"), "configs.nixos.laptop");
        assert_eq!(
            registry_key("libOverlays.caisson-core/attrsets"),
            "libOverlays.\"caisson-core/attrsets\""
        );
        assert_eq!(registry_key("pkgSets.default"), "pkgSets.default");
    }

    #[test]
    fn event_keys_follow_what_they_name() {
        assert_eq!(event_key("declaration", Some("nixos")), "nixos");
        assert_eq!(
            event_key("declaration", Some("caisson.nixos.pkgSet")),
            "caisson.nixos.pkgSet"
        );
        assert_eq!(event_key("declaration", Some("inline/4")), "«inline 4»");
        assert_eq!(
            event_key("declaration", Some("configs/nixos/laptop")),
            "./configs/nixos/laptop"
        );
        assert_eq!(
            event_key("declaration", Some("../../nixos/laptop")),
            "../../nixos/laptop"
        );
        assert_eq!(
            event_key("layer", Some("caisson-core/attrsets")),
            "\"caisson-core/attrsets\""
        );
        assert_eq!(event_key("declaration", None), "«no key»");
    }

    #[test]
    fn files_print_by_project() {
        let projects = crate::json::parse(
            r#"[{"name":"nixpkgs","prefix":"/nix/store/aaa-source"},{"name":"caisson","prefix":"/nix/store/bbb-source"}]"#,
        )
        .unwrap();
        assert_eq!(
            located(&projects, "/nix/store/aaa-source/lib/x.nix"),
            "nixpkgs: lib/x.nix"
        );
        assert_eq!(
            located(&projects, "/nix/store/bbb-sourcex/y"),
            "/nix/store/bbb-sourcex/y"
        );
        assert_eq!(located(&projects, "/etc/z"), "/etc/z");
    }

    // A file that no event's file or directory contains is tagged with
    // the event whose module imports it, the one with the fewest files.
    #[test]
    fn a_file_is_tagged_with_the_event_whose_module_imports_it() {
        let projects =
            crate::json::parse(r#"[{"name":"caisson","prefix":"/nix/store/bbb-source"}]"#).unwrap();
        let events = crate::json::parse(
            r#"[
              {"operation":"declaration","key":"caisson.homeManager","origin":{"project":"caisson","file":"modules/homeManager/core"}},
              {"operation":"declaration","key":"caisson.outer","origin":{"project":"caisson","file":"modules/outer"}}
            ]"#,
        )
        .unwrap();
        let holders = crate::json::parse(
            r#"[
              {"key":"caisson.outer","files":["/nix/store/bbb-source/modules/outer","/nix/store/bbb-source/modules/homeManager/core","/nix/store/bbb-source/modules/generic/caisson/checks.nix"]},
              {"key":"caisson.homeManager","files":["/nix/store/bbb-source/modules/homeManager/core","/nix/store/bbb-source/modules/generic/caisson/checks.nix"]}
            ]"#,
        )
        .unwrap();
        let generic = "/nix/store/bbb-source/modules/generic/caisson/checks.nix";
        assert_eq!(
            tag_of(&events, &holders, &projects, generic).as_deref(),
            Some("caisson.homeManager")
        );
        assert_eq!(tag_of(&events, &Json::Null, &projects, generic), None);
        assert_eq!(
            tag_of(
                &events,
                &holders,
                &projects,
                "/nix/store/bbb-source/modules/outer/x.nix"
            )
            .as_deref(),
            Some("caisson.outer")
        );
    }

    #[test]
    fn positions_print_by_their_project() {
        let projects =
            crate::json::parse(r#"[{"name":"caisson","prefix":"/nix/store/bbb-source"}]"#).unwrap();
        let named = crate::json::parse(
            r#"{"project":"caisson","file":"lib-overlays/nixos/default.nix","line":12}"#,
        )
        .unwrap();
        assert_eq!(
            position(&projects, &named),
            "caisson: lib-overlays/nixos/default.nix:12"
        );
        let unknown =
            crate::json::parse(r#"{"project":null,"file":"configs/x.nix","line":null}"#).unwrap();
        assert_eq!(position(&projects, &unknown), "configs/x.nix");
        // A position from a caisson that writes no project, placed by
        // its store path.
        let older = crate::json::parse(
            r#"{"file":"/nix/store/bbb-source/lib-overlays/nixos/default.nix","line":12}"#,
        )
        .unwrap();
        assert_eq!(
            position(&projects, &older),
            "caisson: lib-overlays/nixos/default.nix:12"
        );
    }

    #[test]
    fn tables_align_columns() {
        let rows = vec![
            vec!["a".to_string(), "bb".to_string(), "c".to_string()],
            vec!["aaa".to_string(), "b".to_string()],
        ];
        assert_eq!(table(&rows, 2), "  a     bb   c\n  aaa   b\n");
    }

    /// Each capture in tests/data, which `tests/golden.sh --update` writes
    /// from the fixture: `<case>.args` holds the noun, the verb, and the
    /// arguments of the command,
    /// `<case>.json` what the query returned, and `<case>.txt` the text
    /// topside printed for it. `top` holds the reference the top configuration printed.
    #[test]
    fn captured_data_formats_as_captured() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let top = std::fs::read_to_string(dir.join("top")).expect("tests/data/top");
        let ctx = Ctx {
            top: top.trim().to_string(),
        };
        let mut cases: Vec<_> = std::fs::read_dir(&dir)
            .expect("tests/data")
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                (path.extension()? == "args").then_some(path)
            })
            .collect();
        cases.sort();
        let mut formatted = 0;
        for case in &cases {
            let args = std::fs::read_to_string(case).unwrap();
            let words: Vec<&str> = args.lines().collect();
            let spec = crate::COMMANDS
                .iter()
                .find(|spec| spec.noun == words[0] && spec.verb == words[1])
                .unwrap_or_else(|| {
                    panic!("{}: no command {} {}", case.display(), words[0], words[1])
                });
            let key = spec.key;
            if key == "value" {
                continue;
            }
            let mut options = HistoryOptions::default();
            let mut positional = Vec::new();
            let mut rest = words[2..].iter();
            while let Some(word) = rest.next() {
                match *word {
                    "--ancestors" => options.ancestors = true,
                    "--recursive" => options.recursive = true,
                    "--paths" => options.paths = true,
                    "--operation" => options.operation = rest.next().map(|s| s.to_string()),
                    other => positional.push(other),
                }
            }
            let path = match positional.get(1) {
                Some(text) if key == "package" => nix::parse_attr_path(text).unwrap(),
                _ => Vec::new(),
            };
            let data =
                crate::json::parse(&std::fs::read_to_string(case.with_extension("json")).unwrap())
                    .unwrap();
            let expected = std::fs::read_to_string(case.with_extension("txt")).unwrap();
            // A case read from another top configuration, such as tests/shapes.nix,
            // records how that top configuration prints beside its capture.
            let own_top = std::fs::read_to_string(case.with_extension("top")).ok();
            let case_ctx = match own_top {
                Some(text) => Ctx {
                    top: text.trim().to_string(),
                },
                None => Ctx {
                    top: ctx.top.clone(),
                },
            };
            let text = render(&case_ctx, key, &data, &options, &path).unwrap();
            assert_eq!(text, expected, "{}", case.display());
            formatted += 1;
        }
        assert!(formatted >= 10, "only {formatted} captures in tests/data");
    }

    #[test]
    fn name_paths_are_manifest_paths() {
        let path = crate::json::parse(
            r#"[{"type":"system","name":"x86_64-linux"},{"type":"home-manager","name":"a@b"}]"#,
        )
        .unwrap();
        assert_eq!(
            nix::attr_path(&name_path_manifest_path(&path)),
            "children.system.x86_64-linux.children.home-manager.\"a@b\""
        );
    }

    #[test]
    fn a_library_without_a_root_prints_no_root() {
        let data =
            crate::json::parse(r#"{"name":"probe","root":null,"dependencies":{},"errors":[]}"#)
                .unwrap();
        let text = dependencies(&data);
        assert_eq!(
            text.lines().nth(1),
            Some("root   probe   (no root)"),
            "{text}"
        );
    }
}
