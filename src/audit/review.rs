// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checks the pathologist's review against the proposal, the rules and the roster.
//!
//! batman proposes and the pathologist decides, within limits that keep the proposal honest:
//! an override can only lower the proposed confidence (a class batman did not call cannot be
//! reported), it needs a reason, and both the proposed and the reported confidence are printed.
//! With `auto_tier = false` the review must set the confidence.

use jiff::Timestamp;

use crate::audit::identity::{Permission, require};
use crate::decide::ProposedResult;
use crate::decide::integrate::IntegratedState;
use crate::error::{Error, Result};
use crate::model::lab::{Lab, Staff};
use crate::model::review::{Confidence, Review, Verbal};
use crate::model::rules::Loaded;

/// A review that passed [`check`].
#[derive(Debug, Clone)]
pub struct Reviewed {
    /// The review file as read.
    pub review: Loaded<Review>,
    /// Roster entry of the reporter.
    pub reporter: Staff,
    /// Confidence batman proposes; `None` when automated tiering is off.
    pub proposed: Option<Confidence>,
    /// Confidence reported.
    pub reported: Confidence,
    /// Reason for an override, when the reported confidence is not the proposed one.
    pub reason: Option<String>,
    /// Verbal communications with the roster entry of the giver.
    pub verbal: Vec<(Verbal, Staff)>,
}

/// The confidence an integrated state proposes.
#[must_use]
pub fn proposed_confidence(state: IntegratedState) -> Confidence {
    match state {
        IntegratedState::Concordant => Confidence::High,
        IntegratedState::SingleClassifier => Confidence::Caution,
        IntegratedState::Discordant
        | IntegratedState::Indeterminate
        | IntegratedState::InsufficientData => Confidence::NoCall,
    }
}

/// Checks `review` for `proposal`: the reporter and every giver of a verbal report are on the
/// roster, an override lowers the proposed confidence and has a reason, and every verbal
/// report is after the data cut-off and not after `now`.
///
/// # Errors
///
/// [`Error::NotAuthorised`] if a person is not on the roster or may not report,
/// [`Error::Config`] (naming `review.toml`) if a rule is broken.
///
/// Implements: SRS-REV-002
pub fn check(
    review: &Loaded<Review>,
    lab: &Lab,
    proposal: &ProposedResult,
    now: Timestamp,
) -> Result<Reviewed> {
    let r = &review.value;
    let path = &review.source.path;
    let reporter = require(lab, &r.reported_by, Permission::Report)?.clone();
    let ceiling = proposed_confidence(proposal.integrated.state);
    let proposed = proposal.auto_tier.then_some(ceiling);
    let (chosen, reason) = match (&r.result, proposed) {
        (None, Some(p)) => (p, None),
        (None, None) => {
            return Err(Error::config(
                path,
                "automated tiering is off (auto_tier = false): [result] must set the confidence",
            ));
        }
        (Some(o), Some(p)) if o.confidence == p => {
            return Err(Error::config(
                path,
                format!(
                    "[result] confidence is the proposed one ({}); remove [result] to accept the proposal",
                    p.label()
                ),
            ));
        }
        (Some(o), _) if !o.confidence.at_most(ceiling) => {
            return Err(Error::config(
                path,
                format!(
                    "[result] confidence {} is above what the classifiers support ({}); an override can only lower it",
                    o.confidence.label(),
                    ceiling.label()
                ),
            ));
        }
        (Some(o), _) => (o.confidence, Some(o.reason.trim().to_owned())),
    };
    let mut verbal = Vec::new();
    for (i, v) in r.verbal.iter().enumerate() {
        let giver = lab
            .staff_member(&v.given_by)
            .ok_or_else(|| Error::NotAuthorised {
                message: format!(
                    "[[verbal]] entry {}: account {:?} is not on the roster",
                    i + 1,
                    v.given_by
                ),
            })?;
        if v.at < proposal.cutoff || v.at > now {
            return Err(Error::config(
                path,
                format!(
                    "[[verbal]] entry {}: time must be after the data cut-off and not in the future",
                    i + 1
                ),
            ));
        }
        verbal.push((v.clone(), giver.clone()));
    }
    Ok(Reviewed {
        review: review.clone(),
        reporter,
        proposed,
        reported: chosen,
        reason,
        verbal,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::check;
    use crate::decide::ProposedResult;
    use crate::decide::integrate::{Integrated, IntegratedState};
    use crate::model::lab::{Lab, Staff};
    use crate::model::provenance::InputFile;
    use crate::model::review::{Confidence, Review};
    use crate::model::rules::Loaded;

    fn lab() -> Lab {
        let mut lab: Lab = toml::from_str(
            "name = \"Lab\"\njurisdiction = \"AU\"\ntime_zone = \"Australia/Sydney\"\nreport_id_prefix = \"TST\"\n",
        )
        .unwrap();
        lab.staff.push(Staff {
            account: "path1".into(),
            name: "Dr P One".into(),
            role: "Neuropathologist".into(),
            registration: "MED0000000001".into(),
            report: true,
            authorise: true,
            authorise_final: false,
        });
        lab
    }

    fn proposal(state: IntegratedState, auto_tier: bool) -> ProposedResult {
        ProposedResult {
            snapshot_id: "SNP-0000000000000000".into(),
            sample_id: "TEST001".into(),
            timepoint: "2h".parse().unwrap(),
            cutoff: "2026-11-03T14:31:02Z".parse().unwrap(),
            rules_version: "test".into(),
            rules_sha256: String::new(),
            labels_sha256: String::new(),
            rules_approved: true,
            auto_tier,
            profile: crate::model::profile::Profile::default(),
            classifiers: std::collections::BTreeMap::new(),
            integrated: Integrated {
                state,
                family: None,
                cns5_type: None,
                supporting: Vec::new(),
                agreeing: Vec::new(),
                contributing: Vec::new(),
                candidates: Vec::new(),
            },
            warnings: Vec::new(),
            molecular: None,
        }
    }

    fn review(text: &str) -> Loaded<Review> {
        Loaded {
            value: toml::from_str(text).unwrap(),
            source: InputFile {
                path: "review.toml".into(),
                size: 0,
                modified: "2026-11-03T16:00:00Z".parse().unwrap(),
                sha256: String::new(),
            },
        }
    }

    const NOW: &str = "2026-11-03T16:00:00Z";

    /// Verifies: SRS-REV-002
    #[test]
    fn overrides_only_lower_the_proposal_and_need_a_reason() {
        let lab = lab();
        let now = NOW.parse().unwrap();
        let high = proposal(IntegratedState::Concordant, true);
        let ok = check(&review("reported_by = \"path1\""), &lab, &high, now).unwrap();
        assert_eq!(ok.reported, Confidence::High);
        assert!(ok.reason.is_none());
        let lower = review(
            "reported_by = \"path1\"\n[result]\nconfidence = \"no_call\"\nreason = \"Necrotic sample.\"\n",
        );
        let ok = check(&lower, &lab, &high, now).unwrap();
        assert_eq!(ok.proposed, Some(Confidence::High));
        assert_eq!(ok.reported, Confidence::NoCall);
        assert_eq!(ok.reason.as_deref(), Some("Necrotic sample."));
        // Raising a no-call is refused.
        let none = proposal(IntegratedState::InsufficientData, true);
        let raise =
            review("reported_by = \"path1\"\n[result]\nconfidence = \"high\"\nreason = \"x\"\n");
        let err = check(&raise, &lab, &none, now).unwrap_err().to_string();
        assert!(err.contains("can only lower"), "{err}");
        // An override equal to the proposal is refused.
        let same =
            review("reported_by = \"path1\"\n[result]\nconfidence = \"high\"\nreason = \"x\"\n");
        assert!(check(&same, &lab, &high, now).is_err());
        // Without automated tiering the review must set the confidence.
        let manual = proposal(IntegratedState::Concordant, false);
        assert!(check(&review("reported_by = \"path1\""), &lab, &manual, now).is_err());
        let set = check(&same, &lab, &manual, now).unwrap();
        assert_eq!((set.proposed, set.reported), (None, Confidence::High));
    }

    /// Verifies: SRS-REV-002
    #[test]
    fn people_must_be_on_the_roster_and_times_plausible() {
        let lab = lab();
        let now = NOW.parse().unwrap();
        let p = proposal(IntegratedState::Concordant, true);
        let err = check(&review("reported_by = \"nobody\""), &lab, &p, now).unwrap_err();
        assert_eq!(err.exit_code(), 4);
        let verbal = |at: &str| {
            review(&format!(
                "reported_by = \"path1\"\n[[verbal]]\ngiven_by = \"path1\"\ngiven_to = \"Dr S\"\nat = \"{at}\"\nread_back = true\n"
            ))
        };
        assert!(check(&verbal("2026-11-03T15:00:00Z"), &lab, &p, now).is_ok());
        assert!(check(&verbal("2026-11-03T14:00:00Z"), &lab, &p, now).is_err());
        assert!(check(&verbal("2026-11-03T17:00:00Z"), &lab, &p, now).is_err());
    }
}
