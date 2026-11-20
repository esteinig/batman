// SPDX-License-Identifier: AGPL-3.0-or-later
//! ROBIN sample output directory (`<robin-work-dir>/<sample_id>/`), read natively.
//!
//! `master.csv` and the four classifier score files feed every report. The final report adds
//! the MGMT result files, target and genome coverage, and the exporter's JSON with copy
//! number, fusions, the ROBIN version and the model asset check. Every file is optional except
//! `master.csv`: what is missing is recorded and cannot be reported.

pub mod coverage;
pub mod export;
pub mod master;
pub mod mgmt;
pub mod panel;
pub mod scores;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::ingest::fsutil::{find_ci, read_stable};
use crate::model::ClassifierId;
use crate::model::provenance::InputFile;

use self::master::RunInfo;
use self::scores::ScoreSeries;

/// Everything read from one ROBIN sample directory.
#[derive(Debug, Clone, PartialEq)]
pub struct RobinSample {
    /// The sample directory.
    pub dir: PathBuf,
    /// ROBIN sample ID: the directory name.
    pub sample_id: String,
    /// Run metadata.
    pub run: RunInfo,
    /// `master.csv` as read.
    pub master_file: InputFile,
    /// Score history of each classifier whose file exists.
    pub scores: BTreeMap<ClassifierId, ScoreSeries>,
    /// Every MGMT result file, oldest analysis first.
    pub mgmt: Vec<mgmt::MgmtFile>,
    /// Target coverage, if written.
    pub targets: Option<coverage::Targets>,
    /// Per-contig coverage, if written.
    pub genome: Option<coverage::Genome>,
    /// The exporter's JSON, if written.
    pub export: Option<export::LoadedExport>,
}

impl RobinSample {
    /// Reads `master.csv`, every classifier score file present in `dir`, the MGMT and coverage
    /// files and the exporter's JSON.
    ///
    /// A missing score file is not an error: the classifier is recorded as missing in the
    /// snapshot and cannot contribute to a call.
    ///
    /// # Errors
    ///
    /// [`Error::Missing`] if `dir` or `master.csv` does not exist; any error from reading or
    /// parsing the files.
    ///
    /// Implements: SRS-ING-001, SRS-ING-003, SRS-ING-005, SRS-ING-006, SRS-ING-007, SRS-ING-009
    pub fn load(dir: &Path) -> Result<Self> {
        if !dir.is_dir() {
            return Err(Error::Missing {
                path: dir.to_path_buf(),
            });
        }
        let sample_id = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| Error::format(dir, "cannot take the sample ID from this path"))?;

        let master_path = find_ci(dir, "master.csv")?.ok_or_else(|| Error::Missing {
            path: dir.join("master.csv"),
        })?;
        let (bytes, master_file) = read_stable(&master_path)?;
        let run = master::parse(&master_path, &bytes)?;

        let mut scores = BTreeMap::new();
        for id in ClassifierId::KNOWN {
            // Which classifiers must be present depends on the rules' profile; the snapshot
            // records a configured classifier without a score file as missing.
            let Some(path) = find_ci(dir, id.score_file())? else {
                log::debug!("{sample_id}: no {} found", id.score_file());
                continue;
            };
            let (bytes, source) = read_stable(&path)?;
            let series = scores::parse(id, &path, &bytes, source)?;
            log::debug!(
                "{sample_id}: {} has {} updates and {} classes",
                id.display_name(),
                series.rows.len(),
                series.classes.len()
            );
            scores.insert(id, series);
        }
        let mgmt = mgmt::load_all(dir)?;
        let targets = coverage::load_targets(dir)?;
        let genome = coverage::load_genome(dir)?;
        let export = match find_ci(dir, export::FILE)? {
            Some(path) => Some(export::load(&path, &sample_id)?),
            None => None,
        };
        log::debug!(
            "{sample_id}: {} MGMT files, target coverage {}, genome coverage {}, export {}",
            mgmt.len(),
            if targets.is_some() { "yes" } else { "no" },
            if genome.is_some() { "yes" } else { "no" },
            if export.is_some() { "yes" } else { "no" }
        );
        Ok(Self {
            dir: dir.to_path_buf(),
            sample_id,
            run,
            master_file,
            scores,
            mgmt,
            targets,
            genome,
            export,
        })
    }

    /// Every file read, in a stable order: `master.csv`, then the score files.
    #[must_use]
    pub fn inputs(&self) -> Vec<InputFile> {
        std::iter::once(self.master_file.clone())
            .chain(self.scores.values().map(|s| s.source.clone()))
            .collect()
    }
}
