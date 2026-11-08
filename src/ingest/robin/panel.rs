// SPDX-License-Identifier: AGPL-3.0-or-later
//! Panel check (§3.2 rule 7): the run must have used the panel the rules were validated for,
//! and the panel BED on disk must be the validated one. This is also the seam where the
//! optional multi-panel extension selects an assay profile.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::ingest::robin::master::RunInfo;
use crate::model::provenance::InputFile;
use crate::model::rules::Rules;

/// Outcome of a passed panel check, recorded in the snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCheck {
    /// `analysis_panel` from `master.csv`.
    pub analysis_panel: String,
    /// `expected_panel` from `rules.toml`.
    pub expected_panel: String,
    /// The panel BED that was hashed.
    pub bed: InputFile,
    /// `panel_bed_sha256` from `rules.toml`.
    pub expected_bed_sha256: String,
}

/// Checks the run's panel and the panel BED against the rules.
///
/// # Errors
///
/// [`Error::PanelMismatch`] if `analysis_panel` differs from `expected_panel` (exact match),
/// [`Error::PanelBedMismatch`] if the BED's SHA-256 differs from `panel_bed_sha256`, or an I/O
/// error if the BED cannot be read.
///
/// Implements: SRS-ING-004
pub fn check(run: &RunInfo, rules: &Rules, bed_path: &Path) -> Result<PanelCheck> {
    if run.analysis_panel != rules.expected_panel {
        return Err(Error::PanelMismatch {
            expected: rules.expected_panel.clone(),
            found: run.analysis_panel.clone(),
        });
    }
    let (_, bed) = read_stable(bed_path)?;
    if !bed.sha256.eq_ignore_ascii_case(&rules.panel_bed_sha256) {
        return Err(Error::PanelBedMismatch {
            path: bed_path.to_path_buf(),
            expected: rules.panel_bed_sha256.to_ascii_lowercase(),
            found: bed.sha256,
        });
    }
    Ok(PanelCheck {
        analysis_panel: run.analysis_panel.clone(),
        expected_panel: rules.expected_panel.clone(),
        bed,
        expected_bed_sha256: rules.panel_bed_sha256.to_ascii_lowercase(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;

    use super::check;
    use crate::error::Error;
    use crate::ingest::fsutil::sha256_hex;
    use crate::ingest::robin::master::RunInfo;
    use crate::model::rules::tests::rules;

    fn run(panel: &str) -> RunInfo {
        RunInfo {
            run_starts: vec!["2026-11-03T12:31:02Z".parse().unwrap()],
            analysis_panel: panel.into(),
            fields: BTreeMap::new(),
        }
    }

    /// Verifies: SRS-ING-004
    #[test]
    fn matching_panel_and_bed_pass() {
        let dir = tempfile::tempdir().unwrap();
        let bed = dir.path().join("rCNS2_panel_name_uniq.bed");
        fs::write(&bed, "chr1\t1\t100\tGENE\n").unwrap();
        let mut rules = rules();
        rules.panel_bed_sha256 = sha256_hex(b"chr1\t1\t100\tGENE\n").to_ascii_uppercase();
        let checked = check(&run("rCNS2"), &rules, &bed).unwrap();
        assert_eq!(checked.analysis_panel, "rCNS2");
        assert_eq!(checked.bed.sha256, checked.expected_bed_sha256);
    }

    /// Verifies: SRS-ING-004
    #[test]
    fn other_panels_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bed = dir.path().join("panel.bed");
        fs::write(&bed, "x").unwrap();
        for panel in ["AML", "rcns2", "MyCustomPanel"] {
            assert!(matches!(
                check(&run(panel), &rules(), &bed),
                Err(Error::PanelMismatch { .. })
            ));
        }
    }

    /// Verifies: SRS-ING-004
    #[test]
    fn changed_bed_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bed = dir.path().join("panel.bed");
        fs::write(&bed, "edited").unwrap();
        assert!(matches!(
            check(&run("rCNS2"), &rules(), &bed),
            Err(Error::PanelBedMismatch { .. })
        ));
    }
}
