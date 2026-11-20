// SPDX-License-Identifier: AGPL-3.0-or-later
//! Validation support (plan §11.3, roadmap phase 5): replay a cohort of finished runs with known
//! diagnoses at fixed time points, measure the proposals against the diagnoses, sweep candidate
//! rule values, and write the results and a validation report for the laboratory's file.
//!
//! Each run and time point is snapshotted once with the rules file as given, exactly as for a
//! report; each grid point of a sweep decides the same snapshots again with its rule values.
//! batman measures; the laboratory chooses the values and approves the rules.

pub mod cohort;
pub mod metrics;
pub mod output;
pub mod report;
pub mod sweep;

use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;
use serde::Serialize;

use crate::decide::integrate::IntegratedState;
use crate::decide::molecular::MgmtStatus;
use crate::decide::{ProposedResult, decide};
use crate::error::Result;
use crate::ingest::robin::{RobinSample, panel};
use crate::model::ClassifierId;
use crate::model::labels::LabelMap;
use crate::model::rules::{Loaded, Rules};
use crate::model::snapshot::Snapshot;
use crate::snapshot::freeze;
use crate::snapshot::timepoint::Timepoint;
use crate::validate::cohort::{Cohort, MgmtReference, Truth};
use crate::validate::metrics::{
    ClassifierMetrics, MgmtMetrics, Scored, TimeToCall, TimepointMetrics, classifier_metrics,
    mgmt_metrics, score, time_to_call, timepoint_metrics,
};
use crate::validate::sweep::{Acceptance, Sweep};

/// Inputs of a validation.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The cohort.
    pub cohort: &'a Loaded<Cohort>,
    /// Rules file (the baseline; a sweep varies it).
    pub rules: &'a Loaded<Rules>,
    /// Label map.
    pub labels: &'a Loaded<LabelMap>,
    /// Panel BED of the ROBIN installation.
    pub panel_bed: &'a Path,
    /// Time points.
    pub timepoints: &'a [Timepoint],
    /// Threshold sweep, if any.
    pub sweep: Option<&'a Loaded<Sweep>>,
    /// The current time.
    pub now: Timestamp,
}

/// One run at one time point under the baseline rules.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunPoint {
    /// Time point.
    pub timepoint: Timepoint,
    /// Snapshot ID.
    pub snapshot_id: String,
    /// Integrated state.
    pub state: IntegratedState,
    /// Called family.
    pub family: Option<String>,
    /// Called type.
    pub cns5_type: Option<String>,
    /// Supporting classifiers.
    pub supporting: Vec<ClassifierId>,
    /// Against the known diagnosis.
    pub scored: Scored,
    /// MGMT status, if the snapshot has an MGMT result.
    pub mgmt: Option<MgmtStatus>,
}

/// One run of the cohort.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunResult {
    /// The laboratory's run ID.
    pub run_id: String,
    /// ROBIN sample ID, once read.
    pub sample_id: Option<String>,
    /// Known diagnosis.
    pub truth: Truth,
    /// Why the run was left out, if it was.
    pub excluded: Option<String>,
    /// Results by time point (empty when excluded).
    pub points: Vec<RunPoint>,
}

/// Metrics of one set of rules over the cohort.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evaluation {
    /// Integrated metrics per time point.
    pub metrics: Vec<TimepointMetrics>,
    /// Per classifier and time point.
    pub classifiers: Vec<ClassifierMetrics>,
    /// Time to the first call: integrated, then per classifier.
    pub time_to_call: Vec<TimeToCall>,
    /// MGMT against the reference at the last time point, when the cohort has references.
    pub mgmt: Option<MgmtMetrics>,
    /// Acceptance criteria not met (empty when met or when there are none).
    pub failures: Vec<String>,
}

/// One grid point of a sweep.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SweepPoint {
    /// Index, from 1.
    pub index: usize,
    /// Values, in the order of the sweep's parameters.
    pub values: Vec<f64>,
    /// Why the rules with these values are invalid, if they are.
    pub invalid: Vec<String>,
    /// The metrics (none when invalid).
    pub evaluation: Option<Evaluation>,
}

impl SweepPoint {
    /// Whether the point is valid and meets every acceptance criterion.
    #[must_use]
    pub fn meets(&self) -> bool {
        self.invalid.is_empty()
            && self
                .evaluation
                .as_ref()
                .is_some_and(|e| e.failures.is_empty())
    }
}

/// A sweep's results.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SweepResult {
    /// The sweep.
    pub sweep: Sweep,
    /// Every grid point.
    pub points: Vec<SweepPoint>,
}

/// A validation's results.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Validation {
    /// Time points, earliest first.
    pub timepoints: Vec<Timepoint>,
    /// Every run.
    pub runs: Vec<RunResult>,
    /// Metrics under the rules file as given.
    pub baseline: Evaluation,
    /// The sweep, if one was given.
    pub sweep: Option<SweepResult>,
}

/// The snapshots of one run, or why it was left out.
fn snapshots(
    req: &Request<'_>,
    run: &cohort::CohortRun,
    tps: &[Timepoint],
) -> Result<Vec<Snapshot>> {
    let sample = RobinSample::load(&run.sample_dir)?;
    let check = panel::check(&sample.run, &req.rules.value, req.panel_bed)?;
    tps.iter()
        .map(|&timepoint| {
            freeze::build(&freeze::Request {
                sample: &sample,
                rules: req.rules,
                panel: &check,
                timepoint,
                t0: run.t0,
                now: req.now,
            })
        })
        .collect()
}

/// Minutes from T0 of the proposal `p` to `t`.
fn minutes_after_t0(p: &ProposedResult, t: Timestamp) -> f64 {
    let t0 = p.cutoff - p.timepoint.duration();
    #[expect(clippy::cast_precision_loss, reason = "minutes over days")]
    let s = t.duration_since(t0).as_secs() as f64;
    s / 60.0
}

/// Measures the proposals of every included run (`decided[i][j]`: run `i`, time point `j`).
///
/// Implements: SRS-VAL-002, SRS-VAL-003
fn evaluate(
    tps: &[Timepoint],
    truths: &[&Truth],
    decided: &[Vec<ProposedResult>],
    acceptance: Option<&Acceptance>,
) -> Evaluation {
    let scored: Vec<Vec<Scored>> = decided
        .iter()
        .zip(truths)
        .map(|(ps, t)| ps.iter().map(|p| score(p, t)).collect())
        .collect();
    // The classifiers the profile counts (all proposals of a cohort share the rules).
    let ids: Vec<ClassifierId> = decided.iter().flatten().next().map_or_else(
        || ClassifierId::ALL.to_vec(),
        |p| p.profile.counted().to_vec(),
    );
    let mut metrics = Vec::new();
    let mut classifiers = Vec::new();
    for (j, &tp) in tps.iter().enumerate() {
        let at: Vec<&Scored> = scored.iter().map(|s| &s[j]).collect();
        metrics.push(timepoint_metrics(tp, &at));
        let pairs: Vec<(&ProposedResult, &Truth)> = decided
            .iter()
            .zip(truths)
            .map(|(ps, t)| (&ps[j], *t))
            .collect();
        for &id in &ids {
            classifiers.push(classifier_metrics(id, tp, &pairs));
        }
    }
    let first_call: Vec<Option<f64>> = scored
        .iter()
        .map(|s| {
            s.iter()
                .position(|x| x.outcome.is_call())
                .map(|j| f64::from(tps[j].minutes()))
        })
        .collect();
    let mut time = vec![time_to_call(
        "Integrated (first time point with a call)",
        &first_call,
    )];
    for &id in &ids {
        let firsts: Vec<Option<f64>> = decided
            .iter()
            .filter_map(|ps| ps.last())
            .map(|p| {
                p.classifiers
                    .get(&id)
                    .and_then(|c| c.first_reportable)
                    .map(|t| minutes_after_t0(p, t))
            })
            .collect();
        time.push(time_to_call(id.display_name(), &firsts));
    }
    let mgmt_pairs: Vec<(Option<MgmtStatus>, MgmtReference)> = decided
        .iter()
        .zip(truths)
        .filter_map(|(ps, t)| {
            let reference = t.mgmt?;
            let status = ps
                .last()
                .and_then(|p| p.molecular.as_ref())
                .and_then(|m| m.mgmt.as_ref())
                .map(|m| m.status);
            Some((status, reference))
        })
        .collect();
    let mgmt = (!mgmt_pairs.is_empty()).then(|| mgmt_metrics(&mgmt_pairs));
    let failures = acceptance.map_or_else(Vec::new, |a| a.failures(&metrics, mgmt.as_ref()));
    Evaluation {
        metrics,
        classifiers,
        time_to_call: time,
        mgmt,
        failures,
    }
}

/// Decides every frozen snapshot of the included runs with the given rules.
type DecideAll<'a> = dyn Fn(&Loaded<Rules>) -> Result<Vec<Vec<ProposedResult>>> + 'a;

/// Evaluates every grid point of `s`; `decide_all` decides the frozen snapshots with given rules.
fn sweep_points(
    req: &Request<'_>,
    s: &Loaded<Sweep>,
    tps: &[Timepoint],
    truths: &[&Truth],
    decide_all: &DecideAll<'_>,
) -> Result<SweepResult> {
    let mut points = Vec::new();
    for index in 0..s.value.points() {
        let values = s.value.point(index);
        let (value, invalid) = s.value.apply(&req.rules.value, &values);
        let evaluation = if invalid.is_empty() {
            let rules = Loaded {
                value,
                source: req.rules.source.clone(),
            };
            Some(evaluate(
                tps,
                truths,
                &decide_all(&rules)?,
                Some(&s.value.acceptance),
            ))
        } else {
            None
        };
        points.push(SweepPoint {
            index: index + 1,
            values,
            invalid,
            evaluation,
        });
    }
    Ok(SweepResult {
        sweep: s.value.clone(),
        points,
    })
}

/// Replays the cohort, measures it under the rules file, and evaluates each sweep point.
///
/// A run that cannot be read, fails the panel check or has a time point in the future is left
/// out and listed with the reason; it is never counted.
///
/// # Errors
///
/// Any error from deciding a frozen snapshot; errors reading a run only leave that run out.
///
/// Implements: SRS-VAL-002, SRS-VAL-003, SRS-VAL-004
pub fn run(req: &Request<'_>) -> Result<Validation> {
    let mut tps: Vec<Timepoint> = req.timepoints.to_vec();
    tps.sort_by_key(|t| t.minutes());
    tps.dedup();

    let mut runs = Vec::new();
    let mut frozen: Vec<(usize, Vec<Snapshot>)> = Vec::new();
    for (i, run) in req.cohort.value.runs.iter().enumerate() {
        match snapshots(req, run, &tps) {
            Ok(s) => {
                runs.push(RunResult {
                    run_id: run.run_id.clone(),
                    sample_id: s.first().map(|x| x.sample_id.clone()),
                    truth: run.truth.clone(),
                    excluded: None,
                    points: Vec::new(),
                });
                frozen.push((i, s));
            }
            Err(e) => {
                log::warn!("validation: run {} left out: {e}", run.run_id);
                runs.push(RunResult {
                    run_id: run.run_id.clone(),
                    sample_id: None,
                    truth: run.truth.clone(),
                    excluded: Some(e.to_string()),
                    points: Vec::new(),
                });
            }
        }
    }
    let truths: Vec<&Truth> = frozen
        .iter()
        .map(|(i, _)| &req.cohort.value.runs[*i].truth)
        .collect();
    let decide_all = |rules: &Loaded<Rules>| -> Result<Vec<Vec<ProposedResult>>> {
        frozen
            .iter()
            .map(|(_, snaps)| {
                snaps
                    .iter()
                    .map(|s| decide(s, rules, req.labels))
                    .collect::<Result<Vec<_>>>()
            })
            .collect()
    };
    let decided = decide_all(req.rules)?;
    let acceptance = req.sweep.map(|s| &s.value.acceptance);
    let baseline = evaluate(&tps, &truths, &decided, acceptance);

    let mut k = 0;
    for r in &mut runs {
        if r.excluded.is_some() {
            continue;
        }
        r.points = decided[k]
            .iter()
            .zip(&frozen[k].1)
            .map(|(p, s)| RunPoint {
                timepoint: p.timepoint,
                snapshot_id: s.snapshot_id.clone(),
                state: p.integrated.state,
                family: p.integrated.family.clone(),
                cns5_type: p.integrated.cns5_type.clone(),
                supporting: p.integrated.supporting.clone(),
                scored: score(p, &r.truth),
                mgmt: p
                    .molecular
                    .as_ref()
                    .and_then(|m| m.mgmt.as_ref())
                    .map(|m| m.status),
            })
            .collect();
        k += 1;
    }

    let sweep = req
        .sweep
        .map(|s| sweep_points(req, s, &tps, &truths, &decide_all))
        .transpose()?;
    Ok(Validation {
        timepoints: tps,
        runs,
        baseline,
        sweep,
    })
}

/// Counts of the included runs by known family, largest first.
#[must_use]
pub fn families(v: &Validation) -> Vec<(String, usize)> {
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for r in v.runs.iter().filter(|r| r.excluded.is_none()) {
        *by.entry(r.truth.family.as_str()).or_insert(0) += 1;
    }
    let mut out: Vec<(String, usize)> = by.into_iter().map(|(f, n)| (f.to_owned(), n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
