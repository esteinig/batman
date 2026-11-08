// SPDX-License-Identifier: AGPL-3.0-or-later
//! Traceability: `cargo xtask trace [--junit FILE]... [--strict] [--release] [--builtin]`.
//!
//! With medtrace on `PATH` (or `MEDTRACE` naming the binary) this runs medtrace: scan, ingest
//! the nextest `JUnit` reports, write the matrix and apply the gate (`pr`, or `release` with
//! `--release`). Otherwise, or with `--builtin`, it applies the same checks itself from the
//! register in `compliance/` (see `medtrace.toml` `[check]`):
//!
//! - every test carries `/// Verifies: <SRS>` and every tag names a known requirement;
//! - every requirement has implementing code (`/// Implements:`), a verifying test and, when
//!   `JUnit` files are given, every one of its tests passed;
//! - every requirement is allocated to a software item, every link resolves to an item of the
//!   right kind, and every source file under `src/` belongs to exactly one active software item;
//! - with `--release`: every item is `approved` and every SOUP item is `reviewed`.
//!
//! Writes `target/traceability.md`. Without `--strict` problems are reported but do not fail.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;
use crate::register::{self, Item};

const OUTPUT: &str = "target/traceability.md";
const SOURCE_DIRS: [&str; 2] = ["src", "tests"];
const SKIP_DIRS: [&str; 1] = ["tests/fixtures"];

#[derive(Debug)]
struct TestFn {
    name: String,
    file: String,
    verifies: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Default)]
struct Options {
    junit: Vec<PathBuf>,
    strict: bool,
    release: bool,
    builtin: bool,
}

pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    let mut opts = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--strict" => opts.strict = true,
            "--release" => opts.release = true,
            "--builtin" => opts.builtin = true,
            "--junit" => opts
                .junit
                .push(root.join(iter.next().ok_or("--junit needs a file")?)),
            other => return Err(format!("trace: unknown argument {other}")),
        }
    }
    if !opts.builtin {
        if let Some(medtrace) = find_medtrace() {
            return with_medtrace(root, &medtrace, &opts);
        }
        println!(
            "trace: medtrace not found (set MEDTRACE or add it to PATH); using built-in checks"
        );
    }
    builtin(root, &opts)
}

/// The medtrace binary: `MEDTRACE`, or `medtrace` on `PATH`.
fn find_medtrace() -> Option<PathBuf> {
    if let Some(path) = env::var_os("MEDTRACE").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let name = if cfg!(windows) {
        "medtrace.exe"
    } else {
        "medtrace"
    };
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn with_medtrace(root: &Path, medtrace: &Path, opts: &Options) -> Result {
    let medtrace = |args: &[&str]| crate::run(Command::new(medtrace).args(args).current_dir(root));
    medtrace(&["scan"])?;
    let mut ingest: Vec<String> = vec!["ingest".into()];
    for file in &opts.junit {
        ingest.push("--junit".into());
        ingest.push(file.display().to_string());
    }
    if !opts.junit.is_empty() {
        medtrace(&ingest.iter().map(String::as_str).collect::<Vec<_>>())?;
    }
    medtrace(&["matrix", "--out", OUTPUT])?;
    if opts.strict {
        medtrace(&["gate", if opts.release { "release" } else { "pr" }])?;
    }
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "one linear pass: register, sources, tests, results, report"
)]
fn builtin(root: &Path, opts: &Options) -> Result {
    let items = register::load(root)?;
    let by_id: BTreeMap<&str, &Item> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    let mut problems = Vec::new();
    let mut warnings = Vec::new();

    check_links(&items, &by_id, &mut problems);
    let sources = rust_files(root, &root.join("src"))?;
    check_coverage(&items, &sources, &mut problems);

    let mut tests = Vec::new();
    let mut implements: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for dir in SOURCE_DIRS {
        for file in rust_files(root, &root.join(dir))? {
            let text = fs::read_to_string(root.join(&file)).map_err(|e| e.to_string())?;
            scan_file(&text, &file, &mut tests);
            for id in implements_tags(&text) {
                implements.entry(id).or_default().insert(file.clone());
            }
        }
    }
    for (id, files) in &implements {
        match by_id.get(id.as_str()) {
            Some(item) if item.kind == "srs" => {
                let allowed = allocated_paths(item, &by_id);
                for file in files {
                    if !allowed.iter().any(|p| covers(p, file)) {
                        warnings.push(format!(
                            "{id} is implemented in {file}, outside its allocated items"
                        ));
                    }
                }
            }
            _ => problems.push(format!(
                "Implements: names {id}, which is not a requirement ({})",
                files.iter().cloned().collect::<Vec<_>>().join(", ")
            )),
        }
    }

    let results = read_junit(&opts.junit)?;
    let mut by_requirement: BTreeMap<&str, Vec<&TestFn>> = BTreeMap::new();
    for test in &tests {
        if test.verifies.is_empty() {
            problems.push(format!("untagged test {} ({})", test.name, test.file));
        }
        for id in &test.verifies {
            match by_id.get(id.as_str()) {
                Some(item) if item.kind == "srs" => {
                    by_requirement.entry(&item.id).or_default().push(test);
                }
                _ => problems.push(format!(
                    "{} ({}) verifies {id}, which is not a requirement",
                    test.name, test.file
                )),
            }
        }
    }

    let mut report = String::from("# Traceability matrix\n\n");
    report.push_str(
        "| Requirement | Title | Item | Status | Implemented in | Tests | Result |\n\
         |---|---|---|---|---|---|---|\n",
    );
    let srs: Vec<&Item> = items.iter().filter(|i| i.kind == "srs").collect();
    for item in &srs {
        let id = item.id.as_str();
        let linked = by_requirement.get(id).map_or(&[][..], Vec::as_slice);
        let outcome = summarise(linked, &results, !opts.junit.is_empty());
        let code = implements
            .get(id)
            .map(|f| f.iter().cloned().collect::<Vec<_>>());
        if code.is_none() {
            problems.push(format!(
                "{id} has no implementing code (`/// Implements: {id}`)"
            ));
        }
        if linked.is_empty() {
            problems.push(format!("{id} has no verifying test"));
        } else if outcome != "passed" && !(opts.junit.is_empty() && outcome == "not run") {
            problems.push(format!("{id}: {outcome}"));
        }
        let tests: Vec<String> = linked.iter().map(|t| format!("`{}`", t.name)).collect();
        let _ = writeln!(
            report,
            "| {id} | {} | {} | {} | {} | {} | {outcome} |",
            item.title,
            item.links("allocated-to").join(", "),
            item.status,
            code.unwrap_or_default().join("<br>"),
            tests.join("<br>")
        );
    }

    risk_table(&items, &by_id, &mut report, &mut warnings);

    if opts.release {
        if opts.junit.is_empty() {
            problems.push("--release needs the JUnit reports (--junit)".into());
        }
        for item in &items {
            let want = if item.kind == "soup" {
                "reviewed"
            } else {
                "approved"
            };
            if item.status != want {
                problems.push(format!(
                    "{} is {}, a release needs {want}",
                    item.id, item.status
                ));
            }
        }
    }

    for (title, list) in [("Problems", &problems), ("Warnings", &warnings)] {
        if !list.is_empty() {
            let _ = writeln!(report, "\n## {title}\n");
            for line in list {
                let _ = writeln!(report, "- {line}");
            }
        }
    }
    let out = root.join(OUTPUT);
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&out, report).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    println!(
        "trace: {} requirements, {} tests, {} register items, {} problems, {} warnings; report in {OUTPUT}",
        srs.len(),
        tests.len(),
        items.len(),
        problems.len(),
        warnings.len()
    );
    for problem in &problems {
        eprintln!("trace: {problem}");
    }
    if opts.strict && !problems.is_empty() {
        Err("traceability check failed".into())
    } else {
        Ok(())
    }
}

/// Appends the hazard → situation → control table; warns on controls not yet implemented.
fn risk_table(
    items: &[Item],
    by_id: &BTreeMap<&str, &Item>,
    report: &mut String,
    warnings: &mut Vec<String>,
) {
    report.push_str("\n## Risk controls\n\n| Hazard | Situation | Severity | Control | State | Requirements |\n|---|---|---|---|---|---|\n");
    for haz in items.iter().filter(|i| i.kind == "haz") {
        for hs in haz
            .links("leads-to")
            .iter()
            .filter_map(|h| by_id.get(h.as_str()))
        {
            for rcm in hs
                .links("controlled-by")
                .iter()
                .filter_map(|r| by_id.get(r.as_str()))
            {
                let state = rcm.str("implementation");
                if state != "implemented" {
                    warnings.push(format!("{} ({}) is {state}", rcm.id, rcm.title));
                }
                let _ = writeln!(
                    report,
                    "| {} | {} | {} | {} {} | {state} | {} |",
                    haz.id,
                    hs.id,
                    hs.str("severity"),
                    rcm.id,
                    rcm.title,
                    rcm.links("implemented-by").join(", ")
                );
            }
        }
    }
}

/// Every link resolves to an item of the right kind; statuses are known; requirements are
/// allocated.
fn check_links(items: &[Item], by_id: &BTreeMap<&str, &Item>, problems: &mut Vec<String>) {
    const RULES: [(&str, &str, &str); 5] = [
        ("srs", "allocated-to", "swi"),
        ("haz", "leads-to", "hs"),
        ("haz", "affects", "swi"),
        ("hs", "controlled-by", "rcm"),
        ("rcm", "implemented-by", "srs"),
    ];
    const STATUSES: [&str; 6] = [
        "proposed",
        "draft",
        "reviewed",
        "approved",
        "unreviewed",
        "obsolete",
    ];
    for item in items {
        if !STATUSES.contains(&item.status.as_str()) {
            problems.push(format!("{} has unknown status {:?}", item.id, item.status));
        }
        for (kind, rel, target) in RULES {
            if item.kind != kind {
                continue;
            }
            let links = item.links(rel);
            if links.is_empty() && rel != "implemented-by" {
                problems.push(format!("{} has no `{rel}` link", item.id));
            }
            for id in links {
                match by_id.get(id.as_str()) {
                    Some(t) if t.kind == target => {}
                    Some(t) => problems.push(format!(
                        "{} {rel} {id}, which is a {} not a {target}",
                        item.id, t.kind
                    )),
                    None => problems.push(format!("{} {rel} unknown item {id}", item.id)),
                }
            }
        }
    }
}

/// Every `.rs` file under `src/` belongs to exactly one active software item.
fn check_coverage(items: &[Item], sources: &[String], problems: &mut Vec<String>) {
    let active: Vec<&Item> = items
        .iter()
        .filter(|i| i.kind == "swi" && i.str("lifecycle") != "planned")
        .collect();
    for item in &active {
        if item.list("paths").is_empty() {
            problems.push(format!("{} is active but has no paths", item.id));
        }
    }
    for file in sources {
        let owners: Vec<&str> = active
            .iter()
            .filter(|i| i.list("paths").iter().any(|p| covers(p, file)))
            .map(|i| i.id.as_str())
            .collect();
        match owners.as_slice() {
            [_] => {}
            [] => problems.push(format!("{file} belongs to no software item")),
            many => problems.push(format!(
                "{file} belongs to several items: {}",
                many.join(", ")
            )),
        }
    }
}

fn allocated_paths(srs: &Item, by_id: &BTreeMap<&str, &Item>) -> Vec<String> {
    srs.links("allocated-to")
        .iter()
        .filter_map(|id| by_id.get(id.as_str()))
        .flat_map(|swi| swi.list("paths"))
        .collect()
}

/// A path entry ending in `/` covers a directory; otherwise one file.
fn covers(entry: &str, file: &str) -> bool {
    if entry.ends_with('/') {
        file.starts_with(entry)
    } else {
        file == entry
    }
}

/// `.rs` files under `dir`, relative to `root` with `/` separators, skipping fixtures.
fn rust_files(root: &Path, dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(out);
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if SKIP_DIRS.iter().any(|s| rel.starts_with(s)) {
            continue;
        }
        if path.is_dir() {
            out.extend(rust_files(root, &path)?);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(rel);
        }
    }
    Ok(out)
}

/// IDs named by `/// Implements:` doc comments.
fn implements_tags(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("///"))
        .filter_map(|l| l.trim().strip_prefix("Implements:"))
        .flat_map(|ids| {
            ids.split([',', ' '])
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn summarise(tests: &[&TestFn], results: &BTreeMap<String, Outcome>, have_junit: bool) -> String {
    if tests.is_empty() {
        return "no tests".into();
    }
    if !have_junit {
        return "not run".into();
    }
    let outcomes: BTreeSet<_> = tests
        .iter()
        .map(|t| results.get(&t.name).copied())
        .collect();
    if outcomes.contains(&Some(Outcome::Failed)) {
        "FAILED".into()
    } else if outcomes.contains(&None) || outcomes.contains(&Some(Outcome::Skipped)) {
        "incomplete (a test did not run)".into()
    } else {
        "passed".into()
    }
}

/// Finds `#[test]` functions and the `Verifies:` doc comments directly above them.
fn scan_file(text: &str, file: &str, tests: &mut Vec<TestFn>) {
    let mut verifies = Vec::new();
    let mut is_test = false;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("///") {
            if let Some(ids) = rest.trim().strip_prefix("Verifies:") {
                verifies.extend(
                    ids.split([',', ' '])
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                );
            }
        } else if line.starts_with("#[") {
            is_test |= line.ends_with("test]") || line.contains("::test");
        } else if let Some(name) = fn_name(line) {
            if is_test {
                tests.push(TestFn {
                    name: name.to_owned(),
                    file: file.to_owned(),
                    verifies: std::mem::take(&mut verifies),
                });
            }
            verifies.clear();
            is_test = false;
        } else if !line.is_empty() && !line.starts_with("//") {
            verifies.clear();
            is_test = false;
        }
    }
}

fn fn_name(line: &str) -> Option<&str> {
    let rest = ["pub ", "pub(crate) ", "async "]
        .iter()
        .fold(line, |l, prefix| l.strip_prefix(prefix).unwrap_or(l));
    let rest = rest.strip_prefix("fn ")?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    rest.get(..end)
}

/// Test results by function name (the last `::` segment of the `JUnit` test name).
fn read_junit(files: &[PathBuf]) -> Result<BTreeMap<String, Outcome>> {
    let mut results = BTreeMap::new();
    for file in files {
        let text =
            fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        for case in text.split("<testcase ").skip(1) {
            let case = case.split("</testcase>").next().unwrap_or(case);
            let Some(name) = attribute(case, "name") else {
                continue;
            };
            let short = name.rsplit("::").next().unwrap_or(name).to_owned();
            let outcome = if case.contains("<failure") || case.contains("<error") {
                Outcome::Failed
            } else if case.contains("<skipped") {
                Outcome::Skipped
            } else {
                Outcome::Passed
            };
            let entry = results.entry(short).or_insert(outcome);
            if outcome == Outcome::Failed {
                *entry = Outcome::Failed;
            }
        }
    }
    Ok(results)
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let start = element.find(&format!("{name}=\""))? + name.len() + 2;
    let rest = element.get(start..)?;
    rest.get(..rest.find('"')?)
}

#[cfg(test)]
mod tests {
    use super::{TestFn, covers, implements_tags, read_junit, scan_file};

    #[test]
    fn scans_tagged_and_untagged_tests() {
        let source = "
/// Verifies: PRJ-A-001, PRJ-A-002
#[test]
fn tagged() {}

#[test]
fn untagged() {}

/// Verifies: PRJ-A-003
fn helper() {}
";
        let mut tests: Vec<TestFn> = Vec::new();
        scan_file(source, "x.rs", &mut tests);
        assert_eq!(tests.len(), 2);
        assert_eq!(tests[0].name, "tagged");
        assert_eq!(tests[0].verifies, ["PRJ-A-001", "PRJ-A-002"]);
        assert!(tests[1].verifies.is_empty());
    }

    #[test]
    fn finds_implements_tags() {
        let text = "/// Does a thing.\n///\n/// Implements: SRS-A-001, SRS-A-002\nfn f() {}\n// Implements: SRS-X-001\n";
        assert_eq!(implements_tags(text), ["SRS-A-001", "SRS-A-002"]);
    }

    #[test]
    fn path_entries_cover_files_and_directories() {
        assert!(covers("src/ingest/", "src/ingest/robin/scores.rs"));
        assert!(covers("src/lib.rs", "src/lib.rs"));
        assert!(!covers("src/lib.rs", "src/lib.rs.bak"));
        assert!(!covers("src/in/", "src/ingest/mod.rs"));
    }

    #[test]
    fn reads_nextest_junit() {
        let dir = std::env::temp_dir().join(format!("xtask-junit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("junit.xml");
        std::fs::write(
            &file,
            r#"<testsuite><testcase name="tests::ok" classname="c"></testcase>
<testcase name="bad" classname="c"><failure message="x"/></testcase></testsuite>"#,
        )
        .unwrap();
        let results = read_junit(&[file]).unwrap();
        assert_eq!(results.get("ok"), Some(&super::Outcome::Passed));
        assert_eq!(results.get("bad"), Some(&super::Outcome::Failed));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
