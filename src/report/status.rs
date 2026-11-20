// SPDX-License-Identifier: AGPL-3.0-or-later
//! Report kind and lifecycle status (plan §9.2): a draft carries the DRAFT watermark and is never
//! released; an issued or amended provisional or interim report carries PROVISIONAL or INTERIM,
//! since a final report follows; an issued final report carries none; a superseded copy carries
//! SUPERSEDED.

use serde::{Deserialize, Serialize};

use crate::model::profile::Profile;

/// Kind of report (plan §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    /// Provisional intraoperative report (e.g. T0 + 1, 2 and 4 h).
    Provisional,
    /// Optional interim report (e.g. T0 + 8 h).
    Interim,
    /// Final report with MGMT, copy number, fusions, coverage and the integrated diagnosis;
    /// authorised by a consultant.
    Final,
}

impl ReportKind {
    /// Status badge text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Provisional => "Provisional intraoperative",
            Self::Interim => "Interim",
            Self::Final => "Final",
        }
    }

    /// Badge text of this kind in a report of `profile`: a leukaemia report is not
    /// intraoperative.
    #[must_use]
    pub fn label_in(self, profile: Profile) -> &'static str {
        match (self, profile) {
            (Self::Provisional, Profile::AcuteLeukaemiaMethylation) => "Provisional",
            _ => self.label(),
        }
    }

    /// Watermark of an issued report of this kind; none for a final report.
    #[must_use]
    pub fn watermark(self) -> Option<&'static str> {
        match self {
            Self::Provisional => Some("PROVISIONAL"),
            Self::Interim => Some("INTERIM"),
            Self::Final => None,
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
            Self::Final => {
                "Final report. The methylation class and molecular findings are one part of the integrated diagnosis given above."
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
    pub fn watermark(self, kind: ReportKind) -> Option<&'static str> {
        match self {
            Self::Draft => Some("DRAFT"),
            Self::Issued | Self::Amended => kind.watermark(),
            Self::Superseded => Some("SUPERSEDED"),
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
        self.badge_with(&kind.label().to_uppercase())
    }

    /// Badge with the kind's badge text `kind`, e.g. `DRAFT · PROVISIONAL`.
    #[must_use]
    pub fn badge_with(self, kind: &str) -> String {
        let kind = kind.to_owned();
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
        assert_eq!(ReportStatus::Draft.watermark(p), Some("DRAFT"));
        assert_eq!(ReportStatus::Issued.watermark(p), Some("PROVISIONAL"));
        assert_eq!(
            ReportStatus::Amended.watermark(ReportKind::Interim),
            Some("INTERIM")
        );
        assert_eq!(ReportStatus::Superseded.watermark(p), Some("SUPERSEDED"));
        let f = ReportKind::Final;
        assert_eq!(ReportStatus::Issued.watermark(f), None);
        assert_eq!(ReportStatus::Draft.watermark(f), Some("DRAFT"));
        assert_eq!(ReportStatus::Superseded.watermark(f), Some("SUPERSEDED"));
        assert_eq!(ReportStatus::Issued.badge(f), "FINAL");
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
