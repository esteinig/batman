// SPDX-License-Identifier: AGPL-3.0-or-later
//! Validation metrics (plan §11.3): per time point, the call rate, accuracy at CNS5 family and
//! type level, the wrong-call, discordance and no-call rates and the time to the first call,
//! each proportion with a Wilson 95 % interval; per classifier, the reportable rate and its
//! accuracy; and the MGMT agreement with the reference method.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::decide::ProposedResult;
use crate::decide::integrate::IntegratedState;
use crate::decide::molecular::MgmtStatus;
use crate::decide::tiers::Tier;
use crate::model::ClassifierId;
use crate::snapshot::timepoint::Timepoint;
use crate::validate::cohort::{MgmtReference, Truth};

/// What the integrated proposal of one run at one time point was, against the known diagnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// A call in the right CNS5 family, and the right type where both are known.
    Correct,
    /// A call in the right family but the wrong type.
    TypeWrong,
    /// A call in another family.
    Wrong,
    /// Discordant classifiers: no call.
    Discordant,
    /// Indeterminate: no call.
    NoCall,
    /// No classifier passed its data gate.
    InsufficientData,
}

impl Outcome {
    /// Short form for tables and CSV.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Correct => "correct",
            Self::TypeWrong => "type wrong",
            Self::Wrong => "WRONG",
            Self::Discordant => "discordant",
            Self::NoCall => "no call",
            Self::InsufficientData => "insufficient data",
        }
    }

    /// Whether the proposal named a class.
    #[must_use]
    pub fn is_call(self) -> bool {
        matches!(self, Self::Correct | Self::TypeWrong | Self::Wrong)
    }

    /// Whether the call is in the right family.
    #[must_use]
    pub fn family_right(self) -> bool {
        matches!(self, Self::Correct | Self::TypeWrong)
    }
}

/// One run at one time point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Scored {
    /// Outcome.
    pub outcome: Outcome,
    /// Whether the type could be compared (both the call and the truth name one).
    pub type_assessed: bool,
    /// Whether the call was concordant (the high-confidence state).
    pub concordant: bool,
}

/// Scores the integrated proposal of `p` against `truth`.
///
/// Implements: SRS-VAL-002
#[must_use]
pub fn score(p: &ProposedResult, truth: &Truth) -> Scored {
    let i = &p.integrated;
    let outcome = match i.state {
        IntegratedState::Discordant => Outcome::Discordant,
        IntegratedState::Indeterminate => Outcome::NoCall,
        IntegratedState::InsufficientData => Outcome::InsufficientData,
        IntegratedState::Concordant | IntegratedState::SingleClassifier => {
            if i.family.as_deref() == Some(truth.family.as_str()) {
                match (&i.cns5_type, &truth.cns5_type) {
                    (Some(called), Some(known)) if called != known => Outcome::TypeWrong,
                    _ => Outcome::Correct,
                }
            } else {
                Outcome::Wrong
            }
        }
    };
    Scored {
        outcome,
        type_assessed: outcome.family_right() && i.cns5_type.is_some() && truth.cns5_type.is_some(),
        concordant: i.state == IntegratedState::Concordant,
    }
}

/// A proportion with its Wilson 95 % interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rate {
    /// Numerator.
    pub n: u32,
    /// Denominator.
    pub of: u32,
    /// `n / of` in %, `None` when `of` is 0.
    pub pct: Option<f64>,
    /// Lower bound of the Wilson 95 % interval, %.
    pub low: Option<f64>,
    /// Upper bound, %.
    pub high: Option<f64>,
}

const Z95: f64 = 1.959_963_984_540_054;

impl Rate {
    /// `n` of `of`, with the Wilson score interval at 95 %.
    ///
    /// Implements: SRS-VAL-002
    #[must_use]
    pub fn new(n: u32, of: u32) -> Self {
        if of == 0 {
            return Self {
                n,
                of,
                pct: None,
                low: None,
                high: None,
            };
        }
        let (k, m) = (f64::from(n), f64::from(of));
        let p = k / m;
        let z2 = Z95 * Z95;
        let centre = (p + z2 / (2.0 * m)) / (1.0 + z2 / m);
        let half = Z95 / (1.0 + z2 / m) * (p * (1.0 - p) / m + z2 / (4.0 * m * m)).sqrt();
        Self {
            n,
            of,
            pct: Some(100.0 * p),
            low: Some((100.0 * (centre - half)).max(0.0)),
            high: Some((100.0 * (centre + half)).min(100.0)),
        }
    }

    /// `12/20 (60.0 %; 38.7–78.1)`, or `—` without a denominator.
    #[must_use]
    pub fn display(&self) -> String {
        match (self.pct, self.low, self.high) {
            (Some(p), Some(l), Some(h)) => {
                format!("{}/{} ({p:.1} %; {l:.1}–{h:.1})", self.n, self.of)
            }
            _ => "—".to_owned(),
        }
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Metrics of the integrated proposal at one time point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimepointMetrics {
    /// Time point.
    pub timepoint: Timepoint,
    /// Runs evaluated.
    pub runs: u32,
    /// Calls, of runs.
    pub calls: Rate,
    /// Calls in the right family, of calls.
    pub family_accuracy: Rate,
    /// Calls of the right type, of calls whose type could be compared.
    pub type_accuracy: Rate,
    /// Calls in the wrong family, of runs.
    pub wrong: Rate,
    /// Discordant, of runs.
    pub discordant: Rate,
    /// Indeterminate, of runs.
    pub no_call: Rate,
    /// Insufficient data, of runs.
    pub insufficient: Rate,
    /// Concordant (high-confidence) calls, of runs.
    pub concordant: Rate,
    /// Concordant calls in the right family, of concordant calls.
    pub concordant_accuracy: Rate,
}

/// Metrics at one time point over `scored`.
///
/// Implements: SRS-VAL-002
#[must_use]
pub fn timepoint_metrics(timepoint: Timepoint, scored: &[&Scored]) -> TimepointMetrics {
    let runs = count(scored.len());
    let n = |f: &dyn Fn(&Scored) -> bool| count(scored.iter().filter(|s| f(s)).count());
    let calls = n(&|s| s.outcome.is_call());
    let right = n(&|s| s.outcome.family_right());
    let assessed = n(&|s| s.type_assessed);
    let type_right = n(&|s| s.type_assessed && s.outcome == Outcome::Correct);
    let conc = n(&|s| s.concordant);
    let conc_right = n(&|s| s.concordant && s.outcome.family_right());
    TimepointMetrics {
        timepoint,
        runs,
        calls: Rate::new(calls, runs),
        family_accuracy: Rate::new(right, calls),
        type_accuracy: Rate::new(type_right, assessed),
        wrong: Rate::new(n(&|s| s.outcome == Outcome::Wrong), runs),
        discordant: Rate::new(n(&|s| s.outcome == Outcome::Discordant), runs),
        no_call: Rate::new(n(&|s| s.outcome == Outcome::NoCall), runs),
        insufficient: Rate::new(n(&|s| s.outcome == Outcome::InsufficientData), runs),
        concordant: Rate::new(conc, runs),
        concordant_accuracy: Rate::new(conc_right, conc),
    }
}

/// One classifier at one time point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClassifierMetrics {
    /// Classifier.
    pub classifier: ClassifierId,
    /// Time point.
    pub timepoint: Timepoint,
    /// Runs with a result that passed the data gate, of runs.
    pub passed_gate: Rate,
    /// Runs where the classifier is reportable (high, stable and contributing), of runs.
    pub reportable: Rate,
    /// Reportable runs whose CNS5 family is right, of reportable runs.
    pub accuracy: Rate,
}

/// Whether classifier `id` is reportable in `p`: high, stable and contributing.
#[must_use]
pub fn reportable(p: &ProposedResult, id: ClassifierId) -> bool {
    p.classifiers
        .get(&id)
        .is_some_and(|c| c.contributes && c.stable && c.tier == Some(Tier::High))
}

/// Per-classifier metrics at one time point over `(proposal, truth)` pairs.
///
/// Implements: SRS-VAL-002
#[must_use]
pub fn classifier_metrics(
    id: ClassifierId,
    timepoint: Timepoint,
    runs: &[(&ProposedResult, &Truth)],
) -> ClassifierMetrics {
    let total = count(runs.len());
    let gate = count(
        runs.iter()
            .filter(|(p, _)| p.classifiers.get(&id).is_some_and(|c| c.gate.passed))
            .count(),
    );
    let rep: Vec<_> = runs.iter().filter(|(p, _)| reportable(p, id)).collect();
    let right = rep
        .iter()
        .filter(|(p, t)| {
            p.classifiers
                .get(&id)
                .and_then(|c| c.label.as_ref())
                .is_some_and(|l| l.cns5_family == t.family)
        })
        .count();
    ClassifierMetrics {
        classifier: id,
        timepoint,
        passed_gate: Rate::new(gate, total),
        reportable: Rate::new(count(rep.len()), total),
        accuracy: Rate::new(count(right), count(rep.len())),
    }
}

/// Time to the first call over the runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimeToCall {
    /// What is timed: `Integrated` or a classifier's name.
    pub what: String,
    /// Runs timed.
    pub runs: u32,
    /// Runs that reached a (reportable) call.
    pub called: u32,
    /// Median minutes after T0 over the runs that reached it.
    pub median_min: Option<f64>,
    /// Shortest.
    pub min_min: Option<f64>,
    /// Longest.
    pub max_min: Option<f64>,
}

/// Summary of `minutes` (one entry per run; `None` when the run never got there).
///
/// Implements: SRS-VAL-002
#[must_use]
pub fn time_to_call(what: &str, minutes: &[Option<f64>]) -> TimeToCall {
    let mut v: Vec<f64> = minutes.iter().flatten().copied().collect();
    v.sort_by(f64::total_cmp);
    let median = match v.len() {
        0 => None,
        n if n % 2 == 1 => Some(v[n / 2]),
        n => Some(f64::midpoint(v[n / 2 - 1], v[n / 2])),
    };
    TimeToCall {
        what: what.to_owned(),
        runs: count(minutes.len()),
        called: count(v.len()),
        median_min: median,
        min_min: v.first().copied(),
        max_min: v.last().copied(),
    }
}

/// MGMT status against the reference method, over the runs that have a reference.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MgmtMetrics {
    /// Runs with a reference status.
    pub runs: u32,
    /// Counts by (reference, batman's status or `no result`).
    pub table: BTreeMap<(MgmtReference, String), u32>,
    /// Methylated or unmethylated calls that match the reference, of those calls.
    pub agreement: Rate,
    /// Borderline, of runs.
    pub borderline: Rate,
    /// Not assessable or no MGMT result, of runs.
    pub not_assessed: Rate,
}

/// MGMT agreement over `(status, reference)` pairs (`None` status: no MGMT result).
///
/// Implements: SRS-VAL-003
#[must_use]
pub fn mgmt_metrics(pairs: &[(Option<MgmtStatus>, MgmtReference)]) -> MgmtMetrics {
    let mut table = BTreeMap::new();
    let (mut called, mut agree, mut border, mut none) = (0u32, 0u32, 0u32, 0u32);
    for (status, reference) in pairs {
        let key = status.map_or("No result", MgmtStatus::label).to_owned();
        *table.entry((*reference, key)).or_insert(0) += 1;
        match status {
            Some(MgmtStatus::Methylated) => {
                called += 1;
                agree += u32::from(*reference == MgmtReference::Methylated);
            }
            Some(MgmtStatus::Unmethylated) => {
                called += 1;
                agree += u32::from(*reference == MgmtReference::Unmethylated);
            }
            Some(MgmtStatus::Borderline) => border += 1,
            Some(MgmtStatus::NotAssessable) | None => none += 1,
        }
    }
    let runs = count(pairs.len());
    MgmtMetrics {
        runs,
        table,
        agreement: Rate::new(agree, called),
        borderline: Rate::new(border, runs),
        not_assessed: Rate::new(none, runs),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{Outcome, Rate, Scored, mgmt_metrics, time_to_call, timepoint_metrics};
    use crate::decide::molecular::MgmtStatus;
    use crate::validate::cohort::MgmtReference;

    /// Verifies: SRS-VAL-002
    #[test]
    fn wilson_intervals_match_published_values() {
        // Newcombe (1998), Statistics in Medicine 17:857, table I, method 3 (Wilson score).
        for (n, of, lo, hi) in [
            (81, 263, 25.53, 36.62),
            (15, 148, 6.24, 16.05),
            (0, 20, 0.0, 16.11),
            (1, 29, 0.61, 17.18),
        ] {
            let r = Rate::new(n, of);
            assert!((r.low.unwrap() - lo).abs() < 0.006, "{n}/{of} {r:?}");
            assert!((r.high.unwrap() - hi).abs() < 0.006, "{n}/{of} {r:?}");
        }
        assert_eq!(Rate::new(0, 0).display(), "—");
        assert_eq!(Rate::new(3, 4).display(), "3/4 (75.0 %; 30.1–95.4)");
    }

    /// Verifies: SRS-VAL-002
    #[test]
    fn timepoint_metrics_count_each_outcome_once() {
        let s = |outcome, type_assessed, concordant| Scored {
            outcome,
            type_assessed,
            concordant,
        };
        let all = [
            s(Outcome::Correct, true, true),
            s(Outcome::Correct, false, false),
            s(Outcome::TypeWrong, true, true),
            s(Outcome::Wrong, false, true),
            s(Outcome::Discordant, false, false),
            s(Outcome::NoCall, false, false),
            s(Outcome::InsufficientData, false, false),
        ];
        let refs: Vec<&Scored> = all.iter().collect();
        let m = timepoint_metrics("2h".parse().unwrap(), &refs);
        assert_eq!((m.runs, m.calls.n, m.calls.of), (7, 4, 7));
        assert_eq!((m.family_accuracy.n, m.family_accuracy.of), (3, 4));
        assert_eq!((m.type_accuracy.n, m.type_accuracy.of), (1, 2));
        assert_eq!(
            (m.wrong.n, m.discordant.n, m.no_call.n, m.insufficient.n),
            (1, 1, 1, 1)
        );
        assert_eq!((m.concordant.n, m.concordant_accuracy.n), (3, 2));
    }

    /// Verifies: SRS-VAL-002, SRS-VAL-003
    #[test]
    fn time_to_call_and_mgmt_agreement() {
        let t = time_to_call("Integrated", &[Some(60.0), None, Some(120.0), Some(30.0)]);
        assert_eq!((t.runs, t.called), (4, 3));
        assert_eq!(
            (t.median_min, t.min_min, t.max_min),
            (Some(60.0), Some(30.0), Some(120.0))
        );
        let even = time_to_call("x", &[Some(60.0), Some(120.0)]);
        assert_eq!(even.median_min, Some(90.0));

        let m = mgmt_metrics(&[
            (Some(MgmtStatus::Methylated), MgmtReference::Methylated),
            (Some(MgmtStatus::Unmethylated), MgmtReference::Methylated),
            (Some(MgmtStatus::Unmethylated), MgmtReference::Unmethylated),
            (Some(MgmtStatus::Borderline), MgmtReference::Methylated),
            (None, MgmtReference::Unmethylated),
        ]);
        assert_eq!((m.agreement.n, m.agreement.of), (2, 3));
        assert_eq!((m.borderline.n, m.not_assessed.n, m.runs), (1, 1, 5));
        assert_eq!(
            m.table[&(MgmtReference::Methylated, "Unmethylated".to_owned())],
            1
        );
    }
}
