// SPDX-License-Identifier: AGPL-3.0-or-later
//! The validation report model (`batman.validation/1`), typeset by `templates/validation.typ`.
//! All values are display-ready strings, as in the clinical report model.

use serde::Serialize;

use crate::ingest::fsutil::sha256_hex;
use crate::model::ClassifierId;
use crate::model::jurisdiction::format_date_time;
use crate::model::lab::Lab;
use crate::model::provenance::InputFile;
use crate::model::rules::{Loaded, Rules};
use crate::report::{Environment, FileRow, LabBlock, Style, lab_block, page_style};
use crate::validate::metrics::{Outcome, Rate};
use crate::validate::sweep::Sweep;
use crate::validate::{Evaluation, SweepPoint, Validation, families};

/// Schema tag.
pub const SCHEMA: &str = "batman.validation/1";

/// Most case rows printed (wrong, type-wrong and discordant proposals).
const MAX_CASES: usize = 200;
/// Most sweep points printed.
const MAX_SWEEP_ROWS: usize = 20;

/// One point of the metrics chart (percentages, or `None` without a denominator).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartPoint {
    /// Time point, e.g. `2h`.
    pub label: String,
    /// Call rate, %.
    pub calls: Option<f64>,
    /// Family accuracy of calls, %.
    pub accuracy: Option<f64>,
    /// Wrong-family calls, % of runs.
    pub wrong: Option<f64>,
}

/// A table: header and rows of cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    /// Column headings.
    pub header: Vec<String>,
    /// Rows.
    pub rows: Vec<Vec<String>>,
}

/// The sweep's part of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SweepBlock {
    /// What was swept and how many points.
    pub summary: Vec<[String; 2]>,
    /// What the table shows.
    pub caption: String,
    /// The best grid points.
    pub table: Table,
}

/// The validation report model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationModel {
    /// Schema tag.
    pub schema: &'static str,
    /// `VAL-` and 12 hex digits of the inputs' hashes.
    pub id: String,
    /// Title.
    pub title: String,
    /// When it was made, in the laboratory's format.
    pub generated: String,
    /// Page style.
    pub style: Style,
    /// Laboratory.
    pub lab: LabBlock,
    /// Key facts.
    pub summary: Vec<[String; 2]>,
    /// Notes for the reader (draft rules, small cohort, excluded runs).
    pub notes: Vec<String>,
    /// Integrated metrics per time point.
    pub metrics: Table,
    /// More integrated metrics per time point.
    pub metrics_more: Table,
    /// Chart data.
    pub chart: Vec<ChartPoint>,
    /// Chart description for screen readers.
    pub chart_alt: String,
    /// Per classifier.
    pub classifiers: Table,
    /// Time to call.
    pub time_to_call: Table,
    /// Outcome by known family at the last time point.
    pub by_family: Table,
    /// Wrong, type-wrong and discordant proposals.
    pub cases: Table,
    /// Whether `cases` was cut at its limit.
    pub cases_cut: bool,
    /// MGMT against the reference method.
    pub mgmt: Option<Table>,
    /// MGMT summary line.
    pub mgmt_line: String,
    /// Acceptance criteria.
    pub acceptance: Vec<String>,
    /// The rules file as given against the criteria.
    pub baseline_acceptance: String,
    /// Sweep.
    pub sweep: Option<SweepBlock>,
    /// Runs left out, with the reason.
    pub excluded: Table,
    /// Every run's outcome by time point.
    pub runs: Table,
    /// Definitions of the metrics.
    pub method: Vec<String>,
    /// Input files.
    pub inputs: Vec<FileRow>,
    /// Software.
    pub software: Vec<[String; 2]>,
    /// Sign-off roles.
    pub signoff: Vec<String>,
}

/// Inputs of [`build`].
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// The results.
    pub validation: &'a Validation,
    /// `cohort.csv` as read.
    pub cohort: &'a InputFile,
    /// The rules file.
    pub rules: &'a Loaded<Rules>,
    /// `labels.csv` as read.
    pub labels: &'a InputFile,
    /// The panel BED as read.
    pub panel_bed: &'a InputFile,
    /// `sweep.toml`, if given.
    pub sweep: Option<(&'a Sweep, &'a InputFile)>,
    /// The laboratory.
    pub lab: &'a Lab,
    /// Fonts, logo and template hash.
    pub environment: &'a Environment,
    /// When it was made.
    pub now: jiff::Timestamp,
}

fn short_pct(r: &Rate) -> String {
    r.pct
        .map_or_else(|| "—".to_owned(), |p| format!("{p:.0} %"))
}

fn minutes(m: Option<f64>) -> String {
    m.map_or_else(
        || "—".to_owned(),
        |m| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "minutes after T0, rounded"
            )]
            let m = m.round().max(0.0) as u64;
            format!("{} h {:02} min", m / 60, m % 60)
        },
    )
}

/// The report ID: the hashes of every input, the time points and the batman version.
fn report_id(i: &Inputs<'_>) -> String {
    let tps: Vec<String> = i
        .validation
        .timepoints
        .iter()
        .map(ToString::to_string)
        .collect();
    let key = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}",
        i.cohort.sha256,
        i.rules.source.sha256,
        i.labels.sha256,
        i.panel_bed.sha256,
        i.sweep.map(|(_, f)| f.sha256.as_str()).unwrap_or_default(),
        tps.join(","),
        env!("CARGO_PKG_VERSION"),
    );
    format!(
        "VAL-{}",
        sha256_hex(key.as_bytes())[..12].to_ascii_uppercase()
    )
}

fn metrics_tables(e: &Evaluation) -> (Table, Table) {
    let main = Table {
        header: [
            "Time point",
            "Runs",
            "Calls",
            "Right family (of calls)",
            "Wrong family (of runs)",
        ]
        .map(str::to_owned)
        .to_vec(),
        rows: e
            .metrics
            .iter()
            .map(|m| {
                vec![
                    m.timepoint.to_string(),
                    m.runs.to_string(),
                    m.calls.display(),
                    m.family_accuracy.display(),
                    m.wrong.display(),
                ]
            })
            .collect(),
    };
    let more = Table {
        header: [
            "Time point",
            "Right type (of comparable calls)",
            "Concordant (high confidence)",
            "Concordant, right family",
            "Discordant",
            "Indeterminate",
            "Insufficient data",
        ]
        .map(str::to_owned)
        .to_vec(),
        rows: e
            .metrics
            .iter()
            .map(|m| {
                vec![
                    m.timepoint.to_string(),
                    m.type_accuracy.display(),
                    m.concordant.display(),
                    m.concordant_accuracy.display(),
                    m.discordant.display(),
                    m.no_call.display(),
                    m.insufficient.display(),
                ]
            })
            .collect(),
    };
    (main, more)
}

/// One row of the sweep table; `most_wrong` is the point's highest wrong-call rate, %.
fn sweep_row(p: &SweepPoint, most_wrong: f64) -> Vec<String> {
    let mut row = vec![p.index.to_string()];
    row.extend(p.values.iter().map(|v| format!("{v}")));
    let e = p.evaluation.as_ref();
    row.push(e.map_or_else(String::new, |e| {
        e.metrics
            .iter()
            .map(|m| format!("{} {}", m.timepoint, short_pct(&m.calls)))
            .collect::<Vec<_>>()
            .join(" · ")
    }));
    row.push(format!("{most_wrong:.1} %"));
    row.push(e.map_or_else(String::new, |e| {
        e.metrics
            .iter()
            .filter_map(|m| m.family_accuracy.pct)
            .reduce(f64::min)
            .map_or_else(|| "—".to_owned(), |v| format!("{v:.1} %"))
    }));
    row.push(
        e.and_then(|e| e.mgmt.as_ref())
            .map_or_else(|| "—".to_owned(), |m| m.agreement.display()),
    );
    row.push(if p.meets() { "yes" } else { "no" }.to_owned());
    row
}

fn sweep_block(sweep: &Sweep, points: &[SweepPoint], tps: usize) -> SweepBlock {
    let valid: Vec<&SweepPoint> = points.iter().filter(|p| p.evaluation.is_some()).collect();
    let meeting: Vec<&SweepPoint> = valid.iter().copied().filter(|p| p.meets()).collect();
    let pool = if meeting.is_empty() { &valid } else { &meeting };
    let mean_calls = |p: &SweepPoint| -> f64 {
        p.evaluation.as_ref().map_or(0.0, |e| {
            #[expect(clippy::cast_precision_loss, reason = "a few time points")]
            let n = tps.max(1) as f64;
            e.metrics
                .iter()
                .map(|m| m.calls.pct.unwrap_or(0.0))
                .sum::<f64>()
                / n
        })
    };
    let max_wrong = |p: &SweepPoint| -> f64 {
        p.evaluation.as_ref().map_or(0.0, |e| {
            e.metrics
                .iter()
                .map(|m| m.wrong.pct.unwrap_or(0.0))
                .fold(0.0, f64::max)
        })
    };
    let mut ranked: Vec<&SweepPoint> = pool.clone();
    ranked.sort_by(|a, b| {
        mean_calls(b)
            .total_cmp(&mean_calls(a))
            .then_with(|| max_wrong(a).total_cmp(&max_wrong(b)))
            .then_with(|| a.index.cmp(&b.index))
    });
    let mut header = vec!["Point".to_owned()];
    // Zero-width spaces let long keys break after each dot.
    header.extend(sweep.params.iter().map(|p| p.key.replace('.', ".\u{200B}")));
    header.extend(
        [
            "Calls by time point",
            "Most wrong",
            "Least right family",
            "MGMT agreement",
            "Meets",
        ]
        .map(str::to_owned),
    );
    let rows = ranked
        .iter()
        .take(MAX_SWEEP_ROWS)
        .map(|p| sweep_row(p, max_wrong(p)))
        .collect();
    let invalid = points.len() - valid.len();
    SweepBlock {
        summary: vec![
            [
                "Swept".to_owned(),
                sweep
                    .params
                    .iter()
                    .map(|p| {
                        let v: Vec<String> = p.values.iter().map(|x| format!("{x}")).collect();
                        format!("{} ∈ {{{}}}", p.key, v.join(", "))
                    })
                    .collect::<Vec<_>>()
                    .join("; "),
            ],
            [
                "Grid points".to_owned(),
                format!(
                    "{} evaluated, {invalid} invalid (rejected by the rules checks), {} meet every criterion",
                    points.len(),
                    meeting.len()
                ),
            ],
        ],
        caption: format!(
            "{} grid points{}, by mean call rate over the time points, then the highest wrong-call rate. Every value not swept is as in the rules file. The full grid is in sweep.csv.",
            if meeting.is_empty() {
                "No point meets every criterion; the best valid"
            } else {
                "The best of the points that meet every criterion"
            },
            if ranked.len() > MAX_SWEEP_ROWS {
                format!(" (top {MAX_SWEEP_ROWS} of {})", ranked.len())
            } else {
                String::new()
            }
        ),
        table: Table { header, rows },
    }
}

/// Builds the validation report model.
///
/// Implements: SRS-VAL-005
#[must_use]
#[expect(clippy::too_many_lines, reason = "one model, field by field")]
#[expect(
    clippy::many_single_char_names,
    reason = "short names for the inputs, results and rules"
)]
pub fn build(i: &Inputs<'_>) -> ValidationModel {
    let v = i.validation;
    let e = &v.baseline;
    let tz = i.lab.zone().unwrap_or(jiff::tz::TimeZone::UTC);
    let included = v.runs.iter().filter(|r| r.excluded.is_none()).count();
    let excluded_n = v.runs.len() - included;
    let r = &i.rules.value;
    let tp_list: Vec<String> = v.timepoints.iter().map(ToString::to_string).collect();

    let mut notes = Vec::new();
    if !r.is_approved() {
        notes.push(format!(
            "Rules {} are not approved: these are candidate values under validation.",
            r.version
        ));
    }
    if included < 30 {
        notes.push(format!(
            "{included} runs: the 95 % intervals are wide; a rate of 0/{included} is compatible with up to {:.0} %.",
            Rate::new(0, u32::try_from(included).unwrap_or(u32::MAX))
                .high
                .unwrap_or(100.0)
        ));
    }
    if excluded_n > 0 {
        notes.push(format!(
            "{excluded_n} run{} left out (section 6); they are not counted.",
            if excluded_n == 1 { " was" } else { "s were" }
        ));
    }

    let (metrics, metrics_more) = metrics_tables(e);
    let chart: Vec<ChartPoint> = e
        .metrics
        .iter()
        .map(|m| ChartPoint {
            label: m.timepoint.to_string(),
            calls: m.calls.pct,
            accuracy: m.family_accuracy.pct,
            wrong: m.wrong.pct,
        })
        .collect();
    let chart_alt = format!(
        "Line chart over the time points {}: call rate {}; right family of calls {}; wrong-family calls {}.",
        tp_list.join(", "),
        e.metrics
            .iter()
            .map(|m| short_pct(&m.calls))
            .collect::<Vec<_>>()
            .join(", "),
        e.metrics
            .iter()
            .map(|m| short_pct(&m.family_accuracy))
            .collect::<Vec<_>>()
            .join(", "),
        e.metrics
            .iter()
            .map(|m| short_pct(&m.wrong))
            .collect::<Vec<_>>()
            .join(", "),
    );

    let classifiers = Table {
        header: [
            "Classifier",
            "Time point",
            "Passed data gate",
            "Reportable",
            "Right family (of reportable)",
        ]
        .map(str::to_owned)
        .to_vec(),
        rows: ClassifierId::KNOWN
            .iter()
            .flat_map(|id| {
                e.classifiers
                    .iter()
                    .filter(move |c| c.classifier == *id)
                    .map(|c| {
                        vec![
                            c.classifier.display_name().to_owned(),
                            c.timepoint.to_string(),
                            c.passed_gate.display(),
                            c.reportable.display(),
                            c.accuracy.display(),
                        ]
                    })
            })
            .collect(),
    };
    let time_to_call = Table {
        header: ["", "Reached", "Median after T0", "Range"]
            .map(str::to_owned)
            .to_vec(),
        rows: e
            .time_to_call
            .iter()
            .map(|t| {
                vec![
                    t.what.clone(),
                    format!("{}/{}", t.called, t.runs),
                    minutes(t.median_min),
                    match (t.min_min, t.max_min) {
                        (Some(a), Some(b)) => {
                            format!("{} – {}", minutes(Some(a)), minutes(Some(b)))
                        }
                        _ => "—".to_owned(),
                    },
                ]
            })
            .collect(),
    };

    // Outcome by known family at the last time point.
    let last = v.timepoints.len().saturating_sub(1);
    let outcomes = [
        Outcome::Correct,
        Outcome::TypeWrong,
        Outcome::Wrong,
        Outcome::Discordant,
        Outcome::NoCall,
        Outcome::InsufficientData,
    ];
    let mut header = vec!["Known family".to_owned(), "Runs".to_owned()];
    header.extend(outcomes.iter().map(|o| o.label().to_owned()));
    let by_family = Table {
        header,
        rows: families(v)
            .into_iter()
            .map(|(family, n)| {
                let mut row = vec![family.clone(), n.to_string()];
                for o in outcomes {
                    let k = v
                        .runs
                        .iter()
                        .filter(|r| r.truth.family == family)
                        .filter_map(|r| r.points.get(last))
                        .filter(|p| p.scored.outcome == o)
                        .count();
                    row.push(k.to_string());
                }
                row
            })
            .collect(),
    };

    let mut case_rows = Vec::new();
    for run in &v.runs {
        for p in &run.points {
            if matches!(
                p.scored.outcome,
                Outcome::Wrong | Outcome::TypeWrong | Outcome::Discordant
            ) {
                let known = match &run.truth.cns5_type {
                    Some(t) => format!("{t} ({})", run.truth.family),
                    None => run.truth.family.clone(),
                };
                let call = match (&p.family, &p.cns5_type) {
                    (Some(f), Some(t)) => format!("{t} ({f})"),
                    (Some(f), None) => f.clone(),
                    _ => "—".to_owned(),
                };
                let by: Vec<&str> = p.supporting.iter().map(|c| c.display_name()).collect();
                case_rows.push(vec![
                    run.run_id.clone(),
                    p.timepoint.to_string(),
                    known,
                    call,
                    if by.is_empty() {
                        "—".to_owned()
                    } else {
                        by.join(", ")
                    },
                    p.scored.outcome.label().to_owned(),
                ]);
            }
        }
    }
    let cases_cut = case_rows.len() > MAX_CASES;
    case_rows.truncate(MAX_CASES);
    let cases = Table {
        header: [
            "Run",
            "Time point",
            "Known",
            "Proposed",
            "Supporting",
            "Outcome",
        ]
        .map(str::to_owned)
        .to_vec(),
        rows: case_rows,
    };

    let (mgmt, mgmt_line) = match &e.mgmt {
        None => (
            None,
            "The cohort gives no MGMT reference status (column mgmt), so MGMT is not measured."
                .to_owned(),
        ),
        Some(m) => {
            let statuses = [
                "Methylated",
                "Unmethylated",
                "Borderline",
                "Not assessable",
                "No result",
            ];
            let mut header = vec!["Reference method".to_owned()];
            header.extend(statuses.iter().map(|s| format!("batman: {s}")));
            let rows = [
                crate::validate::cohort::MgmtReference::Methylated,
                crate::validate::cohort::MgmtReference::Unmethylated,
            ]
            .iter()
            .map(|reference| {
                let mut row = vec![reference.label().to_owned()];
                row.extend(statuses.iter().map(|s| {
                    m.table
                        .get(&(*reference, (*s).to_owned()))
                        .copied()
                        .unwrap_or(0)
                        .to_string()
                }));
                row
            })
            .collect();
            (
                Some(Table { header, rows }),
                format!(
                    "At {} ({} runs with a reference): agreement {} of methylated and unmethylated calls; borderline {}; not assessed {}.",
                    v.timepoints
                        .last()
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                    m.runs,
                    m.agreement.display(),
                    m.borderline.display(),
                    m.not_assessed.display()
                ),
            )
        }
    };

    let (acceptance, baseline_acceptance) = match i.sweep {
        None => (
            Vec::new(),
            "No acceptance criteria were given (sweep.toml [acceptance]).".to_owned(),
        ),
        Some((s, _)) if s.acceptance.is_empty() => (
            Vec::new(),
            "No acceptance criteria were given (sweep.toml [acceptance]).".to_owned(),
        ),
        Some((s, _)) => (
            s.acceptance.describe(),
            if e.failures.is_empty() {
                format!(
                    "The rules file as given ({}) meets every criterion.",
                    r.version
                )
            } else {
                format!(
                    "The rules file as given ({}) does not meet: {}.",
                    r.version,
                    e.failures.join("; ")
                )
            },
        ),
    };
    let sweep = match (&v.sweep, i.sweep) {
        (Some(res), Some((s, _))) => Some(sweep_block(s, &res.points, v.timepoints.len())),
        _ => None,
    };

    let excluded = Table {
        header: ["Run", "Reason"].map(str::to_owned).to_vec(),
        rows: v
            .runs
            .iter()
            .filter_map(|r| {
                r.excluded
                    .as_ref()
                    .map(|why| vec![r.run_id.clone(), why.clone()])
            })
            .collect(),
    };
    let mut header = vec![
        "Run".to_owned(),
        "Sample".to_owned(),
        "Known family".to_owned(),
    ];
    header.extend(tp_list.iter().cloned());
    let runs = Table {
        header,
        rows: v
            .runs
            .iter()
            .filter(|r| r.excluded.is_none())
            .map(|r| {
                let mut row = vec![
                    r.run_id.clone(),
                    r.sample_id.clone().unwrap_or_default(),
                    r.truth.family.clone(),
                ];
                row.extend(r.points.iter().map(|p| p.scored.outcome.label().to_owned()));
                row
            })
            .collect(),
    };

    let mut inputs = vec![
        FileRow::new("cohort", i.cohort),
        FileRow::new("rules", &i.rules.source),
        FileRow::new("labels", i.labels),
        FileRow::new("panel BED", i.panel_bed),
    ];
    if let Some((_, f)) = i.sweep {
        inputs.push(FileRow::new("sweep", f));
    }

    let mut summary = vec![
        [
            "Cohort".to_owned(),
            format!(
                "{} runs: {included} included, {excluded_n} left out",
                v.runs.len()
            ),
        ],
        [
            "Known families".to_owned(),
            families(v)
                .iter()
                .map(|(f, n)| format!("{f} ({n})"))
                .collect::<Vec<_>>()
                .join("; "),
        ],
        ["Time points".to_owned(), tp_list.join(", ")],
        [
            "Rules".to_owned(),
            format!(
                "{} ({}), {}",
                r.version,
                &i.rules.source.sha256[..12],
                if r.is_approved() {
                    format!("approved by {}", r.approved_by)
                } else {
                    "not approved".to_owned()
                }
            ),
        ],
        ["Panel".to_owned(), r.expected_panel.clone()],
    ];
    if let Some(res) = &v.sweep {
        summary.push([
            "Threshold sweep".to_owned(),
            format!(
                "{} grid points, {} meet every criterion",
                res.points.len(),
                res.points.iter().filter(|p| p.meets()).count()
            ),
        ]);
    }

    let method = vec![
        "Each run is snapshotted at each time point exactly as for a report (as-of selection at T0 plus the time point) and decided with the rules file. A grid point of the sweep decides the same snapshots with its values.".to_owned(),
        format!(
            "Outcome of the integrated proposal against the known diagnosis: correct (right CNS5 family, and the right type where both name one); type wrong (right family, other type); WRONG (another family); discordant, indeterminate and insufficient data are no-call states. Families are compared as spelled in labels.csv, compared at the {} level by the rules.",
            match r.integrate.level {
                crate::model::rules::CompareLevel::Family => "family",
                crate::model::rules::CompareLevel::Type => "type",
            }
        ),
        "Call rate: calls of runs. Right family: right-family calls of calls. Wrong family: wrong-family calls of all runs, the rate of a wrong class reaching a report. Each rate is given as n/N (%; Wilson 95 % interval).".to_owned(),
        "A classifier is reportable when it contributes (result, data gate, mapped label) at the high tier and is stable. Its time to call is the first time its streak met the stability rule at the high tier, from the last time point's snapshot. The integrated time to call is the first time point with a call.".to_owned(),
        "MGMT is compared at the last time point; borderline, not assessable and missing results are reported separately and not counted as agreement or disagreement.".to_owned(),
    ];

    ValidationModel {
        schema: SCHEMA,
        id: report_id(i),
        title: "Validation report".to_owned(),
        generated: format_date_time(i.now, &tz, i.lab.date_style()),
        style: page_style(i.lab, i.environment),
        lab: lab_block(i.lab, i.environment),
        summary,
        notes,
        metrics,
        metrics_more,
        chart,
        chart_alt,
        classifiers,
        time_to_call,
        by_family,
        cases,
        cases_cut,
        mgmt,
        mgmt_line,
        acceptance,
        baseline_acceptance,
        sweep,
        excluded,
        runs,
        method,
        inputs,
        software: vec![
            ["batman".to_owned(), env!("CARGO_PKG_VERSION").to_owned()],
            [
                "Template set".to_owned(),
                crate::render::validation_template_sha256(),
            ],
        ],
        signoff: [
            "Prepared by (validation lead)",
            "Reviewed by (consultant neuropathologist)",
            "Approved by (laboratory director)",
        ]
        .map(str::to_owned)
        .to_vec(),
    }
}
