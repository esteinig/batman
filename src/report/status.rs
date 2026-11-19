// SPDX-License-Identifier: AGPL-3.0-or-later
//! Report kind and lifecycle status (plan §9.2): a draft carries the DRAFT watermark and is never
//! released; an issued or amended report carries the watermark of its kind (PROVISIONAL or
//! INTERIM, since a final report follows); a superseded copy carries SUPERSEDED.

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

    /// Watermark of an issued report of this kind.
    #[must_use]
    pub fn watermark(self) -> &'static str {
        match self {
            Self::Provisional => "PROVISIONAL",
            Self::Interim => "INTERIM",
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
    /// Authorised and released (version 1).
    Issued,
    /// Authorised and released, replacing an earlier version.
    Amended,
    /// Replaced by a later version; kept, never sent again.
    Superseded,
}

impl ReportStatus {
    /// Watermark printed on every page of a report of `kind` in this status.
    ///
    /// Implements: SRS-RND-003, SRS-AUD-005
    #[must_use]
    pub fn watermark(self, kind: ReportKind) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Issued | Self::Amended => kind.watermark(),
            Self::Superseded => "SUPERSEDED",
        }
    }

    /// Status badge text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Issued => "Issued",
            Self::Amended => "Amended",
            Self::Superseded => "Superseded",
        }
    }

    /// Badge of a report of `kind` in this status, e.g. `DRAFT · PROVISIONAL INTRAOPERATIVE`
    /// or `PROVISIONAL INTRAOPERATIVE` once issued.
    ///
    /// Implements: SRS-AUD-005
    #[must_use]
    pub fn badge(self, kind: ReportKind) -> String {
        let kind = kind.label().to_uppercase();
        match self {
            Self::Issued => kind,
            other => format!("{} · {kind}", other.label().to_uppercase()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ReportKind, ReportStatus};

    /// Verifies: SRS-AUD-005
    #[test]
    fn badges_and_watermarks_follow_the_status() {
        let p = ReportKind::Provisional;
        assert_eq!(ReportStatus::Draft.watermark(p), "DRAFT");
        assert_eq!(ReportStatus::Issued.watermark(p), "PROVISIONAL");
        assert_eq!(
            ReportStatus::Amended.watermark(ReportKind::Interim),
            "INTERIM"
        );
        assert_eq!(ReportStatus::Superseded.watermark(p), "SUPERSEDED");
        assert_eq!(ReportStatus::Issued.badge(p), "PROVISIONAL INTRAOPERATIVE");
        assert_eq!(
            ReportStatus::Amended.badge(p),
            "AMENDED · PROVISIONAL INTRAOPERATIVE"
        );
        assert_eq!(
            ReportStatus::Draft.badge(p),
            "DRAFT · PROVISIONAL INTRAOPERATIVE"
        );
    }
}
