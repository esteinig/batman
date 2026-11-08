// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stability (same top class for long enough) and time to first reportable call.

use jiff::Timestamp;

use crate::decide::gates::gate;
use crate::decide::tiers::{Tier, tier};
use crate::model::rules::ClassifierRules;
use crate::model::snapshot::{ClassifierSnapshot, SeriesPoint};

/// Whether a streak of `updates` updates lasting `seconds` is stable under `rules`.
///
/// Implements: SRS-DEC-003
#[must_use]
pub fn is_stable(updates: u32, seconds: i64, rules: &ClassifierRules) -> bool {
    updates >= rules.min_stable_updates && seconds >= i64::from(rules.min_stable_minutes) * 60
}

/// Whether the classifier's result at the cut-off is stable.
///
/// Implements: SRS-DEC-003
#[must_use]
pub fn stable(snapshot: &ClassifierSnapshot, rules: &ClassifierRules) -> bool {
    snapshot.top_class.is_some()
        && is_stable(
            snapshot.stable_updates,
            snapshot.stable_s.unwrap_or(0),
            rules,
        )
}

/// The first update at which the classifier was reportable on its own: it passed the data
/// gate, its top score was high, and its top class had been stable.
///
/// Implements: SRS-DEC-007
#[must_use]
pub fn first_reportable(series: &[SeriesPoint], rules: &ClassifierRules) -> Option<Timestamp> {
    let mut streak_label: Option<&str> = None;
    let mut streak_start = None;
    let mut streak_updates = 0_u32;
    for point in series {
        let top = point.top.first()?;
        if streak_label == Some(top.label.as_str()) {
            streak_updates += 1;
        } else {
            streak_label = Some(top.label.as_str());
            streak_start = Some(point.time);
            streak_updates = 1;
        }
        let seconds = streak_start.map_or(0, |s: Timestamp| point.time.duration_since(s).as_secs());
        if gate(point.number_probes, rules).passed
            && tier(top.pct, rules) == Tier::High
            && is_stable(streak_updates, seconds, rules)
        {
            return Some(point.time);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{first_reportable, is_stable, stable};
    use crate::model::ClassifierId;
    use crate::model::rules::tests::rules;
    use crate::snapshot::asof::as_of;
    use crate::snapshot::asof::tests::{series, t};

    /// Verifies: SRS-DEC-003
    #[test]
    fn stability_needs_both_updates_and_minutes() {
        let rules = rules();
        let s = rules.for_classifier(ClassifierId::Sturgeon).unwrap(); // 3 updates, 15 min
        assert!(is_stable(3, 900, s));
        assert!(!is_stable(2, 3600, s));
        assert!(!is_stable(10, 899, s));
    }

    /// Verifies: SRS-DEC-003
    #[test]
    fn snapshot_stability_uses_the_latest_streak() {
        let rules = rules();
        let s = rules.for_classifier(ClassifierId::Sturgeon).unwrap();
        let data = series(&[
            (0, 96.0, 4.0, 5000),
            (10, 97.0, 3.0, 6000),
            (20, 97.0, 3.0, 7000),
        ]);
        assert!(stable(&as_of(&data, t(25)), s));
        assert!(!stable(&as_of(&data, t(15)), s));
    }

    /// Verifies: SRS-DEC-007
    #[test]
    fn first_reportable_time_needs_gate_tier_and_stability() {
        let rules = rules();
        let s = rules.for_classifier(ClassifierId::Sturgeon).unwrap(); // gate 1000, high 95
        let data = series(&[
            (0, 96.0, 4.0, 500), // below gate
            (10, 96.0, 4.0, 1500),
            (20, 90.0, 10.0, 2000), // medium tier
            (30, 92.0, 8.0, 2500),  // medium tier
            (40, 97.0, 3.0, 3000),  // high, gate passed, streak of 5 over 40 min: reportable
        ]);
        let snap = as_of(&data, t(60));
        assert_eq!(first_reportable(&snap.series, s), Some(t(40)));

        let flip = series(&[
            (0, 96.0, 4.0, 5000),
            (10, 4.0, 96.0, 5000),
            (20, 96.0, 4.0, 5000),
        ]);
        assert_eq!(first_reportable(&as_of(&flip, t(60)).series, s), None);
    }
}
