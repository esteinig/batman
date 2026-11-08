// SPDX-License-Identifier: AGPL-3.0-or-later
//! The medtrace register under `compliance/`: loading items and generating the book pages
//! `docs/src/requirements.md` and `docs/src/risk.md` from them.
//!
//! Items use a plain TOML subset: `key = "string"`, `key = """multi-line"""`,
//! `key = ["a", "b"]`, `[table]` headers and `#` comments. That keeps xtask free of dependencies.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

/// Register directory, relative to the workspace root.
pub(crate) const REGISTER: &str = "compliance";
const REQUIREMENTS_PAGE: &str = "docs/src/requirements.md";
const RISK_PAGE: &str = "docs/src/risk.md";

/// A value of the TOML subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    /// A string.
    Str(String),
    /// An array of strings.
    List(Vec<String>),
    /// Anything else, kept as written (numbers, booleans).
    Raw(String),
}

/// One register item.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) status: String,
    pub(crate) file: PathBuf,
    /// Every key, with table keys as `table.key`.
    pub(crate) fields: BTreeMap<String, Value>,
}

impl Item {
    /// A string field, or "".
    pub(crate) fn str(&self, key: &str) -> &str {
        match self.fields.get(key) {
            Some(Value::Str(s) | Value::Raw(s)) => s,
            _ => "",
        }
    }

    /// A list field (a single string counts as a one-element list).
    pub(crate) fn list(&self, key: &str) -> Vec<String> {
        match self.fields.get(key) {
            Some(Value::List(v)) => v.clone(),
            Some(Value::Str(s)) if !s.is_empty() => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    /// Targets of the link `rel` in `[links]`.
    pub(crate) fn links(&self, rel: &str) -> Vec<String> {
        self.list(&format!("links.{rel}"))
    }
}

/// Parses the TOML subset into `table.key` → value.
pub(crate) fn parse(text: &str) -> std::result::Result<BTreeMap<String, Value>, String> {
    let mut fields = BTreeMap::new();
    let mut table = String::new();
    let mut lines = text.lines().enumerate();
    while let Some((n, raw)) = lines.next() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            name.trim().clone_into(&mut table);
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: expected key = value", n + 1))?;
        let key = key.trim();
        let full = if table.is_empty() {
            key.to_owned()
        } else {
            format!("{table}.{key}")
        };
        let value = value.trim();
        let parsed = if let Some(rest) = value.strip_prefix("\"\"\"") {
            let mut body = String::new();
            let mut current = rest.to_owned();
            loop {
                if let Some(end) = current.find("\"\"\"") {
                    body.push_str(&current[..end]);
                    break;
                }
                body.push_str(&current);
                body.push('\n');
                lines
                    .next()
                    .ok_or_else(|| format!("line {}: unterminated \"\"\" string", n + 1))?
                    .1
                    .clone_into(&mut current);
            }
            Value::Str(unescape(body.trim_matches('\n')))
        } else if value.starts_with('"') {
            Value::Str(unescape(
                &string_literal(value).ok_or_else(|| format!("line {}: bad string", n + 1))?,
            ))
        } else if let Some(inner) = value.strip_prefix('[').and_then(|v| {
            let v = v.split(" #").next().unwrap_or(v).trim_end();
            v.strip_suffix(']')
        }) {
            let mut items = Vec::new();
            let mut rest = inner.trim();
            while !rest.is_empty() {
                let lit = string_literal(rest)
                    .ok_or_else(|| format!("line {}: arrays hold strings only", n + 1))?;
                items.push(unescape(&lit));
                rest = rest[lit.len() + 2..].trim_start();
                rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
            }
            Value::List(items)
        } else {
            Value::Raw(value.split('#').next().unwrap_or("").trim().to_owned())
        };
        fields.insert(full, parsed);
    }
    Ok(fields)
}

/// The raw content of the string literal at the start of `s` (without quotes, still escaped).
fn string_literal(s: &str) -> Option<String> {
    let body = s.strip_prefix('"')?;
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        match (escaped, c) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '"') => return Some(body[..i].to_owned()),
            _ => {}
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\\\", "\\")
}

/// Loads every item under `root/compliance`, sorted by ID.
pub(crate) fn load(root: &Path) -> Result<Vec<Item>> {
    let mut files = Vec::new();
    collect(&root.join(REGISTER), &mut files)?;
    let mut items = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let fields = parse(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        let get = |k: &str| match fields.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            _ => Err(format!("{}: missing string field {k}", file.display())),
        };
        let item = Item {
            id: get("id")?,
            kind: get("kind")?,
            title: get("title")?,
            status: get("status")?,
            file: file.strip_prefix(root).unwrap_or(&file).to_path_buf(),
            fields,
        };
        items.push(item);
    }
    items.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(pair) = items.windows(2).find(|w| w[0].id == w[1].id) {
        return Err(format!(
            "duplicate register ID {} ({} and {})",
            pair[0].id,
            pair[0].file.display(),
            pair[1].file.display()
        ));
    }
    Ok(items)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "toml") {
            out.push(path);
        }
    }
    Ok(())
}

/// `cargo xtask register [--check]`: regenerates the book pages from the register, or checks
/// that they are current.
pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("usage: cargo xtask register [--check]".into()),
    };
    let items = load(root)?;
    let pages = [
        (REQUIREMENTS_PAGE, requirements_page(&items)),
        (RISK_PAGE, risk_page(&items)),
    ];
    let mut stale = Vec::new();
    for (path, content) in pages {
        let file = root.join(path);
        let current = fs::read_to_string(&file).unwrap_or_default();
        if current == content {
            continue;
        }
        if check {
            stale.push(path);
        } else {
            fs::write(&file, content).map_err(|e| format!("cannot write {path}: {e}"))?;
            println!("register: wrote {path}");
        }
    }
    if stale.is_empty() {
        println!("register: {} items, book pages current", items.len());
        Ok(())
    } else {
        Err(format!(
            "{} out of date with compliance/; run `cargo xtask register`",
            stale.join(", ")
        ))
    }
}

fn of_kind<'a>(items: &'a [Item], kind: &str) -> Vec<&'a Item> {
    items.iter().filter(|i| i.kind == kind).collect()
}

fn cell(s: &str) -> String {
    s.replace('\n', " ").replace('|', "\\|")
}

fn requirements_page(items: &[Item]) -> String {
    let mut out = String::from(
        "<!-- Generated from compliance/ by `cargo xtask register`; do not edit. -->\n\n\
         # Requirements\n\n\
         The medtrace register in `compliance/` is the source of these tables. Code that \
         implements a requirement is tagged `/// Implements: <ID>`; tests that verify it are \
         tagged `/// Verifies: <ID>`. See [Compliance](developer-guide/compliance.md).\n\n\
         ## Software items\n\n\
         | ID | Item | Safety class | State | Paths |\n|---|---|---|---|---|\n",
    );
    for swi in of_kind(items, "swi") {
        let paths = swi.list("paths");
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            swi.id,
            cell(&swi.title),
            swi.str("safety_class"),
            swi.str("lifecycle"),
            if paths.is_empty() {
                "—".to_owned()
            } else {
                paths
                    .iter()
                    .map(|p| format!("`{p}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
    }
    out.push_str("\n## Software requirements\n\n");
    out.push_str("| ID | Requirement | Item | Source | Status |\n|---|---|---|---|---|\n");
    for srs in of_kind(items, "srs") {
        let _ = writeln!(
            out,
            "| {} | **{}.** {} | {} | {} | {} |",
            srs.id,
            cell(&srs.title),
            cell(srs.str("text")),
            srs.links("allocated-to").join(", "),
            cell(&srs.list("source").join(", ")),
            srs.status
        );
    }
    out
}

fn risk_page(items: &[Item]) -> String {
    let by_id: BTreeMap<&str, &Item> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    let mut out = String::from(
        "<!-- Generated from compliance/ by `cargo xtask register`; do not edit. -->\n\n\
         # Risk register\n\n\
         Hazards from the reporting plan (§10), each with its hazardous situation and the risk \
         control measure that addresses it. Severities are proposed; probabilities and the \
         acceptability of the residual risk are set in the laboratory's ISO 14971 risk \
         analysis.\n\n\
         | Hazard | Cause | Situation and harm | Severity | Control | State | Requirements |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for haz in of_kind(items, "haz") {
        for hs_id in haz.links("leads-to") {
            let Some(hs) = by_id.get(hs_id.as_str()) else {
                continue;
            };
            for rcm_id in hs.links("controlled-by") {
                let Some(rcm) = by_id.get(rcm_id.as_str()) else {
                    continue;
                };
                let srs = rcm.links("implemented-by");
                let _ = writeln!(
                    out,
                    "| {} {} | {} | {} {}: {} | {} | {} {}: {} | {} | {} |",
                    haz.id,
                    cell(&haz.title),
                    cell(haz.str("text").trim_start_matches("Cause: ")),
                    hs.id,
                    cell(&hs.title),
                    cell(hs.str("harm")),
                    hs.str("severity"),
                    rcm.id,
                    cell(&rcm.title),
                    cell(rcm.str("text")),
                    rcm.str("implementation"),
                    if srs.is_empty() {
                        "—".to_owned()
                    } else {
                        srs.join(", ")
                    }
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Value, parse};

    #[test]
    fn parses_the_register_subset() {
        let text = "id = \"SRS-A-001\" # comment\ntext = \"\"\"\nline \"one\"\nline two\n\"\"\"\n\
                    n = 3\n[links]\nallocated-to = [\"SWI-A\", \"SWI-B\"]\nnone = []\n";
        let f = parse(text).unwrap();
        assert_eq!(f["id"], Value::Str("SRS-A-001".into()));
        assert_eq!(f["text"], Value::Str("line \"one\"\nline two".into()));
        assert_eq!(f["n"], Value::Raw("3".into()));
        assert_eq!(
            f["links.allocated-to"],
            Value::List(vec!["SWI-A".into(), "SWI-B".into()])
        );
        assert_eq!(f["links.none"], Value::List(vec![]));
    }

    #[test]
    fn rejects_lines_outside_the_subset() {
        assert!(parse("just words\n").is_err());
        assert!(parse("x = [1, 2]\n").is_err());
        assert!(parse("x = \"\"\"\nnever closed\n").is_err());
    }
}
