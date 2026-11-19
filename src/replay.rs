// SPDX-License-Identifier: AGPL-3.0-or-later
//! Validation replay: a finished run decided at fixed time points, as a CSV of calls vs time
//! (§11.3). Each time point is a full snapshot and decision, exactly as for a report.

use std::io::Write;
use std::path::Path;

use jiff::Timestamp;

use crate::decide::{ProposedResult, decide};
use crate::error::{Error, Result};
use crate::ingest::robin::RobinSample;
use crate::ingest::robin::panel;
use crate::model::ClassifierId;
use crate::model::labels::LabelMap;
use crate::model::rules::{Loaded, Rules};
use crate::snapshot::freeze::{self, Request};
use crate::snapshot::timepoint::Timepoint;

/// Inputs of a replay.
#[derive(Debug, Clone, Copy)]
pub struct Replay<'a> {
    /// ROBIN sample directory.
    pub sample_dir: &'a Path,
    /// Time points, in the order given.
    pub timepoints: &'a [Timepoint],
    /// Rules in force.
    pub rules: &'a Loaded<Rules>,
    /// Label map.
    pub labels: &'a Loaded<LabelMap>,
    /// Panel BED of the ROBIN installation.
    pub panel_bed: &'a Path,
    /// T0 override.
    pub t0: Option<Timestamp>,
    /// The current time.
    pub now: Timestamp,
}

/// Snapshots and decides the sample at every time point.
///
/// # Errors
///
/// Any error from reading the sample, the panel check, or a time point whose cut-off is in the
/// future.
///
/// Implements: SRS-RPL-001
pub fn replay(replay: &Replay<'_>) -> Result<Vec<ProposedResult>> {
    let sample = RobinSample::load(replay.sample_dir)?;
    let panel = panel::check(&sample.run, &replay.rules.value, replay.panel_bed)?;
    replay
        .timepoints
        .iter()
        .map(|&timepoint| {
            let snapshot = freeze::build(&Request {
                sample: &sample,
                rules: replay.rules,
                panel: &panel,
                timepoint,
                t0: replay.t0,
                now: replay.now,
            })?;
            decide(&snapshot, replay.rules, replay.labels)
        })
        .collect()
}

/// Writes replay results as CSV: one row per time point, integrated columns first, then six
/// columns per classifier.
///
/// # Errors
///
/// [`Error::Io`] if writing fails.
///
/// Implements: SRS-RPL-001
pub fn write_csv(results: &[ProposedResult], out: impl Write, name: &Path) -> Result<()> {
    let io = |e: csv::Error| Error::Io {
        path: name.to_path_buf(),
        source: std::io::Error::other(e),
    };
    let mut writer = csv::Writer::from_writer(out);
    let mut header: Vec<String> = [
        "sample_id",
        "timepoint",
        "cutoff",
        "snapshot_id",
        "state",
        "family",
        "cns5_type",
        "supporting",
        "agreeing",
        "contributing",
    ]
    .map(str::to_owned)
    .to_vec();
    for id in ClassifierId::ALL {
        for column in [
            "top_class",
            "top_pct",
            "tier",
            "number_probes",
            "stable",
            "first_reportable",
        ] {
            header.push(format!("{id}_{column}"));
        }
    }
    writer.write_record(&header).map_err(io)?;
    let join = |ids: &[ClassifierId]| ids.iter().map(|id| id.key()).collect::<Vec<_>>().join(";");
    for r in results {
        let state = serde_json::to_value(r.integrated.state)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let mut row = vec![
            r.sample_id.clone(),
            r.timepoint.to_string(),
            r.cutoff.to_string(),
            r.snapshot_id.clone(),
            state,
            r.integrated.family.clone().unwrap_or_default(),
            r.integrated.cns5_type.clone().unwrap_or_default(),
            join(&r.integrated.supporting),
            join(&r.integrated.agreeing),
            join(&r.integrated.contributing),
        ];
        for id in ClassifierId::ALL {
            let d = r.classifiers.get(&id);
            row.push(d.and_then(|d| d.top_class.clone()).unwrap_or_default());
            row.push(
                d.and_then(|d| d.top_pct)
                    .map(|p| format!("{p:.1}"))
                    .unwrap_or_default(),
            );
            row.push(
                d.and_then(|d| d.tier)
                    .map(|t| t.to_string())
                    .unwrap_or_default(),
            );
            row.push(
                d.and_then(|d| d.gate.number_probes)
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            );
            row.push(d.map(|d| d.stable.to_string()).unwrap_or_default());
            row.push(
                d.and_then(|d| d.first_reportable)
                    .map(|t| t.to_string())
                    .unwrap_or_default(),
            );
        }
        writer.write_record(&row).map_err(io)?;
    }
    writer.flush().map_err(Error::io(name))?;
    Ok(())
}

/// The replay time points of `rules` (`[timepoints] replay`), used when `--at` is not given.
///
/// # Errors
///
/// [`Error::Config`] if the rules set no replay time points or one does not parse.
///
/// Implements: SRS-RPL-001
pub fn default_timepoints(rules: &Rules, path: &Path) -> Result<Vec<Timepoint>> {
    if rules.timepoints.replay.is_empty() {
        return Err(Error::config(
            path,
            "no replay time points: give --at or set [timepoints] replay",
        ));
    }
    rules
        .timepoints
        .replay
        .iter()
        .map(|tp| {
            tp.parse::<Timepoint>()
                .map_err(|e| Error::config(path, format!("timepoints: {e}")))
        })
        .collect()
}
