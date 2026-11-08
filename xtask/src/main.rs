// SPDX-License-Identifier: AGPL-3.0-or-later
//! # `xtask`
//!
//! Developer and CI automation, run as `cargo xtask <command>`. Standard library only, so it
//! builds fast and adds nothing to the supply chain. External tools (cargo-nextest,
//! cargo-llvm-cov, cargo-deny, cargo-cyclonedx) are invoked when a command needs them.

#![forbid(unsafe_code)]
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "console tool")]

mod register;
mod soup;
mod trace;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HELP: &str = "usage: cargo xtask <command> [arguments]

commands:
  test [unit|integration|doc|all]  run tests (default: all); JUnit in target/nextest/<profile>/
  lint                             rustfmt check, clippy (-D warnings), rustdoc (-D warnings)
  fmt                              format the workspace
  coverage [--fail-under N]        line coverage with cargo-llvm-cov (lcov in target/lcov.info)
  deny                             cargo-deny: advisories, bans, licences, sources
  sbom                             CycloneDX SBOM in target/sbom/
  trace [--junit FILE]... [--strict] [--release] [--builtin]
                                   medtrace traceability (built-in checks without medtrace):
                                   tags vs the compliance/ register, matrix, pr/release gate
  register [--check]               regenerate docs/src/requirements.md and risk.md from compliance/
  soup [--write|--check]           SOUP register in compliance/soup/ from Cargo.lock
  check-commits <BASE..HEAD>       every commit carries a `Refs: #<issue>` trailer
  set-version <X.Y.Z>              set the crate version (cocogitto pre-bump hook)
  ci                               lint, test all, deny, soup --check and trace --strict";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        eprintln!("{HELP}");
        return ExitCode::from(2);
    };
    let rest: Vec<String> = args.collect();
    let result = match command.as_str() {
        "test" => test(rest.first().map_or("all", String::as_str)),
        "lint" => lint(),
        "fmt" => cargo(&["fmt", "--all"]),
        "coverage" => coverage(&rest),
        "deny" => cargo(&["deny", "check", "advisories", "bans", "licenses", "sources"]),
        "sbom" => sbom(),
        "trace" => trace::run(&workspace_root(), &rest),
        "register" => register::run(&workspace_root(), &rest),
        "soup" => soup::run(&workspace_root(), &rest),
        "check-commits" => check_commits(&rest),
        "set-version" => set_version(&rest),
        "ci" => lint()
            .and_then(|()| test("all"))
            .and_then(|()| cargo(&["deny", "check"]))
            .and_then(|()| soup::run(&workspace_root(), &["--check".into()]))
            .and_then(|()| {
                trace::run(
                    &workspace_root(),
                    &[
                        "--junit".into(),
                        "target/nextest/unit/junit.xml".into(),
                        "--junit".into(),
                        "target/nextest/integration/junit.xml".into(),
                        "--strict".into(),
                    ],
                )
            }),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown command: {other}\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

type Result<T = ()> = std::result::Result<T, String>;

/// The workspace root is the parent of the xtask crate directory.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Runs `cargo <args>` in the workspace root, failing on a non-zero exit.
fn cargo(args: &[&str]) -> Result {
    run(Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into())).args(args))
}

fn run(command: &mut Command) -> Result {
    let shown = format!("{command:?}");
    println!("xtask: running {shown}");
    let status = command
        .current_dir(workspace_root())
        .status()
        .map_err(|error| format!("cannot run {shown}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{shown} failed ({status})"))
    }
}

/// True if `cargo <subcommand>` is installed.
fn has_cargo_tool(subcommand: &str) -> bool {
    Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([subcommand, "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn test(kind: &str) -> Result {
    let nextest = has_cargo_tool("nextest");
    if !nextest {
        eprintln!("xtask: cargo-nextest not found, falling back to cargo test (no JUnit output)");
    }
    let unit = || {
        if nextest {
            cargo(&[
                "nextest",
                "run",
                "--locked",
                "--all-features",
                "--profile",
                "unit",
            ])
        } else {
            cargo(&["test", "--locked", "--all-features", "--lib", "--bins"])
        }
    };
    let integration = || {
        if nextest {
            cargo(&[
                "nextest",
                "run",
                "--locked",
                "--all-features",
                "--profile",
                "integration",
            ])
        } else {
            cargo(&["test", "--locked", "--all-features", "--test", "*"])
        }
    };
    let doc = || cargo(&["test", "--locked", "--all-features", "--doc"]);
    match kind {
        "unit" => unit(),
        "integration" => integration(),
        "doc" => doc(),
        "all" => unit().and_then(|()| integration()).and_then(|()| doc()),
        other => Err(format!(
            "unknown test kind {other:?} (unit, integration, doc, all)"
        )),
    }
}

fn lint() -> Result {
    cargo(&["fmt", "--all", "--check"])?;
    register::run(&workspace_root(), &["--check".into()])?;
    cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--all-features",
        "--locked",
        "--",
        "-D",
        "warnings",
    ])?;
    run(
        Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["doc", "--no-deps", "--all-features", "--locked"])
            .env("RUSTDOCFLAGS", "-D warnings"),
    )
}

fn coverage(args: &[String]) -> Result {
    let mut command = vec![
        "llvm-cov",
        "nextest",
        "--locked",
        "--all-features",
        "--lcov",
        "--output-path",
        "target/lcov.info",
    ];
    match args {
        [] => {}
        [flag, value] if flag == "--fail-under" => {
            command.extend(["--fail-under-lines", value.as_str()]);
        }
        _ => return Err("usage: cargo xtask coverage [--fail-under N]".into()),
    }
    cargo(&command)?;
    cargo(&["llvm-cov", "report", "--summary-only"])
}

fn sbom() -> Result {
    cargo(&[
        "cyclonedx",
        "--format",
        "json",
        "--spec-version",
        "1.5",
        "--all-features",
    ])?;
    let root = workspace_root();
    let out = root.join("target/sbom");
    fs::create_dir_all(&out)
        .map_err(|error| format!("cannot create {}: {error}", out.display()))?;
    for entry in fs::read_dir(&root)
        .map_err(|error| error.to_string())?
        .flatten()
    {
        let path = entry.path();
        if path.to_string_lossy().ends_with(".cdx.json") {
            let target = out.join(entry.file_name());
            fs::rename(&path, &target).map_err(|error| format!("cannot move SBOM: {error}"))?;
            println!("xtask: SBOM written to {}", target.display());
        }
    }
    // cargo-cyclonedx also writes one for xtask, which is not shipped.
    let _ = fs::remove_file(root.join("xtask/xtask.cdx.json"));
    Ok(())
}

/// Commits that are exempt from the `Refs:` trailer: merges and cocogitto version bumps.
fn exempt(subject: &str) -> bool {
    subject.starts_with("Merge ") || subject.starts_with("chore(version):")
}

fn check_commits(args: &[String]) -> Result {
    let [range] = args else {
        return Err("usage: cargo xtask check-commits <BASE..HEAD>".into());
    };
    let output = Command::new("git")
        .args(["log", "--format=%H%x1f%s%x1f%B%x1e", range])
        .current_dir(workspace_root())
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let log = String::from_utf8_lossy(&output.stdout);
    let mut missing = Vec::new();
    for record in log.split('\x1e').map(str::trim).filter(|r| !r.is_empty()) {
        let mut fields = record.splitn(3, '\x1f');
        let (hash, subject, body) = (
            fields.next().unwrap_or(""),
            fields.next().unwrap_or(""),
            fields.next().unwrap_or(""),
        );
        if !exempt(subject) && !body.lines().any(is_refs_trailer) {
            missing.push(format!("{} {subject}", hash.get(..10).unwrap_or(hash)));
        }
    }
    if missing.is_empty() {
        println!("check-commits: every commit in {range} has a Refs trailer");
        Ok(())
    } else {
        Err(format!(
            "commits without a `Refs: #<issue>` trailer:\n  {}",
            missing.join("\n  ")
        ))
    }
}

/// `Refs: #12` or `Refs: #12, #34`.
fn is_refs_trailer(line: &str) -> bool {
    line.trim().strip_prefix("Refs:").is_some_and(|rest| {
        let refs: Vec<&str> = rest.split(',').map(str::trim).collect();
        !refs.is_empty()
            && refs.iter().all(|r| {
                r.strip_prefix('#')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
    })
}

/// Rewrites `version = "..."` in the `[package]` table of the root manifest and refreshes the
/// lock file, so the cocogitto version commit carries both.
fn set_version(args: &[String]) -> Result {
    let [version] = args else {
        return Err("usage: cargo xtask set-version <X.Y.Z>".into());
    };
    let version = version.trim_start_matches('v');
    let valid = version.split('.').count() == 3
        && version
            .split(['.', '-', '+'])
            .take(3)
            .all(|p| p.parse::<u64>().is_ok());
    if !valid {
        return Err(format!("not a semantic version: {version}"));
    }
    let manifest = workspace_root().join("Cargo.toml");
    let text = fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
    let mut in_package = false;
    let mut done = false;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.starts_with('[') {
            in_package = line.trim() == "[package]";
        }
        if in_package && !done && line.starts_with("version = ") {
            out.push_str("version = \"");
            out.push_str(version);
            out.push('"');
            done = true;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if !done {
        return Err("no version line in [package] of Cargo.toml".into());
    }
    fs::write(&manifest, out).map_err(|error| error.to_string())?;
    cargo(&["update", "--workspace"])?;
    println!("set-version: {version}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{exempt, is_refs_trailer};

    #[test]
    fn refs_trailer_forms() {
        assert!(is_refs_trailer("Refs: #12"));
        assert!(is_refs_trailer("Refs: #12, #345"));
        assert!(!is_refs_trailer("Refs: 12"));
        assert!(!is_refs_trailer("Refs: #"));
        assert!(!is_refs_trailer("Refs:"));
    }

    #[test]
    fn merges_and_version_bumps_are_exempt() {
        assert!(exempt("Merge pull request #3 from x/y"));
        assert!(exempt("chore(version): v0.2.0"));
        assert!(!exempt("feat: add thing"));
    }
}
