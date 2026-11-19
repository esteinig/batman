// SPDX-License-Identifier: AGPL-3.0-or-later
//! MGMT promoter methylation results: `<n>_mgmt.csv` after each analysis and `final_mgmt.csv`.
//!
//! ROBIN's R model writes one row with `average` (mean methylation of the promoter CpG sites,
//! %), `sites` (CpG sites used), `avg_coverage`, `pred` (model output) and `status` (ROBIN's
//! own call), plus a free-text `message`. batman needs `average` and `status`; the others are
//! kept when present. batman makes its own call from `average` with the laboratory's cut-off.
//!
//! Beside each result ROBIN keeps the per-cytosine pileup the model read, `<n>_mgmt.bed` (or
//! `<n>_mgmt_mgmt.bed`): bedMethyl, one row per cytosine and strand, modification code `m`
//! (5mC and 5hmC combined). ROBIN 0.6.0 joins column 10 (valid coverage) and column 11
//! (% modified) into one space-separated column 10 for its R script; standard bedMethyl keeps
//! them apart. batman reads both and keeps coverage and % modified per cytosine and strand.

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
    /// The per-cytosine pileup of the same analysis, if ROBIN kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pileup: Option<MgmtSites>,
}

/// Methylation of one cytosine on one strand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MgmtSite {
    /// Chromosome.
    pub chrom: String,
    /// 1-based position of the cytosine.
    pub pos: u64,
    /// `+` or `-`.
    pub strand: char,
    /// Reads with a valid call.
    pub coverage: u32,
    /// Modified, % of valid calls.
    pub pct: f64,
}

/// The per-cytosine pileup of one MGMT analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MgmtSites {
    /// The file as read.
    pub source: InputFile,
    /// Cytosines, as in the file.
    pub rows: Vec<MgmtSite>,
}

/// Parses an MGMT bedMethyl file: rows with modification code `m`, in ROBIN's joined form or
/// standard bedMethyl.
///
/// # Errors
///
/// [`Error::Format`] naming the line if a row has fewer than 10 columns, a position, strand,
/// coverage or percentage does not parse, or a percentage is outside 0–100.
///
/// Implements: SRS-ING-008
pub fn parse_sites(path: &Path, bytes: &[u8]) -> Result<Vec<MgmtSite>> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::format(path, "not UTF-8 text"))?;
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        if line.trim().is_empty() || line.starts_with('#') || line.starts_with("track") {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 10 {
            return Err(Error::format(
                path,
                format!("line {n}: fewer than 10 columns"),
            ));
        }
        if f[3].trim() != "m" {
            continue;
        }
        let bad = |what: &str| Error::format(path, format!("line {n}: {what} does not parse"));
        let start: u64 = f[1].trim().parse().map_err(|_| bad("start"))?;
        let strand = match f[5].trim() {
            "+" => '+',
            "-" => '-',
            _ => return Err(bad("strand")),
        };
        let joined: Vec<&str> = f[9].split_whitespace().collect();
        let (cov, pct) = match joined.as_slice() {
            [c, p] => (*c, *p),
            [c] => (*c, f.get(10).map_or("", |p| p.trim())),
            _ => return Err(bad("coverage")),
        };
        let coverage: u32 = cov.parse().map_err(|_| bad("coverage"))?;
        let pct: f64 = pct
            .parse()
            .ok()
            .filter(|p: &f64| p.is_finite() && (0.0..=100.0).contains(p))
            .ok_or_else(|| bad("% modified (0-100)"))?;
        rows.push(MgmtSite {
            chrom: f[0].trim().to_owned(),
            pos: start + 1,
            strand,
            coverage,
            pct,
        });
    }
    Ok(rows)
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
        let mut file = parse(&path, &name, number.number(), &bytes, source)?;
        let stem = &name[..name.len() - ".csv".len()];
        for bed in [format!("{stem}.bed"), format!("{stem}_mgmt.bed")] {
            let bed = dir.join(bed);
            if bed.is_file() {
                let (bytes, source) = read_stable(&bed)?;
                file.pileup = Some(MgmtSites {
                    rows: parse_sites(&bed, &bytes)?,
                    source,
                });
                break;
            }
        }
        out.push(file);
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
        pileup: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{MgmtName, load_all, number_of, parse_sites};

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
        std::fs::write(dir.path().join("1_mgmt.txt"), "not read").unwrap();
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

    /// Verifies: SRS-ING-008
    #[test]
    fn reads_the_per_cytosine_pileup_in_both_forms() {
        let robin = "chr10\t129467254\t129467255\tm\t12\t+\t129467254\t129467255\t255,0,0\t12 41.67\t41.67\t5\t7\t0\t0\t0\t0\t0\n\
                     chr10\t129467255\t129467256\tm\t9\t-\t129467255\t129467256\t255,0,0\t9 33.33\t33.33\t3\t6\t0\t0\t0\t0\t0\n\
                     chr10\t129467255\t129467256\th\t9\t-\t129467255\t129467256\t255,0,0\t9 0.00\t0.00\t0\t9\t0\t0\t0\t0\t0\n";
        let rows = parse_sites(std::path::Path::new("1_mgmt.bed"), robin.as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].pos, rows[0].strand, rows[0].coverage),
            (129_467_255, '+', 12)
        );
        assert!((rows[1].pct - 33.33).abs() < 1e-9);
        let standard =
            "chr10\t100\t101\tm\t20\t+\t100\t101\t255,0,0\t20\t75.00\t15\t5\t0\t0\t0\t0\t0\n";
        let rows = parse_sites(std::path::Path::new("x.bed"), standard.as_bytes()).unwrap();
        assert_eq!((rows[0].pos, rows[0].coverage), (101, 20));
        assert!((rows[0].pct - 75.0).abs() < 1e-9);
        for bad in [
            "chr10\t100\t101\tm\t20\t+\n",
            "chr10\t100\t101\tm\t20\t*\t100\t101\t0\t20 5\n",
            "chr10\t100\t101\tm\t20\t+\t100\t101\t0\t20 105\n",
        ] {
            let e = parse_sites(std::path::Path::new("x.bed"), bad.as_bytes()).unwrap_err();
            assert!(e.to_string().contains("line 1"), "{e}");
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("1_mgmt.csv"),
            "average,status\n31.5,Methylated\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("1_mgmt.bed"), robin).unwrap();
        let files = load_all(dir.path()).unwrap();
        assert_eq!(files[0].pileup.as_ref().unwrap().rows.len(), 2);
    }
}
