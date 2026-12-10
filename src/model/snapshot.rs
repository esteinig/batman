// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frozen, time-pointed snapshot (`batman.snapshot/1`): everything a report is built from.
//! Nothing is read live at render time (§3.2 rule 1).

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::ingest::robin::coverage::{Contig, Target};
use crate::ingest::robin::export::{AssetCheck, Band, FusionCandidate, Region};
use crate::ingest::robin::master::RunInfo;
use crate::ingest::robin::mgmt::MgmtFile;
use crate::ingest::robin::panel::PanelCheck;
use crate::model::ClassifierId;
use crate::model::provenance::{InputFile, Versions};
use crate::model::rules::CnvTrack;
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
    /// MGMT, copy number, fusion and coverage results at the cut-off, for the final report.
    /// Absent in snapshots of batman versions before the final report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub molecular: Option<MolecularSnapshot>,
}

/// MGMT, copy number, fusion and coverage results at the cut-off (plan §4.4 section 3).
///
/// ROBIN keeps only its latest result in these files. A file counts as the result at the
/// cut-off when it was written no later than `window_end` (the cut-off plus `[final]
/// settle_minutes`); a later file reflects data after the cut-off and is listed in `excluded`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MolecularSnapshot {
    /// Minutes after the cut-off that a file may have been written.
    pub settle_minutes: u32,
    /// Cut-off plus `settle_minutes`.
    pub window_end: Timestamp,
    /// The latest MGMT result written by `window_end`.
    pub mgmt: Option<MgmtFile>,
    /// MGMT result files written by `window_end`.
    pub mgmt_analyses: u32,
    /// Depth of each panel target.
    pub targets: Option<TargetCoverage>,
    /// Reads and depth per contig.
    pub genome: Option<GenomeCoverage>,
    /// Copy number.
    pub cnv: Option<CnvSnapshot>,
    /// Fusion candidates.
    pub fusions: Option<FusionSnapshot>,
    /// ROBIN version, exporter and model assets, from the export.
    pub robin: Option<RobinSnapshot>,
    /// The export file, if there was one.
    pub export: Option<InputFile>,
    /// Results not used, and why.
    pub excluded: Vec<String>,
}

/// Depth of each panel target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetCoverage {
    /// The file read.
    pub source: InputFile,
    /// One row per target.
    pub rows: Vec<Target>,
}

/// Reads and depth per contig.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenomeCoverage {
    /// The file read.
    pub source: InputFile,
    /// One row per contig.
    pub rows: Vec<Contig>,
}

/// Copy number values at the cut-off, by arm and by gene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnvSnapshot {
    /// Bin width in base pairs.
    pub bin_width: u64,
    /// Variance of the analysis.
    pub variance: Option<f64>,
    /// ROBIN's sex estimate.
    pub sex_estimate: String,
    /// The track the values are on; `difference` in snapshots of batman 0.6.
    #[serde(default)]
    pub track: CnvTrack,
    /// Whether ROBIN's reference (`CNV2.npy`) masked the bins it cannot map.
    #[serde(default)]
    pub reference_mask: bool,
    /// Bins of each chromosome arm (`None` where not finite or not mappable).
    pub arms: Vec<ArmValues>,
    /// Bins over each gene of the panel BED, in BED order.
    pub genes: Vec<GeneValues>,
    /// The calling track of each chromosome at the analysis bin width (`None` where not
    /// finite or not mappable); empty in snapshots of batman 0.6.
    #[serde(default)]
    pub chromosomes: BTreeMap<String, Vec<Option<f64>>>,
    /// Every cytoband, for ROBIN's regional analysis; the arms when the export has no bands.
    #[serde(default)]
    pub bands: Vec<Band>,
    /// The centromere of each chromosome (ROBIN's `cenSatRegions.bed`).
    #[serde(default)]
    pub centromeres: Vec<Region>,
    /// ROBIN files the values come from.
    pub sources: Vec<InputFile>,
}

/// The bins of one chromosome arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmValues {
    /// Chromosome.
    pub chrom: String,
    /// `p` or `q`.
    pub arm: String,
    /// Start.
    pub start: u64,
    /// End.
    pub end: u64,
    /// Values of the bins inside the arm (`None` where not finite).
    pub values: Vec<Option<f64>>,
}

/// The bins over one gene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneValues {
    /// Gene.
    pub gene: String,
    /// Chromosome, start and end in the panel BED; `None` if the BED does not name the gene.
    pub span: Option<(String, u64, u64)>,
    /// Values of the bins it overlaps.
    pub values: Vec<Option<f64>>,
}

/// Fusion candidates at the cut-off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FusionSnapshot {
    /// How the exporter grouped reads into candidates.
    pub method: String,
    /// Candidates between panel genes.
    pub panel: Option<Vec<FusionCandidate>>,
    /// Candidates genome-wide.
    pub genome_wide: Option<Vec<FusionCandidate>>,
    /// ROBIN files they come from.
    pub sources: Vec<InputFile>,
}

/// ROBIN version, exporter and assets (RCM-010, decision D14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RobinSnapshot {
    /// ROBIN version, if the exporter could read it.
    pub version: Option<String>,
    /// Exporter version.
    pub exporter_version: String,
    /// SHA-256 of the exporter that wrote the export.
    pub exporter_sha256: String,
    /// Whether that is the exporter built into the batman that took the snapshot.
    pub exporter_matches: bool,
    /// Python version of the ROBIN environment.
    pub python: String,
    /// When the export was written.
    pub exported_at: Timestamp,
    /// Model assets against ROBIN's `assets.json`.
    pub assets: AssetCheck,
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
