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
    /// The regions of the BED, for gene positions (not recorded: the hash identifies them).
    #[serde(skip)]
    pub regions: Vec<BedRegion>,
}

/// One region of the panel BED.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BedRegion {
    /// Chromosome.
    pub chrom: String,
    /// Start (0-based).
    pub start: u64,
    /// End.
    pub end: u64,
    /// Gene names in the name column (ROBIN joins several with commas).
    pub names: Vec<String>,
}

impl PanelCheck {
    /// Every gene the BED names, once each, in BED order.
    #[must_use]
    pub fn gene_names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for n in self.regions.iter().flat_map(|r| &r.names) {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    /// Span of `gene` in the panel BED: its chromosome and the smallest interval covering every
    /// region that names it; `None` if no region names it.
    #[must_use]
    pub fn gene_span(&self, gene: &str) -> Option<(String, u64, u64)> {
        let mut span: Option<(String, u64, u64)> = None;
        for r in self
            .regions
            .iter()
            .filter(|r| r.names.iter().any(|n| n == gene))
        {
            span = Some(match span {
                None => (r.chrom.clone(), r.start, r.end),
                Some((c, s, e)) if c == r.chrom => (c, s.min(r.start), e.max(r.end)),
                Some(other) => other,
            });
        }
        span
    }
}

/// Parses the regions of a BED file: lines with chromosome, start, end and name.
fn regions(path: &Path, bytes: &[u8]) -> Result<Vec<BedRegion>> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("track")
            || line.starts_with("browser")
        {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            return Err(Error::format(
                path,
                format!("line {}: fewer than 3 columns", i + 1),
            ));
        }
        let num = |v: &str| {
            v.trim().parse::<u64>().map_err(|_| {
                Error::format(path, format!("line {}: {v:?} is not a position", i + 1))
            })
        };
        out.push(BedRegion {
            chrom: cols[0].to_owned(),
            start: num(cols[1])?,
            end: num(cols[2])?,
            names: cols
                .get(3)
                .map(|n| {
                    n.split(',')
                        .map(|g| g.trim().to_owned())
                        .filter(|g| !g.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    Ok(out)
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
    let (bytes, bed) = read_stable(bed_path)?;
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
        regions: regions(bed_path, &bytes)?,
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
        let text = "chr1\t1\t100\tGENE\nchr9\t200\t300\tCDKN2A,CDKN2B\nchr9\t150\t220\tCDKN2A\n";
        fs::write(&bed, text).unwrap();
        let mut rules = rules();
        rules.panel_bed_sha256 = sha256_hex(text.as_bytes()).to_ascii_uppercase();
        let checked = check(&run("rCNS2"), &rules, &bed).unwrap();
        assert_eq!(checked.analysis_panel, "rCNS2");
        assert_eq!(checked.bed.sha256, checked.expected_bed_sha256);
        assert_eq!(checked.gene_span("CDKN2A"), Some(("chr9".into(), 150, 300)));
        assert_eq!(checked.gene_span("CDKN2B"), Some(("chr9".into(), 200, 300)));
        assert_eq!(checked.gene_span("EGFR"), None);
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
