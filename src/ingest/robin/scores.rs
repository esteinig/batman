// SPDX-License-Identifier: AGPL-3.0-or-later
//! Classifier score files (`sturgeon_scores.csv`, `NanoDX_scores.csv`, `PanNanoDX_scores.csv`,
//! `random_forest_scores.csv`) → time series with scores on the 0–100 scale.
//!
//! Format (ROBIN 0.5.x): a header row; `timestamp` (epoch milliseconds); one column per class;
//! `number_probes` for every classifier except the random forest. Rows are appended as ROBIN
//! updates the result. A column with an empty name, or named `Unnamed: 0`, is a pandas index
//! and is ignored.

use std::path::Path;

use jiff::Timestamp;

use crate::error::{Error, Result};
use crate::model::ClassifierId;
use crate::model::provenance::InputFile;

/// Tolerance for scores just outside their range from floating-point rounding in ROBIN.
const SCALE_TOLERANCE: f64 = 1e-6;

/// Scaled scores are rounded to this many parts per unit (6 decimals on the 0–100 scale), so
/// that a score written as 0.57 is 57 and not 56.99999999999999, and compares as expected with a
/// threshold of 57. ROBIN writes at most 4 decimals on the 0–1 scale.
const SCORE_RESOLUTION: f64 = 1e6;

/// A raw score on the 0–100 scale: multiplied by `factor`, rounded to [`SCORE_RESOLUTION`] and
/// clamped to 0–100.
///
/// Implements: SRS-ING-002
#[must_use]
pub fn to_percent(raw: f64, factor: f64) -> f64 {
    ((raw * factor * SCORE_RESOLUTION).round() / SCORE_RESOLUTION).clamp(0.0, 100.0)
}

/// One update of a classifier.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreRow {
    /// When ROBIN wrote the update.
    pub time: Timestamp,
    /// CpG sites used, where ROBIN reports it.
    pub number_probes: Option<u64>,
    /// Scores (0–100), aligned with [`ScoreSeries::classes`].
    pub scores_pct: Vec<f64>,
}

/// The full history of one classifier.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreSeries {
    /// Which classifier.
    pub classifier: ClassifierId,
    /// Raw class labels, in file order.
    pub classes: Vec<String>,
    /// Updates sorted by time.
    pub rows: Vec<ScoreRow>,
    /// The file the series was read from.
    pub source: InputFile,
}

/// Parses a score file.
///
/// # Errors
///
/// [`Error::Format`] if the `timestamp` column, the `number_probes` column (except for the
/// random forest) or every class column is missing; if a value is not a number; if a score is
/// not finite or is outside the classifier's scale; or if two rows have the same timestamp.
///
/// Implements: SRS-ING-001, SRS-ING-002
pub fn parse(
    classifier: ClassifierId,
    path: &Path,
    bytes: &[u8],
    source: InputFile,
) -> Result<ScoreSeries> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|e| Error::format(path, e.to_string()))?
        .clone();

    let mut time_col = None;
    let mut probes_col = None;
    let mut class_cols = Vec::new();
    for (index, name) in headers.iter().enumerate() {
        if name.is_empty() || name.starts_with("Unnamed:") {
            continue;
        }
        if name.eq_ignore_ascii_case("timestamp") {
            time_col = Some(index);
        } else if name.eq_ignore_ascii_case("number_probes") {
            probes_col = Some(index);
        } else {
            class_cols.push((index, name.to_owned()));
        }
    }
    let time_col = time_col.ok_or_else(|| Error::format(path, "no timestamp column"))?;
    if classifier.has_probe_count() && probes_col.is_none() {
        return Err(Error::format(path, "no number_probes column"));
    }
    if class_cols.is_empty() {
        return Err(Error::format(path, "no class columns"));
    }

    let factor = classifier.to_percent_factor();
    let max_raw = 100.0 / factor;
    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let line = index + 2;
        let record = record.map_err(|e| Error::format(path, format!("line {line}: {e}")))?;
        if record.iter().all(str::is_empty) {
            continue;
        }
        let field = |col: usize| record.get(col).unwrap_or("");
        let time = parse_epoch_ms(field(time_col))
            .map_err(|m| Error::format(path, format!("line {line}: timestamp {m}")))?;
        let number_probes = probes_col
            .map(|col| parse_count(field(col)))
            .transpose()
            .map_err(|m| Error::format(path, format!("line {line}: number_probes {m}")))?;
        let mut scores_pct = Vec::with_capacity(class_cols.len());
        for (col, name) in &class_cols {
            let raw: f64 = field(*col).parse().map_err(|_| {
                Error::format(
                    path,
                    format!(
                        "line {line}: score for {name:?} is not a number: {:?}",
                        field(*col)
                    ),
                )
            })?;
            if !raw.is_finite() || raw < -SCALE_TOLERANCE || raw > max_raw + SCALE_TOLERANCE {
                return Err(Error::format(
                    path,
                    format!(
                        "line {line}: score {raw} for {name:?} is outside 0–{max_raw} for {}",
                        classifier.display_name()
                    ),
                ));
            }
            scores_pct.push(to_percent(raw, factor));
        }
        rows.push(ScoreRow {
            time,
            number_probes,
            scores_pct,
        });
    }
    rows.sort_by_key(|r| r.time);
    if let Some(pair) = rows.windows(2).find(|w| w[0].time == w[1].time) {
        return Err(Error::format(
            path,
            format!("two updates have the same timestamp {}", pair[0].time),
        ));
    }
    Ok(ScoreSeries {
        classifier,
        classes: class_cols.into_iter().map(|(_, name)| name).collect(),
        rows,
        source,
    })
}

/// Parses epoch milliseconds, written by ROBIN as an integer or an integral float.
fn parse_epoch_ms(s: &str) -> std::result::Result<Timestamp, String> {
    let ms = if let Ok(ms) = s.parse::<i64>() {
        ms
    } else {
        let f: f64 = s.parse().map_err(|_| format!("is not a number: {s:?}"))?;
        if !f.is_finite() || f.fract() != 0.0 || f.abs() > 9.0e15 {
            return Err(format!("is not whole milliseconds: {s:?}"));
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "checked integral and in range"
        )]
        let ms = f as i64;
        ms
    };
    Timestamp::from_millisecond(ms).map_err(|e| format!("is out of range: {e}"))
}

fn parse_count(s: &str) -> std::result::Result<u64, String> {
    if let Ok(n) = s.parse::<u64>() {
        return Ok(n);
    }
    let f: f64 = s.parse().map_err(|_| format!("is not a number: {s:?}"))?;
    if !f.is_finite() || f < 0.0 || f.fract() != 0.0 || f > 9.0e15 {
        return Err(format!("is not a whole number: {s:?}"));
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked non-negative, integral and in range"
    )]
    let n = f as u64;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use jiff::Timestamp;

    use super::parse;
    use crate::model::ClassifierId;
    use crate::model::provenance::InputFile;

    fn source() -> InputFile {
        InputFile {
            path: "test.csv".into(),
            size: 0,
            modified: Timestamp::UNIX_EPOCH,
            sha256: String::new(),
        }
    }

    fn run(id: ClassifierId, text: &str) -> crate::error::Result<super::ScoreSeries> {
        parse(id, Path::new("test.csv"), text.as_bytes(), source())
    }

    /// Verifies: SRS-ING-001, SRS-ING-002
    #[test]
    fn sturgeon_scores_are_scaled_to_percent() {
        let series = run(
            ClassifierId::Sturgeon,
            "timestamp,GBM_IDHwt,A_IDH,number_probes\n1762173000000,0.971,0.029,41208\n",
        )
        .unwrap();
        assert_eq!(series.classes, ["GBM_IDHwt", "A_IDH"]);
        let row = &series.rows[0];
        assert_eq!(row.number_probes, Some(41_208));
        assert!((row.scores_pct[0] - 97.1).abs() < 1e-9);
        assert_eq!(row.time.as_millisecond(), 1_762_173_000_000);
    }

    /// Verifies: SRS-ING-001, SRS-ING-002
    #[test]
    fn random_forest_scores_stay_on_0_to_100() {
        let series = run(
            ClassifierId::RandomForest,
            "timestamp,GBM,A_IDH\n1762173000000,88.0,12.0\n",
        )
        .unwrap();
        assert!((series.rows[0].scores_pct[0] - 88.0).abs() < 1e-9);
        assert_eq!(series.rows[0].number_probes, None);
    }

    /// Verifies: SRS-ING-002
    #[test]
    fn out_of_scale_and_non_finite_scores_are_rejected() {
        // A 0–100 value in a 0–1 file is a scale error, not a 97 % score.
        let err = run(
            ClassifierId::Nanodx,
            "timestamp,GBM,number_probes\n1762173000000,97.1,100\n",
        )
        .unwrap_err();
        assert!(err.to_string().contains("outside 0–1"), "{err}");
        let err = run(
            ClassifierId::Nanodx,
            "timestamp,GBM,number_probes\n1762173000000,NaN,100\n",
        )
        .unwrap_err();
        assert!(err.to_string().contains("outside"), "{err}");
        let err = run(
            ClassifierId::RandomForest,
            "timestamp,GBM\n1762173000000,101\n",
        )
        .unwrap_err();
        assert!(err.to_string().contains("outside 0–100"), "{err}");
    }

    /// Verifies: SRS-ING-001
    #[test]
    fn rows_are_sorted_and_pandas_index_ignored() {
        let series = run(
            ClassifierId::Pannanodx,
            ",timestamp,GBM,number_probes\n0,1762173600000,0.5,20\n1,1762173000000,0.4,10\n",
        )
        .unwrap();
        assert_eq!(series.classes, ["GBM"]);
        assert_eq!(series.rows[0].number_probes, Some(10));
        assert_eq!(series.rows[1].number_probes, Some(20));
    }

    /// Verifies: SRS-ING-001
    #[test]
    fn missing_columns_duplicates_and_empty_files_are_handled() {
        assert!(run(ClassifierId::Sturgeon, "GBM,number_probes\n0.5,1\n").is_err());
        assert!(run(ClassifierId::Sturgeon, "timestamp,GBM\n1762173000000,0.5\n").is_err());
        assert!(run(ClassifierId::Sturgeon, "timestamp,number_probes\n1,1\n").is_err());
        assert!(
            run(
                ClassifierId::Sturgeon,
                "timestamp,GBM,number_probes\n1762173000000,0.5,1\n1762173000000,0.6,2\n"
            )
            .is_err()
        );
        let empty = run(ClassifierId::Sturgeon, "timestamp,GBM,number_probes\n").unwrap();
        assert!(empty.rows.is_empty());
        let float_ms = run(
            ClassifierId::Sturgeon,
            "timestamp,GBM,number_probes\n1762173000000.0,0.5,10.0\n",
        )
        .unwrap();
        assert_eq!(float_ms.rows[0].number_probes, Some(10));
    }
}
