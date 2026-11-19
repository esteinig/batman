// SPDX-License-Identifier: AGPL-3.0-or-later
//! Coverage: `target_coverage.csv` (depth of each panel target; `bed_coverage_main.csv` when it
//! is missing) and `coverage_main.csv` (reads and depth per chromosome).
//!
//! Target files have the columns `chrom,startpos,endpos,name,length,coverage,bases`, where
//! `coverage` is the mean depth (`bases / length`). The genome file has
//! `#rname,startpos,endpos,numreads,covbases,meandepth`, one row per contig.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::{find_ci, read_stable};
use crate::model::provenance::InputFile;

/// Target coverage file, preferred.
pub const TARGET_FILE: &str = "target_coverage.csv";
/// Target coverage file used when [`TARGET_FILE`] is missing.
pub const TARGET_FALLBACK: &str = "bed_coverage_main.csv";
/// Per-contig coverage.
pub const GENOME_FILE: &str = "coverage_main.csv";

/// Depth of one panel target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// Target (gene) name.
    pub name: String,
    /// Chromosome.
    pub chrom: String,
    /// Start.
    pub start: u64,
    /// End.
    pub end: u64,
    /// Mean depth.
    pub depth: f64,
}

/// Reads and depth of one contig.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contig {
    /// Contig name.
    pub name: String,
    /// Length (`endpos`).
    pub length: u64,
    /// Reads.
    pub reads: u64,
    /// Bases covered by at least one read.
    pub covered: u64,
    /// Mean depth.
    pub depth: f64,
}

/// Target coverage with its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Targets {
    /// One row per target.
    pub rows: Vec<Target>,
    /// The file read.
    pub source: InputFile,
}

/// Per-contig coverage with its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Genome {
    /// One row per contig.
    pub rows: Vec<Contig>,
    /// The file read.
    pub source: InputFile,
}

fn table(path: &Path, bytes: &[u8], wanted: &[&str]) -> Result<Vec<Vec<String>>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|e| Error::format(path, format!("cannot read the header: {e}")))?
        .clone();
    let cols: Vec<usize> = wanted
        .iter()
        .map(|w| {
            headers
                .iter()
                .position(|h| h.trim() == *w)
                .ok_or_else(|| Error::format(path, format!("no column {w}")))
        })
        .collect::<Result<_>>()?;
    let mut rows = Vec::new();
    for (i, record) in reader.records().enumerate() {
        let record = record.map_err(|e| Error::format(path, format!("row {}: {e}", i + 1)))?;
        rows.push(
            cols.iter()
                .map(|c| record.get(*c).unwrap_or_default().trim().to_owned())
                .collect(),
        );
    }
    Ok(rows)
}

fn int(path: &Path, row: usize, what: &str, v: &str) -> Result<u64> {
    v.parse::<u64>()
        .or_else(|_| {
            v.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.0 && x.fract() == 0.0 && *x < 1e15)
                .map(|x| {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "checked to be a whole number in range"
                    )]
                    let n = x as u64;
                    n
                })
                .ok_or(())
        })
        .map_err(|()| Error::format(path, format!("row {row}: {what} {v:?} is not a count")))
}

fn real(path: &Path, row: usize, what: &str, v: &str) -> Result<f64> {
    v.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && *x >= 0.0)
        .ok_or_else(|| Error::format(path, format!("row {row}: {what} {v:?} is not a depth")))
}

/// Reads the target coverage of `dir`: [`TARGET_FILE`], or [`TARGET_FALLBACK`] when it is
/// missing; `Ok(None)` when neither exists.
///
/// # Errors
///
/// [`Error::Io`] if the file cannot be read, [`Error::Format`] if a column is missing or a
/// value does not parse.
///
/// Implements: SRS-ING-007
pub fn load_targets(dir: &Path) -> Result<Option<Targets>> {
    let path = match find_ci(dir, TARGET_FILE)? {
        Some(p) => p,
        None => match find_ci(dir, TARGET_FALLBACK)? {
            Some(p) => p,
            None => return Ok(None),
        },
    };
    let (bytes, source) = read_stable(&path)?;
    let rows = table(
        &path,
        &bytes,
        &["chrom", "startpos", "endpos", "name", "coverage"],
    )?
    .into_iter()
    .enumerate()
    .map(|(i, r)| {
        Ok(Target {
            chrom: r[0].clone(),
            start: int(&path, i + 1, "startpos", &r[1])?,
            end: int(&path, i + 1, "endpos", &r[2])?,
            name: r[3].clone(),
            depth: real(&path, i + 1, "coverage", &r[4])?,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(Some(Targets { rows, source }))
}

/// Reads [`GENOME_FILE`] of `dir`; `Ok(None)` when it does not exist.
///
/// # Errors
///
/// As [`load_targets`].
///
/// Implements: SRS-ING-007
pub fn load_genome(dir: &Path) -> Result<Option<Genome>> {
    let Some(path) = find_ci(dir, GENOME_FILE)? else {
        return Ok(None);
    };
    let (bytes, source) = read_stable(&path)?;
    let rows = table(
        &path,
        &bytes,
        &["#rname", "endpos", "numreads", "covbases", "meandepth"],
    )?
    .into_iter()
    .enumerate()
    .map(|(i, r)| {
        Ok(Contig {
            name: r[0].clone(),
            length: int(&path, i + 1, "endpos", &r[1])?,
            reads: int(&path, i + 1, "numreads", &r[2])?,
            covered: int(&path, i + 1, "covbases", &r[3])?,
            depth: real(&path, i + 1, "meandepth", &r[4])?,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(Some(Genome { rows, source }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{load_genome, load_targets};

    /// Verifies: SRS-ING-007
    #[test]
    fn reads_target_coverage_with_fallback_and_genome_coverage() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_targets(dir.path()).unwrap().is_none());
        std::fs::write(
            dir.path().join("bed_coverage_main.csv"),
            "chrom,startpos,endpos,name,length,coverage,bases\nchr7,55019017,55211628,EGFR,192612,41.5,7993398\n",
        )
        .unwrap();
        let t = load_targets(dir.path()).unwrap().unwrap();
        assert_eq!(t.rows[0].name, "EGFR");
        assert!(t.source.path.ends_with("bed_coverage_main.csv"));
        std::fs::write(
            dir.path().join("target_coverage.csv"),
            "chrom,startpos,endpos,name,length,coverage,bases\nchr7,55019017,55211628,EGFR,192612,40.0,7704480\n",
        )
        .unwrap();
        let t = load_targets(dir.path()).unwrap().unwrap();
        assert!(t.source.path.ends_with("target_coverage.csv"));
        assert!((t.rows[0].depth - 40.0).abs() < 1e-9);
        std::fs::write(
            dir.path().join("coverage_main.csv"),
            "#rname,startpos,endpos,numreads,covbases,meandepth\nchr1,1,248956422,120000,90000000,0.42\n",
        )
        .unwrap();
        let g = load_genome(dir.path()).unwrap().unwrap();
        assert_eq!(g.rows[0].reads, 120_000);
        std::fs::write(
            dir.path().join("coverage_main.csv"),
            "#rname,startpos,endpos,numreads,covbases,meandepth\nchr1,1,x,1,1,0.4\n",
        )
        .unwrap();
        assert!(load_genome(dir.path()).is_err());
    }
}
