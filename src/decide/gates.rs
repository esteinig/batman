// SPDX-License-Identifier: AGPL-3.0-or-later
//! Data gate: a classifier result counts only if it rests on enough CpG sites.

use serde::{Deserialize, Serialize};

use crate::model::rules::ClassifierRules;

/// Outcome of the data gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    /// Whether the result passed.
    pub passed: bool,
    /// CpG sites used, if reported.
    pub number_probes: Option<u64>,
    /// The minimum in force.
    pub min_probes: u64,
}

/// Applies the data gate to a result that used `number_probes` CpG sites.
///
/// A classifier without a probe count (the random forest) passes only when its `min_probes` is
/// 0; any other missing count fails.
///
/// Implements: SRS-DEC-001
#[must_use]
pub fn gate(number_probes: Option<u64>, rules: &ClassifierRules) -> Gate {
    let passed = match number_probes {
        Some(n) => n >= rules.min_probes,
        None => rules.min_probes == 0,
    };
    Gate {
        passed,
        number_probes,
        min_probes: rules.min_probes,
    }
}

#[cfg(test)]
mod tests {
    use super::gate;
    use crate::model::ClassifierId;
    use crate::model::rules::tests::rules;

    /// Verifies: SRS-DEC-001
    #[test]
    fn gate_passes_at_and_above_the_minimum() {
        let rules = rules();
        let sturgeon = rules.for_classifier(ClassifierId::Sturgeon).unwrap();
        assert!(!gate(Some(999), sturgeon).passed);
        assert!(gate(Some(1000), sturgeon).passed);
        assert!(gate(Some(41_208), sturgeon).passed);
        assert!(!gate(None, sturgeon).passed);
    }

    /// Verifies: SRS-DEC-001
    #[test]
    fn classifier_without_probe_count_passes_only_without_minimum() {
        let rules = rules();
        let rf = rules.for_classifier(ClassifierId::RandomForest).unwrap();
        assert!(gate(None, rf).passed);
        let mut strict = *rf;
        strict.min_probes = 1;
        assert!(!gate(None, &strict).passed);
    }
}
