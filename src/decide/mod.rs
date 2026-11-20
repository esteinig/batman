// SPDX-License-Identifier: AGPL-3.0-or-later
//! Decision engine: snapshot + rules + label map → proposed result.
//!
//! ```text
//! snapshot ─▶ data gate ─▶ tier ─▶ stability ─▶ harmonise ─▶ integrate ─▶ proposed result
//! ```
//!
//! All decision logic is here, in pure functions. Templates only lay out the computed result,
//! and a human confirms or overrides the proposal before a report is issued.

pub mod gates;
pub mod harmonise;
pub mod integrate;
pub mod molecular;
pub mod stability;
pub mod tiers;

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::ClassifierId;
use crate::model::labels::{Label, LabelMap};
use crate::model::profile::Profile;
use crate::model::rules::{Loaded, Rules};
use crate::model::snapshot::{ClassifierStatus, Snapshot};
use crate::snapshot::timepoint::Timepoint;

use self::gates::{Gate, gate};
use self::integrate::{Integrated, integrate};
use self::tiers::{Tier, tier};

/// The decision for one classifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassifierDecision {
    /// Availability at the cut-off.
    pub status: ClassifierStatus,
    /// Raw top class.
    pub top_class: Option<String>,
    /// Its score, 0–100.
    pub top_pct: Option<f64>,
    /// Data gate.
    pub gate: Gate,
    /// Tier of the top score.
    pub tier: Option<Tier>,
    /// Whether the top class is stable.
    pub stable: bool,
    /// Consecutive updates with that top class.
    pub stable_updates: u32,
    /// CNS5 mapping of the top class.
    pub label: Option<Label>,
    /// Whether the classifier takes part in integration: result present, gate passed and
    /// label mapped.
    pub contributes: bool,
    /// First update at which the classifier alone was reportable (gate, high, stable).
    pub first_reportable: Option<Timestamp>,
}

/// The engine's proposal. It is not a reported result until a reviewer accepts or overrides it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedResult {
    /// Snapshot decided on.
    pub snapshot_id: String,
    /// ROBIN sample ID.
    pub sample_id: String,
    /// Time point.
    pub timepoint: Timepoint,
    /// Data cut-off.
    pub cutoff: Timestamp,
    /// Rules version in force.
    pub rules_version: String,
    /// SHA-256 of `rules.toml`.
    pub rules_sha256: String,
    /// SHA-256 of `labels.csv`.
    pub labels_sha256: String,
    /// Whether the rules may be used for non-draft reports.
    pub rules_approved: bool,
    /// `false` when `auto_tier = false`: the reviewer must set the tier by hand.
    pub auto_tier: bool,
    /// The assay profile of the rules.
    #[serde(default)]
    pub profile: Profile,
    /// Per-classifier decisions.
    pub classifiers: BTreeMap<ClassifierId, ClassifierDecision>,
    /// Integrated proposal.
    pub integrated: Integrated,
    /// Things the reviewer must see (unmapped labels, other rules than at snapshot time).
    pub warnings: Vec<String>,
    /// MGMT, copy number, fusion and coverage decisions, when the snapshot has them.
    pub molecular: Option<molecular::MolecularDecision>,
}

/// Decides on a snapshot.
///
/// # Errors
///
/// [`Error::PanelMismatch`] or [`Error::PanelBedMismatch`] if the snapshot's panel check does
/// not hold under `rules` (the rules changed between snapshot and decision).
///
/// Implements: SRS-DEC-001, SRS-DEC-002, SRS-DEC-003, SRS-DEC-004, SRS-DEC-005
/// Implements: SRS-DEC-006, SRS-DEC-007, SRS-DEC-008
pub fn decide(
    snapshot: &Snapshot,
    rules: &Loaded<Rules>,
    labels: &Loaded<LabelMap>,
) -> Result<ProposedResult> {
    let r = &rules.value;
    if snapshot.panel.analysis_panel != r.expected_panel {
        return Err(Error::PanelMismatch {
            expected: r.expected_panel.clone(),
            found: snapshot.panel.analysis_panel.clone(),
        });
    }
    if !snapshot
        .panel
        .bed
        .sha256
        .eq_ignore_ascii_case(&r.panel_bed_sha256)
    {
        return Err(Error::PanelBedMismatch {
            path: snapshot.panel.bed.path.clone().into(),
            expected: r.panel_bed_sha256.to_ascii_lowercase(),
            found: snapshot.panel.bed.sha256.clone(),
        });
    }
    let mut warnings = Vec::new();
    if snapshot.provenance.rules.sha256 != rules.source.sha256 {
        warnings.push(format!(
            "snapshot was taken with rules {} ({}), decision uses {} ({})",
            snapshot.provenance.rules_version,
            short(&snapshot.provenance.rules.sha256),
            r.version,
            short(&rules.source.sha256)
        ));
    }

    let mut classifiers = BTreeMap::new();
    for id in r.classifier_ids() {
        let Some(cr) = r.for_classifier(id) else {
            continue;
        };
        let Some(snap) = snapshot.classifiers.get(&id) else {
            continue;
        };
        let gate = gate(snap.number_probes, cr);
        let label = snap
            .top_class
            .as_deref()
            .and_then(|raw| harmonise::harmonise(&labels.value, id, raw))
            .cloned();
        if let (Some(raw), None) = (&snap.top_class, &label) {
            warnings.push(format!(
                "{}: label {raw:?} is not in labels.csv; the classifier does not contribute",
                id.display_name()
            ));
        }
        // A classifier shown for information only (MARLIN on a CNS report) never contributes.
        let contributes =
            r.counts(id) && snap.status == ClassifierStatus::Ok && gate.passed && label.is_some();
        classifiers.insert(
            id,
            ClassifierDecision {
                status: snap.status,
                top_class: snap.top_class.clone(),
                top_pct: snap.top_pct,
                gate,
                tier: snap.top_pct.map(|p| tier(p, cr)),
                stable: stability::stable(snap, cr),
                stable_updates: snap.stable_updates,
                label,
                contributes,
                first_reportable: stability::first_reportable(&snap.series, cr),
            },
        );
    }
    // Only the classifiers the profile counts take part in the integrated result.
    let counted: BTreeMap<ClassifierId, ClassifierDecision> = classifiers
        .iter()
        .filter(|(id, _)| r.counts(**id))
        .map(|(id, d)| (*id, d.clone()))
        .collect();
    let integrated = integrate(&counted, &r.integrate);
    if !r.auto_tier {
        warnings.push("auto_tier = false: the reviewer must set the tier by hand".to_owned());
    }
    Ok(ProposedResult {
        snapshot_id: snapshot.snapshot_id.clone(),
        sample_id: snapshot.sample_id.clone(),
        timepoint: snapshot.timepoint,
        cutoff: snapshot.cutoff,
        rules_version: r.version.clone(),
        rules_sha256: rules.source.sha256.clone(),
        labels_sha256: labels.source.sha256.clone(),
        rules_approved: r.is_approved(),
        auto_tier: r.auto_tier,
        profile: r.profile,
        classifiers,
        integrated,
        warnings,
        molecular: snapshot.molecular.as_ref().map(|m| molecular::decide(m, r)),
    })
}

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}
