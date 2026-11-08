// SPDX-License-Identifier: AGPL-3.0-or-later
//! `master.csv`: run metadata and counters written by ROBIN.
//!
//! batman needs `run_time` (sequencing start, T0) and `analysis_panel`. ROBIN stores list
//! values as Python list literals, e.g. `['2026-11-03T12:31:02+00:00']`: brackets and quotes
//! are stripped and a run with several starts uses the earliest. Every other column is kept as
//! text for the provenance appendix.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Run metadata from `master.csv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunInfo {
    /// Sequencing start times, earliest first.
    pub run_starts: Vec<Timestamp>,
    /// ROBIN panel the analysis used.
    pub analysis_panel: String,
    /// Every column of the first row, as written (brackets and quotes stripped).
    pub fields: BTreeMap<String, String>,
}

impl RunInfo {
    /// T0: the earliest sequencing start.
    #[must_use]
    pub fn t0(&self) -> Option<Timestamp> {
        self.run_starts.first().copied()
    }
}

/// Parses `master.csv`.
///
/// # Errors
///
/// [`Error::Format`] if there is no data row, `run_time` or `analysis_panel` is missing or
/// empty, a time has no UTC offset or does not parse, or rows disagree on the panel.
///
/// Implements: SRS-ING-003
pub fn parse(path: &Path, bytes: &[u8]) -> Result<RunInfo> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader
        .headers()
        .map_err(|e| Error::format(path, e.to_string()))?
        .clone();
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| Error::format(path, e.to_string()))?;
        let row: BTreeMap<String, String> = headers
            .iter()
            .zip(record.iter())
            .filter(|(h, _)| !h.is_empty() && !h.starts_with("Unnamed:"))
            .map(|(h, v)| (h.to_owned(), strip_list(v).join(", ")))
            .collect();
        rows.push((row, record));
    }
    let Some((fields, _)) = rows.first() else {
        return Err(Error::format(path, "no data row"));
    };
    let column = |name: &str| headers.iter().position(|h| h == name);
    let time_col = column("run_time").ok_or_else(|| Error::format(path, "no run_time column"))?;
    let panel_col =
        column("analysis_panel").ok_or_else(|| Error::format(path, "no analysis_panel column"))?;

    let mut run_starts = Vec::new();
    let mut panels = Vec::new();
    for (_, record) in &rows {
        for value in strip_list(record.get(time_col).unwrap_or("")) {
            let time: Timestamp = value.parse().map_err(|e| {
                Error::format(
                    path,
                    format!("run_time {value:?} is not a time with a UTC offset: {e}"),
                )
            })?;
            run_starts.push(time);
        }
        panels.extend(strip_list(record.get(panel_col).unwrap_or("")));
    }
    run_starts.sort();
    run_starts.dedup();
    panels.sort();
    panels.dedup();
    if run_starts.is_empty() {
        return Err(Error::format(path, "run_time is empty"));
    }
    let analysis_panel = match panels.as_slice() {
        [] => return Err(Error::format(path, "analysis_panel is empty")),
        [one] => one.clone(),
        many => {
            return Err(Error::format(
                path,
                format!("analysis_panel has several values: {many:?}"),
            ));
        }
    };
    Ok(RunInfo {
        run_starts,
        analysis_panel,
        fields: fields.clone(),
    })
}

/// Splits a Python list literal (`['a', 'b']`) or a plain value into its items.
fn strip_list(value: &str) -> Vec<String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(value);
    inner
        .split(',')
        .map(|item| item.trim().trim_matches(|c| c == '\'' || c == '"').trim())
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{parse, strip_list};

    /// Verifies: SRS-ING-003
    #[test]
    fn run_time_brackets_and_quotes_are_stripped() {
        let text = "sample_id,run_time,analysis_panel,flowcell_ids\nTEST001,\"['2026-11-03T12:31:02+00:00']\",\"['rCNS2']\",\"['PBA12345']\"\n";
        let info = parse(Path::new("master.csv"), text.as_bytes()).unwrap();
        assert_eq!(info.t0().unwrap().to_string(), "2026-11-03T12:31:02Z");
        assert_eq!(info.analysis_panel, "rCNS2");
        assert_eq!(info.fields["flowcell_ids"], "PBA12345");
    }

    /// Verifies: SRS-ING-003
    #[test]
    fn earliest_of_several_run_starts_is_t0() {
        let text = "run_time,analysis_panel\n\"['2026-11-03T14:00:00+00:00', '2026-11-03T12:31:02+00:00']\",rCNS2\n";
        let info = parse(Path::new("master.csv"), text.as_bytes()).unwrap();
        assert_eq!(info.run_starts.len(), 2);
        assert_eq!(info.t0().unwrap().to_string(), "2026-11-03T12:31:02Z");
    }

    /// Verifies: SRS-ING-003
    #[test]
    fn times_without_offset_and_missing_columns_are_rejected() {
        let path = Path::new("master.csv");
        assert!(
            parse(
                path,
                b"run_time,analysis_panel\n2026-11-03T12:31:02,rCNS2\n"
            )
            .is_err()
        );
        assert!(parse(path, b"run_time\n2026-11-03T12:31:02Z\n").is_err());
        assert!(parse(path, b"run_time,analysis_panel\n").is_err());
        assert!(parse(path, b"run_time,analysis_panel\n[],rCNS2\n").is_err());
    }

    /// Verifies: SRS-ING-003
    #[test]
    fn python_list_literals_split_into_items() {
        assert_eq!(strip_list("['a', \"b\"]"), ["a", "b"]);
        assert_eq!(strip_list("rCNS2"), ["rCNS2"]);
        assert!(strip_list("[]").is_empty());
    }
}
