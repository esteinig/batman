// SPDX-License-Identifier: AGPL-3.0-or-later
//! The validation cohort: finished ROBIN runs with their known diagnosis (`cohort.csv`).
//!
//! | Column | Required | Content |
//! |---|---|---|
//! | `run_id` | yes | The laboratory's ID for the run in the validation file: letters, digits, `.`, `_` and `-`; never a patient identifier |
//! | `sample_dir` | yes | ROBIN sample output directory, relative to `cohort.csv` or absolute |
//! | `family` | yes | WHO CNS5 family of the integrated diagnosis, spelled as in `labels.csv` |
//! | `type` | no | WHO CNS5 type, spelled as in `labels.csv`; empty when only the family is known |
//! | `t0` | no | T0 override (RFC 3339 with offset) when `master.csv` is wrong |
//! | `mgmt` | no | MGMT promoter status by the reference method: `methylated`, `unmethylated` or empty |

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::rules::Loaded;

const COLUMNS: [&str; 6] = ["run_id", "sample_dir", "family", "type", "t0", "mgmt"];

/// MGMT promoter status by the laboratory's reference method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MgmtReference {
    /// Methylated.
    Methylated,
    /// Unmethylated.
    Unmethylated,
}

impl MgmtReference {
    /// Display form.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Methylated => "Methylated",
            Self::Unmethylated => "Unmethylated",
        }
    }
}

/// The known diagnosis of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Truth {
    /// WHO CNS5 family.
    pub family: String,
    /// WHO CNS5 type, if known.
    pub cns5_type: Option<String>,
    /// MGMT reference status, if known.
    pub mgmt: Option<MgmtReference>,
}

/// One run of the cohort.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CohortRun {
    /// The laboratory's run ID.
    pub run_id: String,
    /// ROBIN sample directory, resolved against the cohort file.
    pub sample_dir: PathBuf,
    /// T0 override.
    pub t0: Option<Timestamp>,
    /// Known diagnosis.
    pub truth: Truth,
}

/// The cohort.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cohort {
    /// Runs in file order.
    pub runs: Vec<CohortRun>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Cohort {
    /// Reads `cohort.csv`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if it cannot be read; [`Error::Config`] for a missing or unknown column, an
    /// empty required field, an invalid or duplicate run ID, a T0 without an offset or an
    /// unknown MGMT status. Errors name the line and column, never the diagnosis.
    ///
    /// Implements: SRS-VAL-001
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let value = Self::parse(path, &bytes)?;
        Ok(Loaded { value, source })
    }

    /// Parses cohort CSV `bytes`; `path` names the file in errors and resolves `sample_dir`.
    ///
    /// # Errors
    ///
    /// As [`Cohort::load`].
    ///
    /// Implements: SRS-VAL-001
    pub fn parse(path: &Path, bytes: &[u8]) -> Result<Self> {
        let err = |m: String| Error::config(path, m);
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .flexible(false)
            .trim(csv::Trim::All)
            .from_reader(bytes);
        let headers = reader
            .headers()
            .map_err(|e| err(format!("cannot read the header: {e}")))?
            .clone();
        for h in &headers {
            if !COLUMNS.contains(&h) {
                return Err(err(format!(
                    "unknown column {h:?}; the columns are {}",
                    COLUMNS.join(", ")
                )));
            }
        }
        let col = |n: &str| headers.iter().position(|h| h == n);
        let (Some(id_c), Some(dir_c), Some(fam_c)) =
            (col("run_id"), col("sample_dir"), col("family"))
        else {
            return Err(err(
                "needs the columns run_id, sample_dir and family".to_owned()
            ));
        };
        let (type_c, t0_c, mgmt_c) = (col("type"), col("t0"), col("mgmt"));
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let mut seen = BTreeSet::new();
        let mut runs = Vec::new();
        for (i, row) in reader.records().enumerate() {
            let line = i + 2;
            let row = row.map_err(|e| err(format!("line {line}: {e}")))?;
            let get = |c: Option<usize>| c.and_then(|c| row.get(c)).unwrap_or_default();
            let run_id = get(Some(id_c)).to_owned();
            if !valid_id(&run_id) {
                return Err(err(format!(
                    "line {line}: run_id must be 1 to 64 letters, digits, '.', '_' or '-'"
                )));
            }
            if !seen.insert(run_id.clone()) {
                return Err(err(format!("line {line}: duplicate run_id {run_id}")));
            }
            let dir = get(Some(dir_c));
            if dir.is_empty() {
                return Err(err(format!("line {line}: sample_dir is empty")));
            }
            let family = get(Some(fam_c)).to_owned();
            if family.is_empty() {
                return Err(err(format!("line {line}: family is empty")));
            }
            let cns5_type = Some(get(type_c).to_owned()).filter(|t| !t.is_empty());
            let t0 = match get(t0_c) {
                "" => None,
                v => Some(v.parse::<Timestamp>().map_err(|_| {
                    err(format!(
                        "line {line}: t0 must be an RFC 3339 time with an offset"
                    ))
                })?),
            };
            let mgmt = match get(mgmt_c).to_ascii_lowercase().as_str() {
                "" => None,
                "methylated" => Some(MgmtReference::Methylated),
                "unmethylated" => Some(MgmtReference::Unmethylated),
                _ => {
                    return Err(err(format!(
                        "line {line}: mgmt must be methylated, unmethylated or empty"
                    )));
                }
            };
            let dir = Path::new(dir);
            runs.push(CohortRun {
                run_id,
                sample_dir: if dir.is_absolute() {
                    dir.to_path_buf()
                } else {
                    base.join(dir)
                },
                t0,
                truth: Truth {
                    family,
                    cns5_type,
                    mgmt,
                },
            });
        }
        if runs.is_empty() {
            return Err(err("has no runs".to_owned()));
        }
        Ok(Self { runs })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use std::path::Path;

    use super::{Cohort, MgmtReference};

    fn parse(text: &str) -> crate::error::Result<Cohort> {
        Cohort::parse(Path::new("/v/cohort.csv"), text.as_bytes())
    }

    /// Verifies: SRS-VAL-001
    #[test]
    fn cohort_rows_resolve_and_errors_name_the_line_not_the_diagnosis() {
        let c = parse(
            "run_id,sample_dir,family,type,t0,mgmt\n\
             R1,runs/R1,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",,methylated\n\
             R2,/data/R2,Embryonal tumour,,2026-11-03T01:00:00Z,\n",
        )
        .unwrap();
        assert_eq!(c.runs.len(), 2);
        assert_eq!(c.runs[0].sample_dir, Path::new("/v/runs/R1"));
        assert_eq!(
            c.runs[0].truth.cns5_type.as_deref(),
            Some("Glioblastoma, IDH-wildtype")
        );
        assert_eq!(c.runs[0].truth.mgmt, Some(MgmtReference::Methylated));
        assert_eq!(c.runs[1].sample_dir, Path::new("/data/R2"));
        assert!(c.runs[1].t0.is_some() && c.runs[1].truth.cns5_type.is_none());

        let cases = [
            ("run_id,sample_dir\nR1,x\n", "needs the columns"),
            (
                "run_id,sample_dir,family,diagnosis\nR1,x,F,y\n",
                "unknown column",
            ),
            (
                "run_id,sample_dir,family\nR1,x,F\nR1,y,G\n",
                "line 3: duplicate run_id",
            ),
            (
                "run_id,sample_dir,family\nSmith J,x,F\n",
                "line 2: run_id must be",
            ),
            (
                "run_id,sample_dir,family\nR1,x,\n",
                "line 2: family is empty",
            ),
            (
                "run_id,sample_dir,family,t0\nR1,x,F,2026-11-03T01:00\n",
                "t0 must be",
            ),
            (
                "run_id,sample_dir,family,mgmt\nR1,x,Secret,partly\n",
                "mgmt must be",
            ),
            ("run_id,sample_dir,family\n", "has no runs"),
        ];
        for (text, want) in cases {
            let e = parse(text).unwrap_err().to_string();
            assert!(e.contains(want), "{e}");
            assert!(!e.contains("Secret"), "{e}");
        }
    }
}
