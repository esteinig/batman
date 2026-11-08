// SPDX-License-Identifier: AGPL-3.0-or-later
//! Confidence tier of a classifier's top score.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::model::rules::ClassifierRules;

/// Confidence tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Below `tier_medium`.
    Low,
    /// At or above `tier_medium`, below `tier_high`.
    Medium,
    /// At or above `tier_high`.
    High,
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        })
    }
}

/// The tier of a top score (0–100). Thresholds are inclusive.
///
/// Implements: SRS-DEC-002
#[must_use]
pub fn tier(top_pct: f64, rules: &ClassifierRules) -> Tier {
    if top_pct >= rules.tier_high {
        Tier::High
    } else if top_pct >= rules.tier_medium {
        Tier::Medium
    } else {
        Tier::Low
    }
}

#[cfg(test)]
mod tests {
    use super::{Tier, tier};
    use crate::model::ClassifierId;
    use crate::model::rules::tests::rules;

    /// Verifies: SRS-DEC-002
    #[test]
    fn thresholds_are_inclusive() {
        let rules = rules();
        let s = rules.for_classifier(ClassifierId::Sturgeon).unwrap();
        assert_eq!(tier(95.0, s), Tier::High);
        assert_eq!(tier(94.99, s), Tier::Medium);
        assert_eq!(tier(80.0, s), Tier::Medium);
        assert_eq!(tier(79.99, s), Tier::Low);
        let rf = rules.for_classifier(ClassifierId::RandomForest).unwrap();
        assert_eq!(tier(88.0, rf), Tier::High);
        assert_eq!(tier(70.0, rf), Tier::Medium);
    }
}
