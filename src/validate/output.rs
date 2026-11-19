// SPDX-License-Identifier: AGPL-3.0-or-later
//! The validation's CSV files: `runs.csv` (one row per run and time point), `metrics.csv`,
//! `classifiers.csv` and `sweep.csv` (one row per grid point and time point).

use std::path::Path;

use crate::error::{Error, Result};
use crate::validate::metrics::Rate;
use crate::validate::{Evaluation, Validation};

fn pct(v: Option<f64>) -> String {
    v.map_or_else(String::new, |p| format!("{p:.2}"))
}

fn rate_cells(r: &Rate) -> [String; 5] {
    [
        r.n.to_string(),
        r.of.to_string(),
        pct(r.pct),
        pct(r.low),
        pct(r.high),
    ]
}

fn writer() -> csv::Writer<Vec<u8>> {
    csv::WriterBuilder::new()
        .terminator(csv::Terminator::Any(b'\n'))
        .from_writer(Vec::new())
}

fn finish(w: csv::Writer<Vec<u8>>, name: &Path) -> Result<Vec<u8>> {
    w.into_inner().map_err(|e| Error::Io {
        path: name.to_path_buf(),
        source: e.into_error(),
    })
}

fn row(w: &mut csv::Writer<Vec<u8>>, name: &Path, cells: &[String]) -> Result<()> {
    w.write_record(cells).map_err(|e| Error::Io {
        path: name.to_path_buf(),
        source: std::io::Error::other(e),
    })
}

/// `runs.csv`.
///
/// # Errors
///
/// [`Error::Io`] if writing fails.
///
/// Implements: SRS-VAL-005
pub fn runs_csv(v: &Validation, name: &Path) -> Result<Vec<u8>> {
    let mut w = writer();
    row(
        &mut w,
        name,
        &[
            "run_id",
            "sample_id",
            "timepoint",
            "known_family",
            "known_type",
            "state",
            "called_family",
            "called_type",
            "supporting",
            "outcome",
            "mgmt_reference",
            "mgmt_status",
            "snapshot_id",
            "excluded",
        ]
        .map(str::to_owned),
    )?;
    for r in &v.runs {
        let reference = r
            .truth
            .mgmt
            .map(|m| m.label().to_owned())
            .unwrap_or_default();
        let base = |tp: String| {
            vec![
                r.run_id.clone(),
                r.sample_id.clone().unwrap_or_default(),
                tp,
                r.truth.family.clone(),
                r.truth.cns5_type.clone().unwrap_or_default(),
            ]
        };
        if let Some(why) = &r.excluded {
            let mut cells = base(String::new());
            cells.extend(["", "", "", "", "excluded"].map(str::to_owned));
            cells.extend([reference.clone(), String::new(), String::new(), why.clone()]);
            row(&mut w, name, &cells)?;
            continue;
        }
        for p in &r.points {
            let mut cells = base(p.timepoint.to_string());
            cells.extend([
                serde_json::to_value(p.state)
                    .ok()
                    .and_then(|s| s.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                p.family.clone().unwrap_or_default(),
                p.cns5_type.clone().unwrap_or_default(),
                p.supporting
                    .iter()
                    .map(|c| c.key())
                    .collect::<Vec<_>>()
                    .join(";"),
                p.scored.outcome.label().to_owned(),
                reference.clone(),
                p.mgmt.map(|m| m.label().to_owned()).unwrap_or_default(),
                p.snapshot_id.clone(),
                String::new(),
            ]);
            row(&mut w, name, &cells)?;
        }
    }
    finish(w, name)
}

const RATES: [&str; 9] = [
    "calls",
    "family_accuracy",
    "type_accuracy",
    "wrong",
    "discordant",
    "no_call",
    "insufficient",
    "concordant",
    "concordant_accuracy",
];

fn rate_header(prefix: &str) -> Vec<String> {
    ["n", "of", "pct", "low95", "high95"]
        .iter()
        .map(|s| format!("{prefix}_{s}"))
        .collect()
}

fn metric_cells(e: &Evaluation) -> Vec<Vec<String>> {
    e.metrics
        .iter()
        .map(|m| {
            let mut cells = vec![m.timepoint.to_string(), m.runs.to_string()];
            for r in [
                &m.calls,
                &m.family_accuracy,
                &m.type_accuracy,
                &m.wrong,
                &m.discordant,
                &m.no_call,
                &m.insufficient,
                &m.concordant,
                &m.concordant_accuracy,
            ] {
                cells.extend(rate_cells(r));
            }
            cells
        })
        .collect()
}

/// `metrics.csv`: the baseline's integrated metrics per time point.
///
/// # Errors
///
/// [`Error::Io`] if writing fails.
///
/// Implements: SRS-VAL-005
pub fn metrics_csv(v: &Validation, name: &Path) -> Result<Vec<u8>> {
    let mut w = writer();
    let mut header = vec!["timepoint".to_owned(), "runs".to_owned()];
    for r in RATES {
        header.extend(rate_header(r));
    }
    row(&mut w, name, &header)?;
    for cells in metric_cells(&v.baseline) {
        row(&mut w, name, &cells)?;
    }
    finish(w, name)
}

/// `classifiers.csv`: the baseline per classifier and time point.
///
/// # Errors
///
/// [`Error::Io`] if writing fails.
///
/// Implements: SRS-VAL-005
pub fn classifiers_csv(v: &Validation, name: &Path) -> Result<Vec<u8>> {
    let mut w = writer();
    let mut header = vec!["classifier".to_owned(), "timepoint".to_owned()];
    for r in ["passed_gate", "reportable", "accuracy"] {
        header.extend(rate_header(r));
    }
    row(&mut w, name, &header)?;
    for c in &v.baseline.classifiers {
        let mut cells = vec![c.classifier.key().to_owned(), c.timepoint.to_string()];
        for r in [&c.passed_gate, &c.reportable, &c.accuracy] {
            cells.extend(rate_cells(r));
        }
        row(&mut w, name, &cells)?;
    }
    finish(w, name)
}

/// `sweep.csv`, if the validation has a sweep.
///
/// # Errors
///
/// [`Error::Io`] if writing fails.
///
/// Implements: SRS-VAL-005
pub fn sweep_csv(v: &Validation, name: &Path) -> Result<Option<Vec<u8>>> {
    let Some(s) = &v.sweep else {
        return Ok(None);
    };
    let mut w = writer();
    let mut header = vec!["point".to_owned()];
    header.extend(s.sweep.params.iter().map(|p| p.key.clone()));
    header.extend(["valid", "meets", "timepoint", "runs"].map(str::to_owned));
    for r in RATES {
        header.extend(rate_header(r));
    }
    header.extend(["mgmt_agreement_pct", "failures"].map(str::to_owned));
    row(&mut w, name, &header)?;
    for p in &s.points {
        let mut lead = vec![p.index.to_string()];
        lead.extend(p.values.iter().map(|x| format!("{x}")));
        let meets = if p.meets() { "yes" } else { "no" }.to_owned();
        match &p.evaluation {
            None => {
                let mut cells = lead.clone();
                cells.extend(["no".to_owned(), meets]);
                cells.resize(header.len() - 1, String::new());
                cells.push(p.invalid.join("; "));
                row(&mut w, name, &cells)?;
            }
            Some(e) => {
                let mgmt = pct(e.mgmt.as_ref().and_then(|m| m.agreement.pct));
                for m in metric_cells(e) {
                    let mut cells = lead.clone();
                    cells.extend(["yes".to_owned(), meets.clone()]);
                    cells.extend(m);
                    cells.push(mgmt.clone());
                    cells.push(e.failures.join("; "));
                    row(&mut w, name, &cells)?;
                }
            }
        }
    }
    finish(w, name).map(Some)
}
