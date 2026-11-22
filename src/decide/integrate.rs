// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cross-classifier integration into one proposed state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::decide::ClassifierDecision;
use crate::decide::harmonise::compare_key;
use crate::decide::tiers::Tier;
use crate::model::ClassifierId;
use crate::model::rules::IntegrateRules;

/// Integrated result state (the headline call box states of §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegratedState {
    /// At least `concordant_min_high` classifiers are high and stable in one class, and none is
    /// high and stable in another.
    Concordant,
    /// At least one but fewer than `concordant_min_high` classifiers are high and stable in one
    /// class, and none in another; or, when the rules allow a majority
    /// (`discordant_if_high_in_other_family = false`), more classifiers are high and stable in
    /// one class than in any other (a majority call is never concordant).
    SingleClassifier,
    /// High, stable classifiers disagree on the class.
    Discordant,
    /// Enough data, but no classifier is high and stable.
    Indeterminate,
    /// No classifier passed its data gate.
    InsufficientData,
}

impl IntegratedState {
    /// Whether the state names a class. A no-call state never shows a class name in the
    /// headline.
    #[must_use]
    pub fn is_call(self) -> bool {
        matches!(self, Self::Concordant | Self::SingleClassifier)
    }
}

/// The integrated proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Integrated {
    /// State.
    pub state: IntegratedState,
    /// CNS5 family of the call (calls only).
    pub family: Option<String>,
    /// CNS5 type of the call, when every supporting classifier agrees on it (calls only).
    pub cns5_type: Option<String>,
    /// High, stable classifiers in the called class.
    pub supporting: Vec<ClassifierId>,
    /// Contributing classifiers whose top class is in the called class, at any tier.
    pub agreeing: Vec<ClassifierId>,
    /// Classifiers that contributed (result present, data gate passed, label mapped).
    pub contributing: Vec<ClassifierId>,
    /// Classes of the high, stable classifiers when discordant, or when a majority call was
    /// made over another high, stable class.
    pub candidates: Vec<String>,
}

/// Integrates per-classifier decisions.
///
/// Implements: SRS-DEC-005
#[must_use]
pub fn integrate(
    decisions: &BTreeMap<ClassifierId, ClassifierDecision>,
    rules: &IntegrateRules,
) -> Integrated {
    let contributing: Vec<(ClassifierId, &ClassifierDecision)> = decisions
        .iter()
        .filter(|(_, d)| d.contributes)
        .map(|(id, d)| (*id, d))
        .collect();
    let key = |d: &ClassifierDecision| {
        d.label
            .as_ref()
            .map(|l| compare_key(l, rules.level).to_owned())
    };

    let mut high: BTreeMap<String, Vec<ClassifierId>> = BTreeMap::new();
    for (id, d) in &contributing {
        if d.tier == Some(Tier::High)
            && d.stable
            && let Some(k) = key(d)
        {
            high.entry(k).or_default().push(*id);
        }
    }
    let mut result = Integrated {
        state: IntegratedState::Indeterminate,
        family: None,
        cns5_type: None,
        supporting: Vec::new(),
        agreeing: Vec::new(),
        contributing: contributing.iter().map(|(id, _)| *id).collect(),
        candidates: Vec::new(),
    };
    let any_gate_passed = decisions
        .values()
        .any(|d| d.top_class.is_some() && d.gate.passed);
    if !any_gate_passed {
        result.state = IntegratedState::InsufficientData;
        return result;
    }
    // Several classes high and stable: discordant (unless the rules allow a majority).
    let winner = if high.len() > 1 {
        if rules.discordant_if_high_in_other_family {
            result.state = IntegratedState::Discordant;
            result.candidates = high.keys().cloned().collect();
            return result;
        }
        let best = high.values().map(Vec::len).max().unwrap_or(0);
        let mut tied = high.iter().filter(|(_, v)| v.len() == best);
        if let (Some(one), None) = (tied.next(), tied.next()) {
            // A majority: the other classes stay listed, and the call is at most a
            // single-classifier call ("none in another" does not hold).
            result.candidates = high.keys().cloned().collect();
            Some(one)
        } else {
            result.state = IntegratedState::Discordant;
            result.candidates = high.keys().cloned().collect();
            return result;
        }
    } else {
        high.iter().next()
    };
    let Some((class, supporting)) = winner else {
        return result; // indeterminate
    };

    let min_high = usize::try_from(rules.concordant_min_high).unwrap_or(usize::MAX);
    result.state = if supporting.len() >= min_high && high.len() == 1 {
        IntegratedState::Concordant
    } else {
        IntegratedState::SingleClassifier
    };
    result.supporting.clone_from(supporting);
    result.agreeing = contributing
        .iter()
        .filter(|(_, d)| key(d).as_deref() == Some(class.as_str()))
        .map(|(id, _)| *id)
        .collect();
    let labels: Vec<_> = supporting
        .iter()
        .filter_map(|id| decisions.get(id).and_then(|d| d.label.as_ref()))
        .collect();
    result.family = labels.first().map(|l| l.cns5_family.clone());
    let first_type = labels.first().map(|l| l.cns5_type.clone());
    if labels
        .iter()
        .all(|l| Some(&l.cns5_type) == first_type.as_ref())
    {
        result.cns5_type = first_type;
    }
    result
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{IntegratedState, integrate};
    use crate::decide::ClassifierDecision;
    use crate::decide::gates::Gate;
    use crate::decide::tiers::Tier;
    use crate::model::ClassifierId::{self, Nanodx, Pannanodx, RandomForest, Sturgeon};
    use crate::model::labels::Label;
    use crate::model::rules::tests::rules;
    use crate::model::rules::{CompareLevel, IntegrateRules};
    use crate::model::snapshot::ClassifierStatus;

    const GLIOMA: (&str, &str) = ("Adult-type diffuse glioma", "Glioblastoma, IDH-wildtype");
    const ASTRO: (&str, &str) = ("Adult-type diffuse glioma", "Astrocytoma, IDH-mutant");
    const MB: (&str, &str) = ("Embryonal tumour", "Medulloblastoma");

    fn d(class: (&str, &str), tier: Tier, stable: bool) -> ClassifierDecision {
        ClassifierDecision {
            status: ClassifierStatus::Ok,
            top_class: Some(class.1.into()),
            top_pct: Some(90.0),
            gate: Gate {
                passed: true,
                number_probes: Some(5000),
                min_probes: 1000,
            },
            tier: Some(tier),
            stable,
            stable_updates: 5,
            label: Some(Label {
                cns5_family: class.0.into(),
                cns5_type: class.1.into(),
                display_name: class.1.into(),
                icc_term: String::new(),
                lineage: String::new(),
            }),
            contributes: true,
            first_reportable: None,
        }
    }

    fn gated_out(mut d: ClassifierDecision) -> ClassifierDecision {
        d.gate.passed = false;
        d.contributes = false;
        d
    }

    fn run(
        items: Vec<(ClassifierId, ClassifierDecision)>,
        rules: IntegrateRules,
    ) -> super::Integrated {
        integrate(&items.into_iter().collect::<BTreeMap<_, _>>(), &rules)
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn two_high_stable_in_one_family_is_concordant() {
        let r = rules().integrate;
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(GLIOMA, Tier::High, true)),
                (Pannanodx, d(ASTRO, Tier::Medium, true)),
                (RandomForest, d(MB, Tier::Low, true)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::Concordant);
        assert!(out.state.is_call());
        assert_eq!(out.family.as_deref(), Some(GLIOMA.0));
        assert_eq!(out.cns5_type.as_deref(), Some(GLIOMA.1));
        assert_eq!(out.supporting, [Sturgeon, Nanodx]);
        assert_eq!(out.agreeing, [Sturgeon, Nanodx, Pannanodx]);
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn supporting_types_that_differ_report_the_family_only() {
        let r = rules().integrate;
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(ASTRO, Tier::High, true)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::Concordant);
        assert_eq!(out.family.as_deref(), Some(GLIOMA.0));
        assert_eq!(out.cns5_type, None);
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn one_high_stable_is_a_single_classifier_call() {
        let r = rules().integrate;
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(GLIOMA, Tier::High, false)),
                (RandomForest, d(GLIOMA, Tier::Medium, true)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::SingleClassifier);
        assert_eq!(out.supporting, [Sturgeon]);
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn high_stable_in_two_families_is_discordant_without_a_class() {
        let r = rules().integrate;
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(GLIOMA, Tier::High, true)),
                (RandomForest, d(MB, Tier::High, true)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::Discordant);
        assert!(!out.state.is_call());
        assert_eq!(out.family, None);
        assert_eq!(out.candidates, [GLIOMA.0, MB.0]);

        let majority = IntegrateRules {
            discordant_if_high_in_other_family: false,
            ..r
        };
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(GLIOMA, Tier::High, true)),
                (RandomForest, d(MB, Tier::High, true)),
            ],
            majority,
        );
        // A majority call is never concordant: another family is also high and stable.
        assert_eq!(out.state, IntegratedState::SingleClassifier);
        assert_eq!(out.family.as_deref(), Some(GLIOMA.0));
        assert_eq!(out.candidates, [GLIOMA.0, MB.0]);
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn type_level_comparison_separates_types_in_one_family() {
        let r = IntegrateRules {
            level: CompareLevel::Type,
            ..rules().integrate
        };
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::High, true)),
                (Nanodx, d(ASTRO, Tier::High, true)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::Discordant);
    }

    /// Verifies: SRS-DEC-005
    #[test]
    fn no_high_stable_is_indeterminate_and_no_gate_passed_is_insufficient() {
        let r = rules().integrate;
        let out = run(
            vec![
                (Sturgeon, d(GLIOMA, Tier::Medium, true)),
                (Nanodx, d(GLIOMA, Tier::High, false)),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::Indeterminate);

        let out = run(
            vec![
                (Sturgeon, gated_out(d(GLIOMA, Tier::High, true))),
                (Nanodx, gated_out(d(GLIOMA, Tier::High, true))),
            ],
            r,
        );
        assert_eq!(out.state, IntegratedState::InsufficientData);
        assert!(out.contributing.is_empty());
    }

    /// Verifies: SRS-DEC-004, SRS-DEC-005
    #[test]
    fn unmapped_labels_do_not_contribute() {
        let r = rules().integrate;
        let mut unmapped = d(GLIOMA, Tier::High, true);
        unmapped.label = None;
        unmapped.contributes = false;
        let out = run(
            vec![(Sturgeon, d(GLIOMA, Tier::High, true)), (Nanodx, unmapped)],
            r,
        );
        assert_eq!(out.state, IntegratedState::SingleClassifier);
        assert_eq!(out.contributing, [Sturgeon]);
    }
}
