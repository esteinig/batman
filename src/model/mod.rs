// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data types shared by the pipeline: classifiers, snapshots, laboratory configuration and
//! provenance. The types are plain data with `serde` support; behaviour lives in `ingest`,
//! `snapshot` and `decide`.

pub mod jurisdiction;
pub mod lab;
pub mod labels;
pub mod provenance;
pub mod request;
pub mod review;
pub mod rules;
pub mod snapshot;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The ROBIN methylation classifiers batman reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassifierId {
    /// Sturgeon (scores 0–1 in ROBIN output).
    Sturgeon,
    /// NanoDX (scores 0–1).
    Nanodx,
    /// PanNanoDX (scores 0–1).
    Pannanodx,
    /// Random forest (scores 0–100).
    RandomForest,
}

impl ClassifierId {
    /// All classifiers, in report order.
    pub const ALL: [Self; 4] = [
        Self::Sturgeon,
        Self::Nanodx,
        Self::Pannanodx,
        Self::RandomForest,
    ];

    /// Key used in `rules.toml`, `labels.csv` and the snapshot.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Sturgeon => "sturgeon",
            Self::Nanodx => "nanodx",
            Self::Pannanodx => "pannanodx",
            Self::RandomForest => "random_forest",
        }
    }

    /// Name printed on reports.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Sturgeon => "Sturgeon",
            Self::Nanodx => "NanoDX",
            Self::Pannanodx => "PanNanoDX",
            Self::RandomForest => "Random forest",
        }
    }

    /// Score file name in the ROBIN sample directory (matched case-insensitively).
    #[must_use]
    pub fn score_file(self) -> &'static str {
        match self {
            Self::Sturgeon => "sturgeon_scores.csv",
            Self::Nanodx => "NanoDX_scores.csv",
            Self::Pannanodx => "PanNanoDX_scores.csv",
            Self::RandomForest => "random_forest_scores.csv",
        }
    }

    /// Factor that converts a raw ROBIN score to a percentage (0–100).
    ///
    /// This is the only place the score scale of each classifier is defined.
    ///
    /// Implements: SRS-ING-002
    #[must_use]
    pub fn to_percent_factor(self) -> f64 {
        match self {
            Self::Sturgeon | Self::Nanodx | Self::Pannanodx => 100.0,
            Self::RandomForest => 1.0,
        }
    }

    /// Whether ROBIN writes a `number_probes` column for this classifier.
    #[must_use]
    pub fn has_probe_count(self) -> bool {
        !matches!(self, Self::RandomForest)
    }
}

impl fmt::Display for ClassifierId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl FromStr for ClassifierId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|c| c.key().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| {
                format!("unknown classifier {s:?} (expected sturgeon, nanodx, pannanodx or random_forest)")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::ClassifierId;

    /// Verifies: SRS-ING-002
    #[test]
    fn score_scales_follow_robin_output() {
        assert!((ClassifierId::Sturgeon.to_percent_factor() - 100.0).abs() < f64::EPSILON);
        assert!((ClassifierId::Nanodx.to_percent_factor() - 100.0).abs() < f64::EPSILON);
        assert!((ClassifierId::Pannanodx.to_percent_factor() - 100.0).abs() < f64::EPSILON);
        assert!((ClassifierId::RandomForest.to_percent_factor() - 1.0).abs() < f64::EPSILON);
    }

    /// Verifies: SRS-CFG-002
    #[test]
    fn classifier_keys_round_trip() {
        for id in ClassifierId::ALL {
            assert_eq!(id.key().parse::<ClassifierId>(), Ok(id));
        }
        assert!("nanoDX".parse::<ClassifierId>().is_ok());
        assert!("marlin".parse::<ClassifierId>().is_err());
    }
}
