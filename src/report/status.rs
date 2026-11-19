// SPDX-License-Identifier: AGPL-3.0-or-later
//! Report kind and lifecycle status. This version renders drafts only: every report is
//! `DRAFT`, carries the watermark and has no filled authorisation slot. Review, authorisation
//! and amendment follow with the report store.

use serde::{Deserialize, Serialize};

/// Kind of report (plan §3.1). Final reports need MGMT, CNV and fusion results and follow in a
/// later version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    /// Provisional intraoperative report (e.g. T0 + 1, 2 and 4 h).
    Provisional,
    /// Optional interim report (e.g. T0 + 8 h).
    Interim,
}

impl ReportKind {
    /// Status badge text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Provisional => "Provisional intraoperative",
            Self::Interim => "Interim",
        }
    }

    /// Statement under the headline box.
    #[must_use]
    pub fn caution(self) -> &'static str {
        match self {
            Self::Provisional => {
                "Provisional result. Must be interpreted together with histology. A final report will follow."
            }
            Self::Interim => {
                "Interim result. Must be interpreted together with histology. A final report will follow."
            }
        }
    }
}

/// Lifecycle status (plan §9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus {
    /// Rendered for review; never sent outside the laboratory.
    Draft,
}

impl ReportStatus {
    /// Watermark printed on every page, if any.
    ///
    /// Implements: SRS-RND-003
    #[must_use]
    pub fn watermark(self) -> Option<&'static str> {
        match self {
            Self::Draft => Some("DRAFT"),
        }
    }

    /// Status badge text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
        }
    }
}
