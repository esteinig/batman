// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frozen, time-pointed snapshot (`batman.snapshot/1`): everything a report is built from.
//! Nothing is read live at render time (§3.2 rule 1).

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::ingest::robin::master::RunInfo;
use crate::ingest::robin::panel::PanelCheck;
use crate::model::ClassifierId;
use crate::model::provenance::{InputFile, Versions};
use crate::snapshot::timepoint::Timepoint;

/// Schema identifier written into every snapshot.
pub const SCHEMA: &str = "batman.snapshot/1";

/// Number of top classes kept per update in [`ClassifierSnapshot::series`].
pub const SERIES_TOP_N: usize = 5;

/// A frozen snapshot of one sample at one time point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// `SNP-` followed by 16 hex digits of the SHA-256 of the snapshot content (excluding this
    /// field and `created_at`), so the same inputs give the same ID.
    pub snapshot_id: String,
    /// When the snapshot was taken (not part of the ID).
    pub created_at: Timestamp,
    /// ROBIN sample ID.
    pub sample_id: String,
    /// Sequencing start.
    pub t0: Timestamp,
    /// Where T0 came from.
    pub t0_source: T0Source,
    /// Time point after T0.
    pub timepoint: Timepoint,
    /// Data cut-off: T0 + time point. No update after it is used.
    pub cutoff: Timestamp,
    /// Run metadata from `master.csv`.
    pub run: RunInfo,
    /// Passed panel check.
    pub panel: PanelCheck,
    /// State of every classifier at the cut-off.
    pub classifiers: BTreeMap<ClassifierId, ClassifierSnapshot>,
    /// Inputs and versions.
    pub provenance: SnapshotProvenance,
}

/// Source of T0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum T0Source {
    /// Earliest `run_time` in `master.csv`.
    MasterCsv,
    /// Given on the command line with `--t0`.
    CommandLine,
}

/// Availability of a classifier at the cut-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassifierStatus {
    /// At least one update at or before the cut-off.
    Ok,
    /// The score file exists but has no update at or before the cut-off.
    NoResult,
    /// The score file does not exist.
    Missing,
}

/// One class and its score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassScore {
    /// Raw class label from ROBIN.
    pub label: String,
    /// Score, 0–100.
    pub pct: f64,
}

/// One update in a classifier's history, reduced to its top classes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesPoint {
    /// When ROBIN wrote the update.
    pub time: Timestamp,
    /// CpG sites used, if reported.
    pub number_probes: Option<u64>,
    /// Top [`SERIES_TOP_N`] classes, highest first.
    pub top: Vec<ClassScore>,
}

/// A classifier's state at the cut-off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassifierSnapshot {
    /// Availability.
    pub status: ClassifierStatus,
    /// Time of the latest update at or before the cut-off.
    pub result_time: Option<Timestamp>,
    /// Seconds between that update and the cut-off.
    pub lag_s: Option<i64>,
    /// CpG sites used by that update.
    pub number_probes: Option<u64>,
    /// Updates at or before the cut-off.
    pub n_updates: u32,
    /// Top class of the latest update (ties go to the label that sorts first).
    pub top_class: Option<String>,
    /// Its score, 0–100.
    pub top_pct: Option<f64>,
    /// Consecutive updates, ending with the latest, whose top class is `top_class`.
    pub stable_updates: u32,
    /// Time of the first update of that streak.
    pub stable_since: Option<Timestamp>,
    /// Seconds from `stable_since` to `result_time`.
    pub stable_s: Option<i64>,
    /// All scores of the latest update, 0–100.
    pub scores_pct: BTreeMap<String, f64>,
    /// Every update at or before the cut-off, oldest first.
    pub series: Vec<SeriesPoint>,
}

impl ClassifierSnapshot {
    /// A classifier with nothing to report.
    #[must_use]
    pub fn empty(status: ClassifierStatus) -> Self {
        Self {
            status,
            result_time: None,
            lag_s: None,
            number_probes: None,
            n_updates: 0,
            top_class: None,
            top_pct: None,
            stable_updates: 0,
            stable_since: None,
            stable_s: None,
            scores_pct: BTreeMap::new(),
            series: Vec::new(),
        }
    }
}

/// Where a snapshot came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotProvenance {
    /// Software versions.
    pub versions: Versions,
    /// `rules.toml` in force when the snapshot was taken.
    pub rules: InputFile,
    /// Version string of those rules.
    pub rules_version: String,
    /// Every ROBIN file read.
    pub inputs: Vec<InputFile>,
}
