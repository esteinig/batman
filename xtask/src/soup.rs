// SPDX-License-Identifier: AGPL-3.0-or-later
//! SOUP register: `cargo xtask soup [--write | --check]`.
//!
//! One `compliance/soup/<crate>.toml` per third-party package in `Cargo.lock`, plus the Rust
//! toolchain from `rust-toolchain.toml`. `--write` adds new packages, updates changed ones
//! (resetting their review), removes packages no longer locked and keeps the review fields of
//! unchanged ones. `--check` fails if the register is out of sync with the lock file (CI).
//! Without a flag it lists the differences.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::register::{self, Value};

const DIR: &str = "compliance/soup";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: String,
    version: String,
    source: String,
    checksum: String,
    direct: bool,
}

pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    let mode = match args {
        [] => "list",
        [flag] if flag == "--write" => "write",
        [flag] if flag == "--check" => "check",
        _ => return Err("usage: cargo xtask soup [--write | --check]".into()),
    };
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("cannot read Cargo.lock: {e}"))?;
    let mut wanted = locked_packages(&lock);
    wanted.push(toolchain(root)?);
    let dir = root.join(DIR);
    let existing = read_existing(&dir)?;

    let mut changes = Vec::new();
    let mut files = BTreeMap::new();
    for package in &wanted {
        let file = format!("{}.toml", package.name);
        let old = existing.get(&file);
        let same = old.is_some_and(|f| {
            str_field(f, "version") == package.version
                && str_field(f, "checksum") == package.checksum
        });
        match (old, same) {
            (None, _) => changes.push(format!("new {} {}", package.name, package.version)),
            (Some(f), false) => changes.push(format!(
                "changed {} {} -> {} (review reset)",
                package.name,
                str_field(f, "version"),
                package.version
            )),
            _ => {}
        }
        let review = if same { old } else { None };
        files.insert(file, render(package, review));
    }
    let wanted_files: BTreeSet<&String> = files.keys().collect();
    for file in existing.keys() {
        if !wanted_files.contains(file) {
            changes.push(format!("removed {}", file.trim_end_matches(".toml")));
        }
    }

    match mode {
        "write" => {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for file in existing.keys().filter(|f| !wanted_files.contains(f)) {
                fs::remove_file(dir.join(file)).map_err(|e| e.to_string())?;
            }
            for (file, content) in &files {
                let path = dir.join(file);
                if fs::read_to_string(&path).ok().as_deref() != Some(content) {
                    fs::write(&path, content).map_err(|e| format!("cannot write {file}: {e}"))?;
                }
            }
            println!(
                "soup: {} items, {} changes written",
                files.len(),
                changes.len()
            );
            Ok(())
        }
        "check" if !changes.is_empty() => Err(format!(
            "SOUP register out of sync with Cargo.lock; run `cargo xtask soup --write`:\n  {}",
            changes.join("\n  ")
        )),
        _ => {
            for change in &changes {
                println!("soup: {change}");
            }
            let unreviewed = existing
                .values()
                .filter(|f| str_field(f, "status") != "reviewed")
                .count();
            println!(
                "soup: {} items, {} changes, {unreviewed} not reviewed",
                files.len(),
                changes.len()
            );
            Ok(())
        }
    }
}

/// Third-party packages in `Cargo.lock` (those with a `source`).
fn locked_packages(lock: &str) -> Vec<Package> {
    let mut packages = Vec::new();
    let mut direct: BTreeSet<String> = BTreeSet::new();
    for block in lock.split("[[package]]").skip(1) {
        let field = |key: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{key} = \"")))
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or("")
                .to_owned()
        };
        let name = field("name");
        if field("source").is_empty() {
            // A workspace member: its dependencies are the direct ones (xtask has none).
            if let Some(deps) = block.split("dependencies = [").nth(1) {
                for dep in deps.split(']').next().unwrap_or("").split(',') {
                    let dep = dep.trim().trim_matches('"');
                    if let Some(n) = dep.split_whitespace().next().filter(|n| !n.is_empty()) {
                        direct.insert(n.to_owned());
                    }
                }
            }
            continue;
        }
        packages.push(Package {
            version: field("version"),
            source: field("source"),
            checksum: field("checksum"),
            name,
            direct: false,
        });
    }
    for p in &mut packages {
        p.direct = direct.contains(&p.name);
    }
    // Several versions of one crate: keep them apart by file name.
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in &packages {
        *counts.entry(p.name.clone()).or_default() += 1;
    }
    for p in &mut packages {
        if counts[&p.name] > 1 {
            p.name = format!("{}@{}", p.name, p.version);
        }
    }
    packages
}

fn toolchain(root: &Path) -> Result<Package> {
    let text = fs::read_to_string(root.join("rust-toolchain.toml"))
        .map_err(|e| format!("cannot read rust-toolchain.toml: {e}"))?;
    let channel = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("channel = \""))
        .and_then(|v| v.strip_suffix('"'))
        .ok_or("rust-toolchain.toml has no channel")?;
    Ok(Package {
        name: "rust-toolchain".into(),
        version: channel.into(),
        source: "rustup".into(),
        checksum: String::new(),
        direct: true,
    })
}

fn read_existing(dir: &Path) -> Result<BTreeMap<String, BTreeMap<String, Value>>> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(out);
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
    {
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let fields = register::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.insert(name, fields);
    }
    Ok(out)
}

fn str_field<'a>(fields: &'a BTreeMap<String, Value>, key: &str) -> &'a str {
    match fields.get(key) {
        Some(Value::Str(s) | Value::Raw(s)) => s,
        _ => "",
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The item file for `package`. The review fields (`status`, `purpose`, `risk`,
/// `reviewed_by`) are kept from `review` when given.
fn render(package: &Package, review: Option<&BTreeMap<String, Value>>) -> String {
    let id = format!(
        "SOUP-{}",
        package.name.replace(['@', '_'], "-").to_ascii_uppercase()
    );
    let kept = |key: &str, default: &str| {
        review
            .map(|f| str_field(f, key).to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.to_owned())
    };
    let mut out =
        String::from("# Generated by `cargo xtask soup --write`; edit only the review fields.\n");
    let _ = writeln!(out, "id = {}", quote(&id));
    out.push_str("kind = \"soup\"\n");
    let _ = writeln!(
        out,
        "title = {}",
        quote(package.name.split('@').next().unwrap_or(""))
    );
    let _ = writeln!(out, "status = {}", quote(&kept("status", "unreviewed")));
    let _ = writeln!(out, "version = {}", quote(&package.version));
    let _ = writeln!(out, "source = {}", quote(&package.source));
    let _ = writeln!(out, "checksum = {}", quote(&package.checksum));
    let _ = writeln!(
        out,
        "dependency = {}",
        quote(if package.direct {
            "direct"
        } else {
            "transitive"
        })
    );
    let _ = writeln!(out, "purpose = {}", quote(&kept("purpose", "")));
    let _ = writeln!(out, "risk = {}", quote(&kept("risk", "")));
    let _ = writeln!(out, "reviewed_by = {}", quote(&kept("reviewed_by", "")));
    out
}

#[cfg(test)]
mod tests {
    use super::locked_packages;

    #[test]
    fn reads_third_party_packages_and_direct_dependencies() {
        let lock = r#"
version = 4

[[package]]
name = "app"
version = "0.1.0"
dependencies = [
 "serde",
 "syn 2.0.1",
]

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "abc"

[[package]]
name = "syn"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "d1"

[[package]]
name = "syn"
version = "2.0.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "d2"
"#;
        let packages = locked_packages(lock);
        assert_eq!(packages.len(), 3);
        assert_eq!(packages[0].name, "serde");
        assert!(packages[0].direct);
        assert_eq!(packages[1].name, "syn@1.0.0");
        assert_eq!(packages[2].name, "syn@2.0.1");
    }
}
