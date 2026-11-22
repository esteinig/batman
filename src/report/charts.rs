// SPDX-License-Identifier: AGPL-3.0-or-later
//! Clinical timelines: chart data computed here so the templates only draw.
//!
//! Every chart is a timeline over the report's time points (stages): each stage is a column of
//! equal width centred on its time point, headed by the call at that time point, with a large
//! haloed marker for every classifier labelled with its statistics. Between stages the time
//! axis is linear, so the lines keep their shape; the axis note says the spacing is per time
//! point, not to scale.

use jiff::Timestamp;
use serde::Serialize;

use crate::audit::review::Reviewed;
use crate::decide::integrate::IntegratedState;
use crate::decide::tiers::Tier;
use crate::decide::{ClassifierDecision, ProposedResult};
use crate::model::ClassifierId;
use crate::model::review::Confidence;
use crate::model::rules::Rules;
use crate::model::snapshot::{ClassifierSnapshot, Snapshot};
use crate::report::headline::BoxStyle;
use crate::snapshot::timepoint::Timepoint;

/// Most points drawn per series.
pub const MAX_POINTS: usize = 200;

/// Colour-blind-safe colours (Okabe–Ito), dash patterns and short codes per classifier, so a
/// series can be told apart in greyscale by its line style and label.
const STYLES: [(ClassifierId, &str, &str, &str); 5] = [
    (ClassifierId::Sturgeon, "#0072B2", "solid", "ST"),
    (ClassifierId::Nanodx, "#D55E00", "dashed", "ND"),
    (ClassifierId::Pannanodx, "#009E73", "dotted", "PN"),
    (ClassifierId::RandomForest, "#CC79A7", "dash-dotted", "RF"),
    (ClassifierId::Marlin, "#0072B2", "solid", "ML"),
];

/// Colours of the class lines in a classifier's timeline, with their dash patterns.
const CLASS_STYLES: [(&str, &str); 3] = [
    ("#000000", "solid"),
    ("#E69F00", "dashed"),
    ("#56B4E9", "dotted"),
];

/// One line in a chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Series {
    /// Legend text.
    pub name: String,
    /// Line colour.
    pub color: String,
    /// Typst dash pattern.
    pub dash: String,
    /// Unbroken runs of `[x on the timeline (0–1), value]`, oldest first. A line is broken
    /// where the value is not known (a class outside an update's top classes), never drawn
    /// across the gap.
    pub segments: Vec<Vec<[f64; 2]>>,
}

/// A labelled axis position.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tick {
    /// Value on the axis.
    pub value: f64,
    /// Label.
    pub label: String,
}

/// A dashed reference line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Threshold {
    /// Value on the y axis.
    pub value: f64,
    /// Label printed beside the line.
    pub label: String,
}

/// The heading of one stage of a timeline: the call at that time point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Milestone {
    /// Short time, e.g. `2h`.
    pub time: String,
    /// The top-ranking call at this time point, or the no-call statement.
    pub call: String,
    /// One line of support, e.g. `concordant · ST, ND`.
    pub detail: String,
    /// State icon.
    pub icon: String,
    /// Border.
    pub style: BoxStyle,
    /// Whether this is the report's own time point.
    pub current: bool,
}

/// A large, haloed point at a stage, labelled with its statistics.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marker {
    /// Stage index (0-based).
    pub stage: usize,
    /// X on the timeline (0–1).
    pub x: f64,
    /// Value.
    pub y: f64,
    /// Fill colour.
    pub color: String,
    /// Label lines.
    pub lines: Vec<String>,
    /// Drawn with a black ring and a bold label (the classifier supports the call, or is
    /// reportable on its own).
    pub strong: bool,
}

/// A timeline chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chart {
    /// Title.
    pub title: String,
    /// Description for screen readers (PDF/UA), including the call at every time point.
    pub alt: String,
    /// Top of the y axis.
    pub y_max: f64,
    /// Y axis label.
    pub y_label: String,
    /// X ticks (T0 and the stages).
    pub x_ticks: Vec<Tick>,
    /// Y ticks.
    pub y_ticks: Vec<Tick>,
    /// Reference lines.
    pub thresholds: Vec<Threshold>,
    /// Lines.
    pub series: Vec<Series>,
    /// One heading per stage.
    pub milestones: Vec<Milestone>,
    /// Points at the stages.
    pub markers: Vec<Marker>,
    /// Key to the marker labels.
    pub key: String,
}

/// One time point on a timeline: the snapshot rewound to it and the decision on it.
#[derive(Debug, Clone)]
pub struct Stage {
    /// The time point.
    pub timepoint: Timepoint,
    /// The snapshot at that time point.
    pub snapshot: Snapshot,
    /// The decision on it.
    pub proposal: ProposedResult,
    /// Whether this is the report's own time point.
    pub current: bool,
}

/// The time axis: one column of equal width per stage with the stage's time point at the
/// centre of its column, and time linear between neighbouring time points (T0 is the left edge).
/// The half column right of the last time point is left free for its labels.
#[derive(Debug, Clone)]
pub struct TimeAxis {
    /// `(minutes, position)` of T0 and of each stage.
    knots: Vec<(f64, f64)>,
}

impl TimeAxis {
    /// An axis with stages at `minutes` (ascending, positive).
    #[must_use]
    pub fn new(minutes: &[u32]) -> Self {
        #[expect(clippy::cast_precision_loss, reason = "a handful of stages")]
        let k = minutes.len().max(1) as f64;
        let mut knots = vec![(0.0, 0.0)];
        #[expect(clippy::cast_precision_loss, reason = "a handful of stages")]
        knots.extend(
            minutes
                .iter()
                .enumerate()
                .map(|(i, m)| (f64::from(*m), (i as f64 + 0.5) / k)),
        );
        Self { knots }
    }

    /// Position (0–1) of `minutes` since T0; times after the last time point stay on it.
    ///
    /// Implements: SRS-RPT-006
    #[must_use]
    pub fn map(&self, minutes: f64) -> f64 {
        for w in self.knots.windows(2) {
            let ((m0, x0), (m1, x1)) = (w[0], w[1]);
            if minutes <= m1 {
                let span = (m1 - m0).max(f64::EPSILON);
                let frac = ((minutes - m0) / span).clamp(0.0, 1.0);
                return x0 + frac * (x1 - x0);
            }
        }
        self.knots.last().map_or(0.0, |k| k.1)
    }

    /// Ticks at T0 and at every stage.
    #[must_use]
    pub fn ticks(&self) -> Vec<Tick> {
        self.knots
            .iter()
            .map(|(m, x)| Tick {
                value: *x,
                label: if *m == 0.0 {
                    "T0".into()
                } else {
                    format!("T0+{}", minutes_label(*m))
                },
            })
            .collect()
    }
}

/// Keeps at most `max` points, evenly spaced by index, always including the first and the last.
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn downsample(points: &[[f64; 2]], max: usize) -> Vec<[f64; 2]> {
    if points.len() <= max || max < 2 {
        return points.to_vec();
    }
    let last = points.len() - 1;
    (0..max).map(|i| points[i * last / (max - 1)]).collect()
}

fn minutes_since(t0: Timestamp, t: Timestamp) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "seconds in a run fit in f64")]
    let secs = t.duration_since(t0).as_secs() as f64;
    secs / 60.0
}

/// `0`, `30m`, `1h`, `1h30m`.
#[must_use]
pub fn minutes_label(minutes: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "tick values are whole, non-negative minutes"
    )]
    let m = minutes.round() as u64;
    match (m / 60, m % 60) {
        (0, 0) => "0".into(),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m}m"),
    }
}

fn pct_ticks() -> Vec<Tick> {
    [0.0, 25.0, 50.0, 75.0, 100.0]
        .into_iter()
        .map(|v| Tick {
            value: v,
            label: format!("{v:.0}"),
        })
        .collect()
}

fn style(id: ClassifierId) -> (&'static str, &'static str, &'static str) {
    STYLES
        .iter()
        .find(|(c, ..)| *c == id)
        .map_or(("#000000", "solid", "?"), |(_, colour, dash, code)| {
            (*colour, *dash, *code)
        })
}

/// Short code of a classifier on timeline labels (`ST`, `ND`, `PN`, `RF`).
#[must_use]
pub fn code(id: ClassifierId) -> &'static str {
    style(id).2
}

fn tier_word(tier: Option<Tier>) -> &'static str {
    match tier {
        Some(Tier::High) => "High",
        Some(Tier::Medium) => "Med",
        Some(Tier::Low) => "Low",
        None => "—",
    }
}

/// High, stable and past the data gate: reportable on its own.
fn reportable(d: &ClassifierDecision) -> bool {
    d.gate.passed && d.stable && d.tier == Some(Tier::High)
}

/// Name of the class of an integrated proposal.
fn class_of(p: &ProposedResult) -> String {
    p.integrated
        .cns5_type
        .clone()
        .or_else(|| p.integrated.family.clone())
        .unwrap_or_default()
}

/// The integrated call at a stage, for the overview's headings.
fn integrated_milestone(stage: &Stage) -> Milestone {
    let i = &stage.proposal.integrated;
    let supporting = i
        .supporting
        .iter()
        .map(|c| code(*c))
        .collect::<Vec<_>>()
        .join(", ");
    let (call, detail, icon, style) = match i.state {
        IntegratedState::Concordant => (
            class_of(&stage.proposal),
            if stage.proposal.profile.single_evidence() {
                format!("high confidence · {supporting}")
            } else {
                format!("concordant · {supporting}")
            },
            "✔",
            BoxStyle::Solid,
        ),
        IntegratedState::SingleClassifier => (
            class_of(&stage.proposal),
            if i.candidates.is_empty() {
                format!("single classifier · {supporting}")
            } else {
                format!("majority · {supporting}")
            },
            "◐",
            BoxStyle::Solid,
        ),
        IntegratedState::Discordant => (
            "Discordant".into(),
            "no single class".into(),
            "⚠",
            BoxStyle::Dashed,
        ),
        IntegratedState::Indeterminate => (
            "No call".into(),
            "indeterminate".into(),
            "○",
            BoxStyle::DashedGrey,
        ),
        IntegratedState::InsufficientData => (
            "No call".into(),
            "insufficient data".into(),
            "○",
            BoxStyle::DashedGrey,
        ),
    };
    Milestone {
        time: minutes_label(f64::from(stage.timepoint.minutes())),
        call,
        detail,
        icon: icon.into(),
        style,
        current: stage.current,
    }
}

fn stage_summary(stages: &[Stage], milestones: &[Milestone]) -> String {
    stages
        .iter()
        .zip(milestones)
        .map(|(s, m)| format!("{}: {} ({})", s.timepoint.label(), m.call, m.detail))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Top-class score of every classifier over time, headed by the integrated call at each time
/// point (page 1).
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn overview(
    current: &Snapshot,
    stages: &[Stage],
    axis: &TimeAxis,
    counted: &[ClassifierId],
) -> Chart {
    let series = counted
        .iter()
        .filter_map(|id| {
            let c = current.classifiers.get(id)?;
            if c.series.is_empty() {
                return None;
            }
            let (color, dash, code) = style(*id);
            let points: Vec<[f64; 2]> = c
                .series
                .iter()
                .filter_map(|p| {
                    p.top
                        .first()
                        .map(|t| [axis.map(minutes_since(current.t0, p.time)), t.pct])
                })
                .collect();
            Some(Series {
                name: format!("{code} {}", id.display_name()),
                color: color.into(),
                dash: dash.into(),
                segments: vec![downsample(&points, MAX_POINTS)],
            })
        })
        .collect();
    let milestones: Vec<Milestone> = stages.iter().map(integrated_milestone).collect();
    let mut markers = Vec::new();
    for (i, stage) in stages.iter().enumerate() {
        let x = axis.map(f64::from(stage.timepoint.minutes()));
        for &id in counted {
            let Some(d) = stage.proposal.classifiers.get(&id) else {
                continue;
            };
            let Some(score) = d.top_pct else { continue };
            let (color, _, code) = style(id);
            markers.push(Marker {
                stage: i,
                x,
                y: score,
                color: color.into(),
                lines: vec![format!(
                    "{code} {score:.0} {}{}{}",
                    tier_word(d.tier),
                    if d.stable { " ✔" } else { "" },
                    if d.gate.passed { "" } else { " · below gate" }
                )],
                strong: stage.proposal.integrated.supporting.contains(&id),
            });
        }
    }
    Chart {
        title: "Timeline of the methylation call".into(),
        alt: format!(
            "Timeline of the top-class score (0 to 100) of each classifier from sequencing start to {}. Integrated call at each time point: {}.",
            current.timepoint.label(),
            stage_summary(stages, &milestones)
        ),
        y_max: 100.0,
        y_label: "Top-class score".into(),
        x_ticks: axis.ticks(),
        y_ticks: pct_ticks(),
        thresholds: Vec::new(),
        series,
        milestones,
        markers,
        key: "Labels: classifier, score, tier, ✔ stable, and below gate when the classifier has too few CpG sites. Ringed points support the call.".into(),
    }
}

/// The heading over one time point of a classifier's timeline.
fn classifier_milestone(
    d: &ClassifierDecision,
    call: String,
    time: String,
    current: bool,
) -> Milestone {
    let ok = reportable(d);
    let state = if ok {
        "reportable"
    } else if !d.gate.passed {
        "below data gate"
    } else if d.stable {
        "stable"
    } else {
        "not yet stable"
    };
    let icon = if ok {
        "✔"
    } else if d.tier == Some(Tier::High) {
        "◐"
    } else {
        "○"
    };
    Milestone {
        time,
        call,
        detail: format!("{} · {state}", tier_word(d.tier)),
        icon: icon.into(),
        style: if ok {
            BoxStyle::Solid
        } else {
            BoxStyle::DashedGrey
        },
        current,
    }
}

/// Label of a classifier's point: score and tier, CpG sites, stable updates.
fn classifier_stats(d: &ClassifierDecision, score: f64) -> Vec<String> {
    vec![
        format!("{score:.1} {}", tier_word(d.tier)),
        d.gate
            .number_probes
            .map_or_else(|| "CpG n/a".into(), |n| format!("{} CpG", thousands(n))),
        format!(
            "{} update{}{}",
            d.stable_updates,
            if d.stable_updates == 1 { "" } else { "s" },
            if d.stable { " ✔" } else { "" }
        ),
    ]
}

/// Five ticks from 0 to `y_max` labelled as counts.
fn count_ticks(y_max: f64) -> Vec<Tick> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "tick values are non-negative CpG counts"
    )]
    (0..=4)
        .map(|i| {
            let v = y_max * f64::from(i) / 4.0;
            Tick {
                value: v,
                label: thousands(v.round() as u64),
            }
        })
        .collect()
}

/// A heading for a time point with nothing to report yet.
fn waiting(current: bool) -> Milestone {
    Milestone {
        time: String::new(),
        call: "No call".into(),
        detail: "no update yet".into(),
        icon: "○".into(),
        style: BoxStyle::DashedGrey,
        current,
    }
}

/// The heading over one time point of the CpG timeline: how many classifiers passed their gate.
fn gate_milestone(stage: &Stage, decisions: &[(ClassifierId, &ClassifierDecision)]) -> Milestone {
    let with_result = decisions
        .iter()
        .filter(|(_, d)| d.top_class.is_some())
        .count();
    let passed = decisions
        .iter()
        .filter(|(_, d)| d.top_class.is_some() && d.gate.passed)
        .count();
    Milestone {
        time: minutes_label(f64::from(stage.timepoint.minutes())),
        call: format!("{passed} of {} past the gate", decisions.len()),
        detail: format!("{with_result} with a result"),
        icon: if passed > 0 { "✔" } else { "○" }.into(),
        style: if passed > 0 {
            BoxStyle::Solid
        } else {
            BoxStyle::DashedGrey
        },
        current: stage.current,
    }
}

impl Chart {
    /// Shows the reviewed result at the report's own time point when the review overrode the
    /// proposal, so the timeline never names a class the report does not.
    ///
    /// Implements: SRS-REV-003
    #[must_use]
    pub fn reviewed(mut self, review: &Reviewed) -> Self {
        if review.reason.is_none() {
            return self;
        }
        if let Some(m) = self.milestones.iter_mut().find(|m| m.current) {
            match review.reported {
                Confidence::NoCall => {
                    m.call = "No call".into();
                    m.detail = "set on review".into();
                    m.icon = "○".into();
                    m.style = BoxStyle::DashedGrey;
                }
                Confidence::Caution => {
                    m.detail = "interpret with caution · set on review".into();
                    m.icon = "◐".into();
                }
                Confidence::High => {
                    m.detail = "high confidence · set on review".into();
                    m.icon = "✔".into();
                }
            }
        }
        self.alt = format!(
            "{} At this report's time point the reviewer reported {}.",
            self.alt,
            review.reported.label().to_lowercase()
        );
        self
    }
}

/// One classifier's timeline: score over time of the classes in its latest top three, its tier
/// thresholds, and at each time point its top-ranking class with score, tier and CpG sites.
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn classifier_timeline(
    id: ClassifierId,
    current: &Snapshot,
    stages: &[Stage],
    axis: &TimeAxis,
    thresholds: (f64, f64),
    display: impl Fn(&str) -> String,
) -> Chart {
    let empty = ClassifierSnapshot::empty(crate::model::snapshot::ClassifierStatus::Missing);
    let snap = current.classifiers.get(&id).unwrap_or(&empty);
    let latest: Vec<String> = snap
        .series
        .last()
        .map(|p| p.top.iter().take(3).map(|c| c.label.clone()).collect())
        .unwrap_or_default();
    let series: Vec<Series> = latest
        .iter()
        .zip(CLASS_STYLES)
        .map(|(label, (color, dash))| {
            let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
            let mut run: Vec<[f64; 2]> = Vec::new();
            for p in &snap.series {
                match p.top.iter().find(|c| &c.label == label) {
                    Some(c) => run.push([axis.map(minutes_since(current.t0, p.time)), c.pct]),
                    None if !run.is_empty() => segments.push(std::mem::take(&mut run)),
                    None => {}
                }
            }
            if !run.is_empty() {
                segments.push(run);
            }
            Series {
                name: display(label),
                color: color.into(),
                dash: dash.into(),
                segments: segments.iter().map(|s| downsample(s, MAX_POINTS)).collect(),
            }
        })
        .collect();
    // A marker takes the colour of its class's line, so the call can be followed along it.
    let class_color = |label: &str| {
        latest
            .iter()
            .position(|l| l == label)
            .and_then(|i| CLASS_STYLES.get(i))
            .map_or("#888888", |(c, _)| *c)
    };
    let mut milestones = Vec::new();
    let mut markers = Vec::new();
    for (i, stage) in stages.iter().enumerate() {
        let d = stage.proposal.classifiers.get(&id);
        let time = minutes_label(f64::from(stage.timepoint.minutes()));
        let Some((d, top, score)) = d.and_then(|d| Some((d, d.top_class.as_deref()?, d.top_pct?)))
        else {
            milestones.push(Milestone {
                time,
                call: "No result".into(),
                ..waiting(stage.current)
            });
            continue;
        };
        let ok = reportable(d);
        milestones.push(classifier_milestone(d, display(top), time, stage.current));
        markers.push(Marker {
            stage: i,
            x: axis.map(f64::from(stage.timepoint.minutes())),
            y: score,
            color: class_color(top).into(),
            lines: classifier_stats(d, score),
            strong: ok,
        });
    }
    Chart {
        title: format!("{}: timeline of the top classes", id.display_name()),
        alt: format!(
            "Timeline of the {} scores of {} with dashed lines at the high ({:.0}) and medium ({:.0}) thresholds. Top class at each time point: {}.",
            id.display_name(),
            if series.is_empty() {
                "no class".to_owned()
            } else {
                series
                    .iter()
                    .map(|s| s.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            thresholds.0,
            thresholds.1,
            stage_summary(stages, &milestones)
        ),
        y_max: 100.0,
        y_label: "Score".into(),
        x_ticks: axis.ticks(),
        y_ticks: pct_ticks(),
        thresholds: vec![
            Threshold {
                value: thresholds.0,
                label: format!("high {:.0}", thresholds.0),
            },
            Threshold {
                value: thresholds.1,
                label: format!("medium {:.0}", thresholds.1),
            },
        ],
        series,
        milestones,
        markers,
        key: "Points: top class at each time point, in the colour of its line, with score, tier, CpG sites and stable updates; ringed points are reportable (high, stable, past the data gate).".into(),
    }
}

/// CpG sites used over time per classifier, with each data gate, headed by how many
/// classifiers passed their gate at each time point (section 2, beside the overview).
///
/// Implements: SRS-RPT-006
#[must_use]
pub fn data_depth(current: &Snapshot, stages: &[Stage], axis: &TimeAxis, rules: &Rules) -> Chart {
    let mut series = Vec::new();
    let mut gates: std::collections::BTreeMap<u64, Vec<&str>> = std::collections::BTreeMap::new();
    let mut y_max: f64 = 0.0;
    let counted = rules.profile.counted();
    for &id in counted {
        let Some(c) = current.classifiers.get(&id) else {
            continue;
        };
        #[expect(clippy::cast_precision_loss, reason = "CpG counts fit in f64")]
        let points: Vec<[f64; 2]> = c
            .series
            .iter()
            .filter_map(|p| {
                p.number_probes
                    .map(|n| [axis.map(minutes_since(current.t0, p.time)), n as f64])
            })
            .collect();
        if points.is_empty() {
            continue;
        }
        let gate = rules.for_classifier(id).map_or(0, |r| r.min_probes);
        if gate > 0 {
            gates.entry(gate).or_default().push(style(id).2);
        }
        y_max = points.iter().map(|p| p[1]).fold(y_max, f64::max);
        let (color, dash, code) = style(id);
        series.push(Series {
            name: format!("{code} {}", id.display_name()),
            color: color.into(),
            dash: dash.into(),
            segments: vec![downsample(&points, MAX_POINTS)],
        });
    }
    #[expect(clippy::cast_precision_loss, reason = "CpG counts fit in f64")]
    // One line per distinct data gate; when the gates differ, each names its classifiers.
    let thresholds: Vec<Threshold> = gates
        .iter()
        .map(|(g, codes)| Threshold {
            value: *g as f64,
            label: if gates.len() == 1 {
                format!("gate {}", thousands(*g))
            } else {
                format!("gate {} {}", thousands(*g), codes.join(" "))
            },
        })
        .collect();
    y_max = thresholds.iter().map(|t| t.value).fold(y_max, f64::max);
    let y_max = nice_ceiling(y_max);
    let mut milestones = Vec::new();
    let mut markers = Vec::new();
    for (i, stage) in stages.iter().enumerate() {
        let decisions: Vec<(ClassifierId, &ClassifierDecision)> = counted
            .iter()
            .filter_map(|id| stage.proposal.classifiers.get(id).map(|d| (*id, d)))
            .collect();
        milestones.push(gate_milestone(stage, &decisions));
        for (id, d) in decisions {
            let Some(n) = d.gate.number_probes else {
                continue;
            };
            let (color, _, code) = style(id);
            #[expect(clippy::cast_precision_loss, reason = "CpG counts fit in f64")]
            markers.push(Marker {
                stage: i,
                x: axis.map(f64::from(stage.timepoint.minutes())),
                y: n as f64,
                color: color.into(),
                lines: vec![format!("{code} {}", thousands(n))],
                strong: d.gate.passed,
            });
        }
    }
    let y_ticks = count_ticks(y_max);
    let alt = format!(
        "Timeline of the number of CpG sites each classifier used, with the data gate as a dashed line. Classifiers past their data gate at each time point: {}.",
        stage_summary(stages, &milestones)
    );
    Chart {
        title: "Timeline of CpG sites used".into(),
        alt,
        y_max,
        y_label: "CpG sites".into(),
        x_ticks: axis.ticks(),
        y_ticks,
        thresholds,
        series,
        milestones,
        markers,
        key: "Labels: classifier and CpG sites. Ringed points are past their data gate.".into(),
    }
}

/// The smallest of 1, 2, 2.5 or 5 times a power of ten at or above `v` (at least 10).
fn nice_ceiling(v: f64) -> f64 {
    let v = v.max(10.0);
    let mag = 10f64.powf(v.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * mag)
        .find(|c| *c >= v)
        .unwrap_or(10.0 * mag)
}

/// `41208` → `41,208`.
#[must_use]
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{TimeAxis, downsample, minutes_label, nice_ceiling, thousands};

    /// Verifies: SRS-RPT-006
    #[test]
    fn downsampling_keeps_ends_and_caps_points() {
        let points: Vec<[f64; 2]> = (0..1000).map(|i| [f64::from(i), 0.0]).collect();
        let out = downsample(&points, 200);
        assert_eq!(out.len(), 200);
        assert!(out[0][0].abs() < f64::EPSILON);
        assert!((out[199][0] - 999.0).abs() < f64::EPSILON);
        assert!(out.windows(2).all(|w| w[0][0] < w[1][0]));
        assert_eq!(downsample(&points[..10], 200).len(), 10);
    }

    /// Verifies: SRS-RPT-006
    #[test]
    fn stages_get_equal_width_on_the_time_axis() {
        let axis = TimeAxis::new(&[30, 60, 120, 1440]);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(axis.map(0.0), 0.0));
        assert!(close(axis.map(15.0), 0.0625));
        assert!(close(axis.map(30.0), 0.125));
        assert!(close(axis.map(45.0), 0.25));
        assert!(close(axis.map(120.0), 0.625));
        assert!(close(axis.map(780.0), 0.75));
        assert!(close(axis.map(1440.0), 0.875));
        assert!(close(axis.map(2000.0), 0.875));
        assert_eq!(
            axis.ticks()
                .iter()
                .map(|t| t.label.as_str())
                .collect::<Vec<_>>(),
            ["T0", "T0+30m", "T0+1h", "T0+2h", "T0+24h"]
        );
        assert_eq!(minutes_label(90.0), "1h30m");
        assert!((nice_ceiling(41_208.0) - 50_000.0).abs() < 1e-9);
        assert_eq!(thousands(41_208), "41,208");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000_000), "1,000,000");
    }
}
