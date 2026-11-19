// SPDX-License-Identifier: AGPL-3.0-or-later
//! `config-check`: static checks of the laboratory configuration, run in CI and before go-live.

use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::ingest::robin::RobinSample;
use crate::model::lab::Lab;
use crate::model::labels::LabelMap;
use crate::model::rules::{Finding, Rules, Severity};

/// What to check.
#[derive(Debug, Clone)]
pub struct Check {
    /// `rules.toml`.
    pub rules: PathBuf,
    /// `labels.csv`.
    pub labels: PathBuf,
    /// ROBIN sample directories whose class labels must all be mapped.
    pub samples: Vec<PathBuf>,
    /// `lab.toml`, when given.
    pub lab: Option<PathBuf>,
    /// Treat unapproved rules as an error.
    pub require_approved: bool,
}

/// Runs every check and returns all findings; a file that cannot be read or parsed is itself a
/// finding.
///
/// Implements: SRS-CFG-001, SRS-CFG-002, SRS-CFG-003
#[must_use]
pub fn check(check: &Check) -> Vec<Finding> {
    let mut findings = Vec::new();
    let tag = |path: &Path, f: Finding| Finding {
        severity: f.severity,
        message: format!("{}: {}", path.display(), f.message),
    };
    match Rules::parse_file(&check.rules) {
        Ok(rules) => {
            for mut f in rules.value.validate() {
                if check.require_approved && f.message.contains("not approved") {
                    f.severity = Severity::Error;
                }
                findings.push(tag(&check.rules, f));
            }
        }
        Err(e) => findings.push(Finding::error(e.to_string())),
    }
    let labels = match LabelMap::load(&check.labels) {
        Ok(labels) => Some(labels.value),
        Err(e) => {
            findings.push(Finding::error(e.to_string()));
            None
        }
    };
    if let Some(path) = &check.lab {
        match Lab::parse_file(path) {
            Ok(lab) => findings.extend(lab.value.validate().into_iter().map(|f| tag(path, f))),
            Err(e) => findings.push(Finding::error(e.to_string())),
        }
    }
    for dir in &check.samples {
        match RobinSample::load(dir) {
            Ok(sample) => {
                if let Some(labels) = &labels {
                    unmapped(&sample, labels, &mut findings);
                }
            }
            Err(e) => findings.push(Finding::error(e.to_string())),
        }
    }
    findings
}

/// Adds an error for every class column of `sample` that `labels` does not map.
///
/// Implements: SRS-CFG-002
fn unmapped(sample: &RobinSample, labels: &LabelMap, findings: &mut Vec<Finding>) {
    for (id, series) in &sample.scores {
        for class in &series.classes {
            if labels.get(*id, class).is_none() {
                findings.push(Finding::error(format!(
                    "{}: {} class {class:?} is not in labels.csv",
                    series.source.path,
                    id.display_name()
                )));
            }
        }
    }
}

/// Writes findings, one per line, and returns the number of errors.
///
/// # Errors
///
/// If writing fails.
pub fn print(findings: &[Finding], mut out: impl std::io::Write) -> std::io::Result<usize> {
    for f in findings {
        let level = match f.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        writeln!(out, "{level}: {}", f.message)?;
    }
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    writeln!(
        out,
        "{errors} error(s), {} warning(s)",
        findings.len() - errors
    )?;
    Ok(errors)
}

/// Result of [`check`] as a command: `Ok` when there are no errors.
///
/// # Errors
///
/// [`crate::error::Error::CheckFailed`] when any finding is an error.
pub fn run(spec: &Check, out: impl std::io::Write) -> Result<()> {
    let findings = check(spec);
    let errors = print(&findings, out).map_err(crate::error::Error::io("<stdout>"))?;
    if errors > 0 {
        return Err(crate::error::Error::CheckFailed { errors });
    }
    Ok(())
}
