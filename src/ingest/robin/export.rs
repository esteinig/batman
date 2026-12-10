// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ROBIN exporter's JSON (`batman_export.json`, schema `batman.robin-export/1`).
//!
//! ROBIN keeps copy number and fusion results in `NumPy` and pickle files, which only its Python
//! environment can read. `tools/robin_export.py` reads them there and writes this JSON; batman
//! reads the JSON natively. The script is built into batman ([`EXPORTER`]) and records its own
//! SHA-256, so batman knows whether the export came from the exporter validated with this
//! build.

use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::{read_stable, sha256_hex};
use crate::model::provenance::InputFile;

/// File name of the export in the sample directory (plan §5.2).
pub const FILE: &str = "batman_export.json";

/// Schema of the export.
pub const SCHEMA: &str = "batman.robin-export/1";

/// Sample files of the copy number result, as the exporter names them.
pub const CNV_FILES: [&str; 5] = [
    "CNV3.npy",
    "CNV_dict.npy",
    "XYestimate.pkl",
    "CNV.npy",
    "CNV2.npy",
];

/// Sample files of the fusion result.
pub const FUSION_FILES: [&str; 2] = [
    "fusion_candidates_master_processed.pkl",
    "fusion_candidates_all_processed.pkl",
];

/// The exporter script built into this batman (`tools/robin_export.py`), written out by
/// `batman exporter` and run in ROBIN's environment.
///
/// Implements: SRS-EXP-002
pub const EXPORTER: &str = include_str!("../../../tools/robin_export.py");

/// SHA-256 of [`EXPORTER`], which an export from it records as `exporter_sha256`.
///
/// Implements: SRS-EXP-001
#[must_use]
pub fn exporter_sha256() -> String {
    sha256_hex(EXPORTER.as_bytes())
}

/// The export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RobinExport {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// Version of the exporter.
    pub exporter_version: String,
    /// SHA-256 of the exporter script that wrote this file.
    pub exporter_sha256: String,
    /// When it was written.
    pub exported_at: Timestamp,
    /// ROBIN sample ID (the sample directory name).
    pub sample_id: String,
    /// Python version of the ROBIN environment.
    pub python: String,
    /// ROBIN version and assets.
    pub robin: RobinInfo,
    /// Copy number, if ROBIN has written it.
    pub cnv: Option<CnvExport>,
    /// Fusion candidates, if ROBIN has written them.
    pub fusions: Option<FusionExport>,
    /// Every file the exporter read.
    pub sources: Vec<ExportSource>,
}

/// ROBIN version and assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RobinInfo {
    /// Installed ROBIN version, if the exporter could read it.
    pub version: Option<String>,
    /// Model assets against ROBIN's `assets.json`.
    pub assets: AssetCheck,
}

/// Model assets against ROBIN's `assets.json` (RCM-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetCheck {
    /// Version in `assets.json`, if it was found.
    pub manifest: Option<String>,
    /// Whether the model files were hashed.
    pub checked: bool,
    /// One row per asset.
    pub assets: Vec<Asset>,
}

/// One model asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    /// Key in `assets.json`.
    pub key: String,
    /// File name.
    pub name: String,
    /// Asset version.
    pub version: String,
    /// SHA-256 in `assets.json`.
    pub expected_sha256: String,
    /// SHA-256 of the installed file, if hashed.
    pub sha256: Option<String>,
    /// `ok`, `mismatch`, `missing` or `not_checked`.
    pub status: String,
}

/// ROBIN's normalised copy number track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnvExport {
    /// Source file (`CNV3.npy`).
    pub source: String,
    /// Bin width in base pairs.
    pub bin_width: u64,
    /// Variance of the analysis, if finite.
    pub variance: Option<f64>,
    /// ROBIN's sex estimate (`XY`, `XX` or `unknown`).
    pub sex_estimate: String,
    /// Chromosome arm spans from the cytoband file.
    pub arms: Vec<ArmSpan>,
    /// Values per bin and chromosome (`null` where not finite): `CNV3.npy`, sample minus
    /// reference in copy number units.
    pub chromosomes: std::collections::BTreeMap<String, Vec<Option<f64>>>,
    /// Absolute copy number (ploidy) per bin and chromosome (`CNV.npy`), from exporter 1.1;
    /// ROBIN 0.6 calls arm changes on log2 of it over the expected copy number.
    #[serde(default)]
    pub ploidy: Option<std::collections::BTreeMap<String, Vec<Option<f64>>>>,
    /// Reference copy number per bin and chromosome (`CNV2.npy`), from exporter 1.1; a bin at
    /// or below 0 is not mappable.
    #[serde(default)]
    pub reference: Option<std::collections::BTreeMap<String, Vec<Option<f64>>>>,
    /// Every band of the cytoband file, for ROBIN's regional analysis (exporter 1.1).
    #[serde(default)]
    pub bands: Vec<Band>,
    /// The first centromere region of each chromosome in ROBIN's `cenSatRegions.bed`
    /// (exporter 1.1); bands overlapping it are not assessed, as in ROBIN's report.
    #[serde(default)]
    pub centromeres: Option<Vec<Region>>,
}

/// One cytoband.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    /// Chromosome, e.g. `chr7`.
    pub chrom: String,
    /// Start (0-based).
    pub start: u64,
    /// End.
    pub end: u64,
    /// Band name, e.g. `p22.3`.
    pub name: String,
}

/// A region of a chromosome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Chromosome.
    pub chrom: String,
    /// Start (0-based).
    pub start: u64,
    /// End.
    pub end: u64,
}

/// One chromosome arm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmSpan {
    /// Chromosome, e.g. `chr7`.
    pub chrom: String,
    /// `p` or `q`.
    pub arm: String,
    /// Start (0-based).
    pub start: u64,
    /// End.
    pub end: u64,
}

/// Fusion candidates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FusionExport {
    /// How candidates were grouped: `robin-breakpoint-validation` or `read-grouping`.
    pub method: String,
    /// Candidates between panel genes, if ROBIN wrote them.
    pub panel: Option<Vec<FusionCandidate>>,
    /// Candidates genome-wide, if ROBIN wrote them.
    pub genome_wide: Option<Vec<FusionCandidate>>,
}

/// One fusion candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FusionCandidate {
    /// First gene, as ROBIN orders the pair.
    pub gene1: String,
    /// Second gene.
    pub gene2: String,
    /// Chromosome of the first gene.
    pub chrom1: String,
    /// Chromosome of the second gene.
    pub chrom2: String,
    /// Aligned span in the first gene.
    pub start1: u64,
    /// End of that span.
    pub end1: u64,
    /// Aligned span in the second gene.
    pub start2: u64,
    /// End of that span.
    pub end2: u64,
    /// Supporting reads.
    pub reads: u32,
}

/// A file the exporter read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSource {
    /// File name.
    pub name: String,
    /// Path as the exporter read it.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// Modification time.
    pub modified: Timestamp,
    /// SHA-256.
    pub sha256: String,
}

impl ExportSource {
    /// As a provenance record.
    #[must_use]
    pub fn input_file(&self) -> InputFile {
        InputFile {
            path: self.path.clone(),
            size: self.size,
            modified: self.modified,
            sha256: self.sha256.clone(),
        }
    }
}

/// The export and the record of its file.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedExport {
    /// The export.
    pub export: RobinExport,
    /// `batman_export.json` as read.
    pub source: InputFile,
}

/// Reads and checks an export: its schema, and that it is of `sample_id`.
///
/// # Errors
///
/// [`Error::Format`] if the file is not a `batman.robin-export/1` export, or
/// [`Error::ExportSampleMismatch`] if it is of another sample.
///
/// Implements: SRS-EXP-001
pub fn load(path: &Path, sample_id: &str) -> Result<LoadedExport> {
    let (bytes, source) = read_stable(path)?;
    let export: RobinExport = serde_json::from_slice(&bytes)
        .map_err(|e| Error::format(path, format!("not a batman ROBIN export: {e}")))?;
    if export.schema != SCHEMA {
        return Err(Error::format(
            path,
            format!("schema {:?} is not {SCHEMA:?}", export.schema),
        ));
    }
    if export.sample_id != sample_id {
        return Err(Error::ExportSampleMismatch {
            path: path.to_path_buf(),
            export: export.sample_id,
            sample: sample_id.to_owned(),
        });
    }
    if let Some(cnv) = &export.cnv
        && cnv.bin_width == 0
    {
        return Err(Error::format(path, "cnv.bin_width is 0"));
    }
    Ok(LoadedExport { export, source })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{EXPORTER, exporter_sha256, load};

    /// Verifies: SRS-EXP-001
    #[test]
    fn the_exporter_is_built_in_and_exports_are_checked() {
        assert!(EXPORTER.contains("batman.robin-export/1"));
        assert_eq!(exporter_sha256().len(), 64);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("batman_export.json");
        std::fs::write(&path, r#"{"schema":"batman.other/1"}"#).unwrap();
        assert!(load(&path, "S1").is_err());
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/robin/TEST001/batman_export.json"
        );
        let ok = load(std::path::Path::new(fixture), "TEST001").unwrap();
        assert_eq!(ok.export.sample_id, "TEST001");
        assert!(matches!(
            load(std::path::Path::new(fixture), "OTHER"),
            Err(crate::error::Error::ExportSampleMismatch { .. })
        ));
    }
}
