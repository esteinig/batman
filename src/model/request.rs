// SPDX-License-Identifier: AGPL-3.0-or-later
//! The test request (`request.json`): patient, specimen, requester and clinical details.
//!
//! Entered by hand in this version (decision D7); later exported from the laboratory information
//! system. It is the only input that holds patient identifiers, so nothing from it is ever
//! logged, used in a file name or quoted in an error message.

use std::path::Path;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::rules::Loaded;
use crate::model::snapshot::Snapshot;

/// Contents of `request.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The patient.
    pub patient: Patient,
    /// The specimen tested.
    pub specimen: Specimen,
    /// Who asked for the test.
    pub requester: Requester,
    /// Relevant clinical information given with the request.
    #[serde(default)]
    pub clinical_details: String,
}

/// Patient identification (NPAAC: full name and date of birth or a unique record number).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patient {
    /// Family name.
    pub family_name: String,
    /// Given names.
    pub given_names: String,
    /// Medical record number (or NHS number, or the jurisdiction's patient identifier).
    pub mrn: String,
    /// Date of birth.
    pub date_of_birth: Date,
    /// Sex as recorded by the requester.
    pub sex: Sex,
}

/// Sex as recorded on the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sex {
    /// Female.
    Female,
    /// Male.
    Male,
    /// Another sex or intersex.
    Other,
    /// Not stated.
    Unknown,
}

impl Sex {
    /// One-letter form for the patient banner.
    #[must_use]
    pub fn short(self) -> &'static str {
        match self {
            Self::Female => "F",
            Self::Male => "M",
            Self::Other => "X",
            Self::Unknown => "U",
        }
    }
}

/// The specimen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specimen {
    /// Laboratory specimen number, e.g. `S26-01234-A`.
    pub id: String,
    /// ROBIN sample ID of the sequencing run; must equal the snapshot's sample ID.
    pub robin_sample_id: String,
    /// Specimen type, e.g. `Fresh tissue`.
    pub kind: String,
    /// Anatomical site, e.g. `Brain, right frontal lobe`.
    pub site: String,
    /// Collection time (RFC 3339 with offset), if known.
    #[serde(default)]
    pub collected: Option<Timestamp>,
    /// Receipt in the laboratory (RFC 3339 with offset), if known.
    #[serde(default)]
    pub received: Option<Timestamp>,
    /// Blast percentage from morphology or flow cytometry, 0–100 (leukaemia profile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blast_pct: Option<u8>,
}

/// The requester.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requester {
    /// Name of the requesting practitioner.
    pub name: String,
    /// Location or unit, e.g. `Neurosurgery theatre 3`.
    #[serde(default)]
    pub location: String,
    /// Provider number or contact.
    #[serde(default)]
    pub contact: String,
}

impl Request {
    /// Reads, parses and validates `request.json`. Unknown fields are rejected; times must carry
    /// a UTC offset.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Format`] if it does not parse or a
    /// required field is empty or inconsistent. Messages name the field, never its value.
    ///
    /// Implements: SRS-REQ-001
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let value: Self = serde_json::from_slice(&bytes).map_err(|e| {
            // serde_json quotes offending values; report the position only.
            Error::format(
                path,
                format!(
                    "invalid request at line {} column {} ({:?})",
                    e.line(),
                    e.column(),
                    e.classify()
                ),
            )
        })?;
        if let Some(problem) = value.problems().into_iter().next() {
            return Err(Error::format(path, problem));
        }
        Ok(Loaded { value, source })
    }

    /// Empty required fields and inconsistent times, by field name.
    ///
    /// Implements: SRS-REQ-001
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let required = [
            ("patient.family_name", &self.patient.family_name),
            ("patient.given_names", &self.patient.given_names),
            ("patient.mrn", &self.patient.mrn),
            ("specimen.id", &self.specimen.id),
            ("specimen.robin_sample_id", &self.specimen.robin_sample_id),
            ("specimen.kind", &self.specimen.kind),
            ("specimen.site", &self.specimen.site),
            ("requester.name", &self.requester.name),
        ];
        for (field, value) in required {
            if value.trim().is_empty() {
                out.push(format!("{field} is empty"));
            }
        }
        if let (Some(collected), Some(received)) = (self.specimen.collected, self.specimen.received)
            && received < collected
        {
            out.push("specimen.received is before specimen.collected".into());
        }
        out
    }

    /// Refuses a request for another specimen than the snapshot.
    ///
    /// # Errors
    ///
    /// [`Error::SampleMismatch`] if `specimen.robin_sample_id` is not the snapshot's sample ID.
    ///
    /// Implements: SRS-REQ-002
    pub fn check_sample(&self, snapshot: &Snapshot) -> Result<()> {
        if self.specimen.robin_sample_id.trim() == snapshot.sample_id {
            Ok(())
        } else {
            Err(Error::SampleMismatch {
                request: self.specimen.robin_sample_id.clone(),
                snapshot: snapshot.sample_id.clone(),
            })
        }
    }

    /// `FAMILY, Given` as printed in the patient banner.
    #[must_use]
    pub fn display_name(&self) -> String {
        format!(
            "{}, {}",
            self.patient.family_name.trim().to_uppercase(),
            self.patient.given_names.trim()
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::Request;

    pub(crate) const REQUEST: &str = r#"{
  "patient": {
    "family_name": "Testpatient",
    "given_names": "Alex",
    "mrn": "TST0000001",
    "date_of_birth": "1970-01-09",
    "sex": "female"
  },
  "specimen": {
    "id": "S26-00001-A",
    "robin_sample_id": "TEST001",
    "kind": "Fresh tissue",
    "site": "Brain, right frontal lobe",
    "collected": "2026-11-03T11:40:00+11:00",
    "received": "2026-11-03T11:52:00+11:00"
  },
  "requester": {
    "name": "Dr A Surgeon",
    "location": "Neurosurgery theatre 3"
  },
  "clinical_details": "Right frontal mass."
}"#;

    pub(crate) fn request() -> Request {
        serde_json::from_str(REQUEST).unwrap()
    }

    /// Verifies: SRS-REQ-001
    #[test]
    fn a_complete_request_has_no_problems() {
        let r = request();
        assert!(r.problems().is_empty());
        assert_eq!(r.display_name(), "TESTPATIENT, Alex");
        assert_eq!(r.patient.sex.short(), "F");
    }

    /// Verifies: SRS-REQ-001
    #[test]
    fn empty_fields_unknown_keys_and_naive_times_are_rejected() {
        let mut r = request();
        r.patient.mrn = " ".into();
        r.specimen.received = Some("2026-11-03T00:00:00Z".parse().unwrap());
        let problems = r.problems();
        assert!(problems.contains(&"patient.mrn is empty".to_owned()));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("before specimen.collected"))
        );
        assert!(problems.iter().all(|p| !p.contains("TST0000001")));
        let naive = REQUEST.replace("11:40:00+11:00", "11:40:00");
        assert!(serde_json::from_str::<Request>(&naive).is_err());
        let unknown = REQUEST.replace(
            "\"clinical_details\"",
            "\"ward\": \"x\", \"clinical_details\"",
        );
        assert!(serde_json::from_str::<Request>(&unknown).is_err());
    }
}
