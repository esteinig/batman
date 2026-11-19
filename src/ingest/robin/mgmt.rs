// SPDX-License-Identifier: AGPL-3.0-or-later
//! MGMT promoter methylation results: `<n>_mgmt.csv` after each analysis and `final_mgmt.csv`.
//!
//! ROBIN's R model writes one row with `average` (mean methylation of the promoter CpG sites,
//! %), `sites` (CpG sites used), `avg_coverage`, `pred` (model output) and `status` (ROBIN's
//! own call), plus a free-text `message`. batman needs `average` and `status`; the others are
//! kept when present. batman makes its own call from `average` with the laboratory's cut-off.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::provenance::InputFile;

/// One MGMT result file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MgmtFile {
    /// File name.
    pub name: String,
    /// Analysis number from the name; `None` for `final_mgmt.csv`.
    pub number: Option<u32>,
    /// Mean methylation of the promoter CpG sites, %.
    pub average_pct: f64,
    /// CpG sites used, if reported.
    pub sites: Option<u64>,
    /// Mean coverage of those sites, if reported.
    pub avg_coverage: Option<f64>,
    /// Model output, if reported.
    pub pred: Option<f64>,
    /// ROBIN's own status, e.g. `Methylated`.
    pub robin_status: String,
    /// The file as read.
    pub source: InputFile,
}

/// What an MGMT file name says about its analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MgmtName {
    /// `<n>_mgmt.csv`, written after analysis `n`.
    Numbered(u32),
    /// `final_mgmt.csv`.
    Final,
}

impl MgmtName {
    /// The analysis number; `None` for `final_mgmt.csv`.
    const fn number(self) -> Option<u32> {
        match self {
            Self::Numbered(n) => Some(n),
            Self::Final => None,
        }
    }
}

/// The kind of MGMT file `name` is, or `None` if it is not one.
fn number_of(name: &str) -> Option<MgmtName> {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix("_mgmt.csv")?;
    if stem == "final" {
        return Some(MgmtName::Final);
    }
    if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()) {
        return stem.parse().ok().map(MgmtName::Numbered);
    }
    None
}

/// Reads every MGMT result file in `dir`, oldest analysis first.
///
/// # Errors
///
/// [`Error::Io`] if the directory or a file cannot be read, [`Error::Format`] if a file lacks
/// `average` or `status` or a value does not parse.
///
/// Implements: SRS-ING-006
pub fn load_all(dir: &Path) -> Result<Vec<MgmtFile>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(Error::io(dir))? {
        let entry = entry.map_err(Error::io(dir))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(number) = number_of(&name) else {
            continue;
        };
        if !entry
            .file_type()
            .map_err(Error::io(entry.path()))?
            .is_file()
        {
            continue;
        }
        let path = entry.path();
        let (bytes, source) = read_stable(&path)?;
        out.push(parse(&path, &name, number.number(), &bytes, source)?);
    }
    out.sort_by_key(|f| (f.number.is_none(), f.number, f.source.modified));
    Ok(out)
}

/// Parses one MGMT result file.
///
/// # Errors
///
/// [`Error::Format`] if `average` or `status` is missing, the file has no row, or a value does
/// not parse; `average` must be between 0 and 100.
///
/// Implements: SRS-ING-006
pub fn parse(
    path: &Path,
    name: &str,
    number: Option<u32>,
    bytes: &[u8],
    source: InputFile,
) -> Result<MgmtFile> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|e| Error::format(path, format!("cannot read the header: {e}")))?
        .clone();
    let col = |n: &str| headers.iter().position(|h| h.trim() == n);
    let (Some(avg_col), Some(status_col)) = (col("average"), col("status")) else {
        return Err(Error::format(path, "needs the columns average and status"));
    };
    let row = reader
        .records()
        .next()
        .ok_or_else(|| Error::format(path, "no result row"))?
        .map_err(|e| Error::format(path, format!("row 1: {e}")))?;
    let field = |i: Option<usize>| i.and_then(|i| row.get(i)).map(str::trim);
    let number_in = |what: &str, i: Option<usize>| -> Result<Option<f64>> {
        match field(i) {
            None | Some("" | "NA" | "nan" | "NaN") => Ok(None),
            Some(v) => v
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .map(Some)
                .ok_or_else(|| Error::format(path, format!("{what} {v:?} is not a number"))),
        }
    };
    let average_pct = number_in("average", Some(avg_col))?
        .filter(|a| (0.0..=100.0).contains(a))
        .ok_or_else(|| Error::format(path, "average must be a number between 0 and 100"))?;
    let sites = match number_in("sites", col("sites"))? {
        None => None,
        Some(s) if s >= 0.0 && s.fract() == 0.0 && s < 1e12 =>
        {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked to be a whole number in range"
            )]
            Some(s as u64)
        }
        Some(s) => {
            return Err(Error::format(
                path,
                format!("sites {s} is not a whole number"),
            ));
        }
    };
    Ok(MgmtFile {
        name: name.to_owned(),
        number,
        average_pct,
        sites,
        avg_coverage: number_in("avg_coverage", col("avg_coverage"))?,
        pred: number_in("pred", col("pred"))?,
        robin_status: field(Some(status_col)).unwrap_or_default().to_owned(),
        source,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{MgmtName, load_all, number_of};

    const ROBIN: &str = "\"average\",\"sites\",\"avg_coverage\",\"pred\",\"status\",\"message\"\n23.0449264705882,136,13.7941176470588,9.65132606512493e-14,\"Unmethylated\",\"MGMT promoter methylation status is assessed.\n\nNumber of sites used = 136\"\n";

    /// Verifies: SRS-ING-006
    #[test]
    fn reads_robin_mgmt_files_by_analysis_number() {
        assert_eq!(number_of("12_mgmt.csv"), Some(MgmtName::Numbered(12)));
        assert_eq!(number_of("final_mgmt.csv"), Some(MgmtName::Final));
        assert_eq!(number_of("live_analysis_mgmt_status.csv"), None);
        assert_eq!(number_of("_mgmt.csv"), None);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("2_mgmt.csv"), ROBIN).unwrap();
        std::fs::write(dir.path().join("final_mgmt.csv"), ROBIN).unwrap();
        std::fs::write(
            dir.path().join("1_mgmt.csv"),
            "average,status\n31.5,Methylated\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("1_mgmt.bed"), "not read").unwrap();
        let files = load_all(dir.path()).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["1_mgmt.csv", "2_mgmt.csv", "final_mgmt.csv"]);
        assert_eq!(files[1].sites, Some(136));
        assert!((files[1].average_pct - 23.044_926).abs() < 1e-5);
        assert_eq!(files[1].robin_status, "Unmethylated");
        assert_eq!(files[0].sites, None);
        std::fs::write(
            dir.path().join("3_mgmt.csv"),
            "average,status\n130,Methylated\n",
        )
        .unwrap();
        assert!(load_all(dir.path()).is_err());
        std::fs::write(dir.path().join("3_mgmt.csv"), "avg,status\n13,Methylated\n").unwrap();
        assert!(load_all(dir.path()).is_err());
    }
}
