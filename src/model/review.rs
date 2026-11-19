// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pathologist's review (`review.toml`): who reported, the report comment, verbal
//! communications of the result and any override of the proposed confidence, with its reason;
//! for a final report also the layered integrated diagnosis and the copy number review.
//!
//! Written by the reporting pathologist for each report. Its free text can name the patient, so
//! nothing from it is logged or quoted in an error message: errors name the field and position.

use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::rules::Loaded;

/// Contents of `review.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    /// Roster account (`[[staff]] account` in `lab.toml`) of the reporting pathologist.
    pub reported_by: String,
    /// Report comment, printed on page 1.
    #[serde(default)]
    pub comment: String,
    /// The reported result, when it differs from the proposal or `auto_tier = false`.
    #[serde(default)]
    pub result: Option<ResultOverride>,
    /// Verbal communications of the result (phone or in person), in time order.
    #[serde(default)]
    pub verbal: Vec<Verbal>,
    /// Final report: the copy number plot was inspected and the calls are confirmed (needed
    /// when `[cnv] require_visual_review` is set).
    #[serde(default)]
    pub cnv_reviewed: bool,
    /// Final report: the layered integrated diagnosis (WHO CNS5).
    #[serde(default)]
    pub integrated: Option<IntegratedDiagnosis>,
}

/// `[integrated]`: the layered integrated diagnosis of the final report (WHO CNS5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegratedDiagnosis {
    /// Layer 1: integrated diagnosis, e.g. `Glioblastoma, IDH-wildtype`.
    pub diagnosis: String,
    /// Layer 2: histopathological classification.
    pub histology: String,
    /// Layer 3: CNS WHO grade, e.g. `CNS WHO grade 4`.
    pub grade: String,
    /// Layer 4: molecular information, in the pathologist's words.
    #[serde(default)]
    pub molecular: String,
}

/// `[result]`: the confidence the pathologist reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultOverride {
    /// Reported confidence.
    pub confidence: Confidence,
    /// Why, in the pathologist's words; printed on the report.
    pub reason: String,
}

/// Confidence of the reported methylation result, highest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// The class is reported without reservation.
    High,
    /// The class is reported, to be interpreted with caution.
    Caution,
    /// No class is reported.
    NoCall,
}

impl Confidence {
    /// Text on the report.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "HIGH CONFIDENCE",
            Self::Caution => "INTERPRET WITH CAUTION",
            Self::NoCall => "NO CALL",
        }
    }

    /// Rank, 0 for the highest.
    fn rank(self) -> u8 {
        match self {
            Self::High => 0,
            Self::Caution => 1,
            Self::NoCall => 2,
        }
    }

    /// Whether `self` is no higher than `other`.
    #[must_use]
    pub fn at_most(self, other: Self) -> bool {
        self.rank() >= other.rank()
    }
}

/// One `[[verbal]]` communication (NPAAC: who gave the result to whom, when, read back).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verbal {
    /// Roster account of the person who gave the result.
    pub given_by: String,
    /// Name and role of the person who received it.
    pub given_to: String,
    /// When, RFC 3339 with offset.
    pub at: Timestamp,
    /// Whether the receiver read the result back.
    pub read_back: bool,
    /// What was communicated.
    #[serde(default)]
    pub note: String,
}

impl Review {
    /// Reads and parses `review.toml`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Format`] if it does not parse or a
    /// required field is empty; the message gives the position or field, never a value.
    ///
    /// Implements: SRS-REV-001
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::format(path, "review file is not valid UTF-8"))?;
        let value: Self = toml::from_str(&text).map_err(|e| {
            let at = e.span().map_or(0, |s| s.start);
            let line = text[..at.min(text.len())].matches('\n').count() + 1;
            Error::format(
                path,
                format!("invalid review at line {line} (unknown field, wrong type or bad time)"),
            )
        })?;
        if let Some(problem) = value.problems().into_iter().next() {
            return Err(Error::format(path, problem));
        }
        Ok(Loaded { value, source })
    }

    /// Empty required fields, by name.
    ///
    /// Implements: SRS-REV-001, SRS-REV-004
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.reported_by.trim().is_empty() {
            out.push("reported_by is empty".to_owned());
        }
        if let Some(r) = &self.result
            && r.reason.trim().is_empty()
        {
            out.push("[result] reason is empty: an override needs a reason".to_owned());
        }
        for (i, v) in self.verbal.iter().enumerate() {
            if v.given_by.trim().is_empty() || v.given_to.trim().is_empty() {
                out.push(format!(
                    "[[verbal]] entry {}: given_by and given_to must be set",
                    i + 1
                ));
            }
        }
        if self.verbal.windows(2).any(|w| w[1].at < w[0].at) {
            out.push("[[verbal]] entries are not in time order".to_owned());
        }
        if let Some(i) = &self.integrated {
            for (name, value) in [
                ("diagnosis", &i.diagnosis),
                ("histology", &i.histology),
                ("grade", &i.grade),
            ] {
                if value.trim().is_empty() {
                    out.push(format!("[integrated] {name} is empty"));
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{Confidence, Review};

    /// Verifies: SRS-REV-004
    #[test]
    fn integrated_diagnosis_layers_must_be_filled() {
        let mut r: Review = toml::from_str(
            "reported_by = \"a\"\ncnv_reviewed = true\n[integrated]\ndiagnosis = \"Glioblastoma, IDH-wildtype\"\nhistology = \"Glioblastoma\"\ngrade = \"CNS WHO grade 4\"\n",
        )
        .unwrap();
        assert!(r.problems().is_empty());
        assert!(r.cnv_reviewed);
        assert_eq!(r.integrated.as_ref().unwrap().molecular, "");
        r.integrated.as_mut().unwrap().grade = " ".into();
        assert!(r.problems().iter().any(|p| p.contains("grade")));
    }

    const REVIEW: &str = r#"
reported_by = "apathologist"
comment = "Supports the histological impression."

[result]
confidence = "caution"
reason = "Low tumour content on the frozen section."

[[verbal]]
given_by = "apathologist"
given_to = "Dr A Surgeon, neurosurgeon"
at = "2026-11-04T01:45:00+11:00"
read_back = true
note = "Provisional methylation class."
"#;

    /// Verifies: SRS-REV-001
    #[test]
    fn review_parses_and_flags_missing_fields() {
        let r: Review = toml::from_str(REVIEW).unwrap();
        assert!(r.problems().is_empty());
        assert_eq!(r.result.as_ref().unwrap().confidence, Confidence::Caution);
        assert!(r.verbal[0].read_back);
        let mut bad = r.clone();
        bad.result.as_mut().unwrap().reason = " ".into();
        bad.verbal[0].given_to = String::new();
        let problems = bad.problems();
        assert!(problems.iter().any(|p| p.contains("reason")));
        assert!(problems.iter().any(|p| p.contains("given_to")));
        assert!(Confidence::NoCall.at_most(Confidence::High));
        assert!(!Confidence::High.at_most(Confidence::Caution));
    }

    /// Verifies: SRS-REV-001
    #[test]
    fn parse_errors_give_the_line_and_never_the_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review.toml");
        std::fs::write(&path, "reported_by = \"x\"\nsecret = \"PATIENT NAME\"\n").unwrap();
        let err = Review::load(&path).unwrap_err().to_string();
        assert!(err.contains("line 2"), "{err}");
        assert!(!err.contains("PATIENT"), "{err}");
    }
}
