// SPDX-License-Identifier: AGPL-3.0-or-later
//! The headline call box (plan §4.3). Every state has its own icon, text and border style, so
//! the meaning never depends on colour; a no-call state never shows a class name.

use serde::Serialize;

use crate::audit::review::Reviewed;
use crate::decide::ProposedResult;
use crate::decide::integrate::IntegratedState;
use crate::model::ClassifierId;
use crate::model::review::Confidence;
use crate::report::charts::thousands;

/// Border of the headline box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BoxStyle {
    /// A call: solid black border.
    Solid,
    /// Discordant: dashed black border.
    Dashed,
    /// No call: dashed grey border.
    DashedGrey,
}

/// Content of the headline box, ready to print.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Headline {
    /// Integrated state.
    pub state: IntegratedState,
    /// Whether a class is named.
    pub is_call: bool,
    /// Small text above the headline.
    pub kicker: String,
    /// Class name, or the no-call statement.
    pub headline: String,
    /// CNS5 family line (calls only).
    pub family: Option<String>,
    /// Candidate classes (discordant only).
    pub candidates: Vec<String>,
    /// State icon.
    pub icon: String,
    /// State text, e.g. `CONCORDANT · HIGH CONFIDENCE`.
    pub state_text: String,
    /// Agreement text, e.g. `3 of 4 contributing classifiers agree`.
    pub agreement: String,
    /// Box border.
    pub style: BoxStyle,
    /// Banner when the tier must be set by hand (`auto_tier = false`).
    pub manual_tier: Option<String>,
    /// What batman proposed, e.g. `Glioblastoma, IDH-wildtype · CONCORDANT · HIGH CONFIDENCE`.
    pub proposed: String,
    /// How the review treated the proposal: not yet reviewed, accepted, or the override and
    /// its reason.
    pub review_line: String,
}

/// Builds the headline from a proposal. `min_gate` is the smallest data gate in force.
///
/// Implements: SRS-RPT-003
#[must_use]
pub fn headline(proposal: &ProposedResult, min_gate: u64) -> Headline {
    let i = &proposal.integrated;
    let names = |ids: &[ClassifierId]| {
        ids.iter()
            .map(|c| c.display_name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let class_name = i
        .cns5_type
        .clone()
        .or_else(|| i.family.clone())
        .unwrap_or_default();
    let agreement = format!(
        "{} of {} contributing classifiers agree ({} high and stable: {})",
        i.agreeing.len(),
        i.contributing.len(),
        i.supporting.len(),
        if i.supporting.is_empty() {
            "none".into()
        } else {
            names(&i.supporting)
        }
    );
    let max_cpgs = proposal
        .classifiers
        .values()
        .filter_map(|c| c.gate.number_probes)
        .max();
    let (kicker, headline, family, icon, state_text, style) = match i.state {
        IntegratedState::Concordant => (
            "Methylation class",
            class_name,
            i.family.clone(),
            "✔",
            "CONCORDANT · HIGH CONFIDENCE".to_owned(),
            BoxStyle::Solid,
        ),
        IntegratedState::SingleClassifier => (
            "Methylation class",
            class_name,
            i.family.clone(),
            "◐",
            "SINGLE-CLASSIFIER CALL · interpret with caution".to_owned(),
            BoxStyle::Solid,
        ),
        IntegratedState::Discordant => (
            "Result",
            "DISCORDANT · no single class reported".to_owned(),
            None,
            "⚠",
            "DISCORDANT · classifiers disagree".to_owned(),
            BoxStyle::Dashed,
        ),
        IntegratedState::Indeterminate => (
            "Result",
            "NO CALL · classification indeterminate".to_owned(),
            None,
            "○",
            "NO CALL · no classifier is high and stable".to_owned(),
            BoxStyle::DashedGrey,
        ),
        IntegratedState::InsufficientData => (
            "Result",
            format!(
                "NO CALL · insufficient data ({} CpG sites; minimum {})",
                max_cpgs.map_or_else(|| "no".to_owned(), thousands),
                thousands(min_gate)
            ),
            None,
            "○",
            "NO CALL · no classifier passed its data gate".to_owned(),
            BoxStyle::DashedGrey,
        ),
    };
    Headline {
        state: i.state,
        is_call: i.state.is_call(),
        kicker: kicker.to_uppercase(),
        headline,
        family,
        candidates: if i.state == IntegratedState::Discordant {
            i.candidates.clone()
        } else {
            Vec::new()
        },
        icon: icon.into(),
        state_text,
        agreement,
        style,
        manual_tier: (!proposal.auto_tier)
            .then(|| "✎ Automated tiering is suspended: the reviewer sets the tier.".to_owned()),
        proposed: String::new(),
        review_line: "Proposed by batman; not yet reviewed by a pathologist.".into(),
    }
    .with_proposed()
}

impl Headline {
    fn with_proposed(mut self) -> Self {
        self.proposed = if self.is_call {
            format!("{} · {}", self.headline, self.state_text)
        } else {
            self.state_text.clone()
        };
        self
    }

    /// Applies the pathologist's review: the reported confidence replaces the proposed one,
    /// which stays on the report with the reason (a no-call never names a class in the box).
    ///
    /// Implements: SRS-REV-003
    #[must_use]
    pub fn reviewed(mut self, review: &Reviewed) -> Self {
        let reason = review.reason.clone().unwrap_or_default();
        match (review.proposed, review.reported) {
            (Some(p), r) if p == r => {
                self.review_line = "Proposed by batman and accepted on review.".into();
                return self;
            }
            (None, _) => {
                self.review_line = format!(
                    "Automated tiering is off; confidence {} set on review: {reason}",
                    review.reported.label()
                );
            }
            (Some(_), r) => {
                self.review_line = format!(
                    "batman proposed {}. Reported as {} on review: {reason}",
                    self.proposed,
                    r.label()
                );
            }
        }
        match review.reported {
            Confidence::High => {
                self.icon = "✔".into();
                self.state_text = "HIGH CONFIDENCE · set on review".into();
            }
            Confidence::Caution => {
                self.icon = "◐".into();
                self.state_text = "INTERPRET WITH CAUTION · set on review".into();
            }
            Confidence::NoCall => {
                self.is_call = false;
                self.kicker = "RESULT".into();
                self.headline = "NO CALL · no class reported on review".into();
                self.family = None;
                self.candidates.clear();
                self.icon = "○".into();
                self.state_text = "NO CALL · set on review".into();
                self.style = BoxStyle::DashedGrey;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{BoxStyle, headline};
    use crate::decide::ProposedResult;
    use crate::decide::integrate::{Integrated, IntegratedState};
    use crate::model::ClassifierId;

    fn proposal(state: IntegratedState) -> ProposedResult {
        let call = state.is_call();
        ProposedResult {
            snapshot_id: "SNP-0000000000000000".into(),
            sample_id: "TEST001".into(),
            timepoint: "2h".parse().unwrap(),
            cutoff: "2026-11-03T14:31:02Z".parse().unwrap(),
            rules_version: "test".into(),
            rules_sha256: String::new(),
            labels_sha256: String::new(),
            rules_approved: false,
            auto_tier: true,
            classifiers: std::collections::BTreeMap::new(),
            integrated: Integrated {
                state,
                family: call.then(|| "Adult-type diffuse glioma".into()),
                cns5_type: call.then(|| "Glioblastoma, IDH-wildtype".into()),
                supporting: vec![ClassifierId::Sturgeon],
                agreeing: vec![ClassifierId::Sturgeon],
                contributing: vec![ClassifierId::Sturgeon, ClassifierId::Nanodx],
                candidates: if state == IntegratedState::Discordant {
                    vec!["Glioma".into(), "Medulloblastoma".into()]
                } else {
                    Vec::new()
                },
            },
            warnings: Vec::new(),
            molecular: None,
        }
    }

    /// Verifies: SRS-RPT-003
    #[test]
    fn every_state_has_its_own_icon_text_and_border() {
        let states = [
            IntegratedState::Concordant,
            IntegratedState::SingleClassifier,
            IntegratedState::Discordant,
            IntegratedState::Indeterminate,
            IntegratedState::InsufficientData,
        ];
        let heads: Vec<_> = states
            .iter()
            .map(|s| headline(&proposal(*s), 1000))
            .collect();
        let texts: BTreeSet<_> = heads.iter().map(|h| h.state_text.clone()).collect();
        assert_eq!(texts.len(), states.len());
        for h in &heads {
            assert!(!h.icon.is_empty());
            if h.is_call {
                assert_eq!(h.style, BoxStyle::Solid);
                assert_eq!(h.headline, "Glioblastoma, IDH-wildtype");
                assert_eq!(h.family.as_deref(), Some("Adult-type diffuse glioma"));
            } else {
                // A no-call never shows a class name in the headline position.
                assert_ne!(h.style, BoxStyle::Solid);
                assert!(!h.headline.contains("Glioblastoma"));
                assert!(h.family.is_none());
            }
        }
        assert_eq!(heads[2].candidates, ["Glioma", "Medulloblastoma"]);
        assert_eq!(
            heads[4].headline,
            "NO CALL · insufficient data (no CpG sites; minimum 1,000)"
        );
    }

    /// Verifies: SRS-RPT-003, SRS-DEC-006
    #[test]
    fn suspended_tiering_is_flagged_in_the_headline() {
        let mut p = proposal(IntegratedState::Concordant);
        assert!(headline(&p, 0).manual_tier.is_none());
        p.auto_tier = false;
        assert!(
            headline(&p, 0)
                .manual_tier
                .unwrap()
                .contains("reviewer sets the tier")
        );
    }
}
