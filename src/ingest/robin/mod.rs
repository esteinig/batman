// SPDX-License-Identifier: AGPL-3.0-or-later
//! ROBIN sample output directory (`<robin-work-dir>/<sample_id>/`), read natively.
//!
//! v1 reads the files the provisional methylation report needs: `master.csv` and the four
//! classifier score files. MGMT, coverage, the Python exporter's JSON and ROBIN version and
//! asset checks follow with the final report (roadmap phases 2 and 4).

pub mod master;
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
}

impl RobinSample {
    /// Reads `master.csv` and every classifier score file present in `dir`.
    ///
    /// A missing score file is not an error: the classifier is recorded as missing in the
    /// snapshot and cannot contribute to a call.
    ///
    /// # Errors
    ///
    /// [`Error::Missing`] if `dir` or `master.csv` does not exist; any error from reading or
    /// parsing the files.
    ///
    /// Implements: SRS-ING-001, SRS-ING-003, SRS-ING-005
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
        for id in ClassifierId::ALL {
            let Some(path) = find_ci(dir, id.score_file())? else {
                log::warn!("{sample_id}: no {} found", id.score_file());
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
        Ok(Self {
            dir: dir.to_path_buf(),
            sample_id,
            run,
            master_file,
            scores,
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
