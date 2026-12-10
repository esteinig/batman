// SPDX-License-Identifier: AGPL-3.0-or-later
//! The final report's molecular findings (section 4), its integrated diagnosis and its
//! agreement with the provisional reports of the same specimen, formatted for the templates.

use std::fmt::Write as _;

use serde::Serialize;

use crate::audit::review::Reviewed;
use crate::decide::molecular::{
    CnvCall, CnvDecision, CoverageDecision, Direction, FOCAL_RESCUE_MULTIPLE, FusionCall,
    FusionDecision, MIN_MAPPABLE_FRACTION, MIN_TARGETS_FOR_OUTLIERS, MgmtDecision,
    MolecularDecision, OUTLIER_IQR, RobinCheck,
};
use crate::model::rules::{MgmtRules, Region};
use crate::model::snapshot::MolecularSnapshot;
use crate::report::charts::{Threshold, Tick, thousands};
use crate::report::headline::Headline;
use crate::report::status::ReportKind;

/// Section 3 of the final report.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MolecularBlock {
    /// One line per finding for page 1: `[finding, result]`.
    pub summary: Vec<[String; 2]>,
    /// MGMT.
    pub mgmt: MgmtBlock,
    /// Copy number.
    pub cnv: CnvBlock,
    /// Fusions.
    pub fusions: FusionBlock,
    /// Coverage.
    pub coverage: CoverageBlock,
    /// ROBIN version, exporter and assets.
    pub robin: Vec<[String; 2]>,
    /// Results not used, and why.
    pub excluded: Vec<String>,
}

/// MGMT promoter methylation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MgmtBlock {
    /// Status, e.g. `Methylated`, or why there is none.
    pub status: String,
    /// Detail rows.
    pub rows: Vec<[String; 2]>,
    /// Gauge, when there is a result.
    pub gauge: Option<Gauge>,
    /// The promoter CpG island CpG by CpG and strand by strand, when the rules set a region
    /// and ROBIN kept the pileup.
    pub lollipop: Option<Lollipop>,
}

/// One cytosine of the lollipop figure.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pop {
    /// Position of its CpG across the window, 0–1.
    pub x: f64,
    /// `+` (drawn above the axis) or `-` (below).
    pub strand: String,
    /// Methylated, 0–1: the stem length and the head's shade.
    pub value: f64,
    /// Fewer reads than `min_site_coverage`: drawn hollow.
    pub low: bool,
}

/// A numbered CpG of the figure.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mark {
    /// Position across the window, 0–1.
    pub x: f64,
    /// Position of its number, spread so that numbers do not overlap, 0–1.
    pub label_x: f64,
    /// Number.
    pub label: String,
}

/// Label positions for `xs` (0–1, any order): at least `gap` apart, each crowded group centred on
/// its own CpGs, and kept inside 0–1.
fn spread(xs: &[f64], gap: f64) -> Vec<f64> {
    // Clusters of labels, each centred on the mean of its CpGs and `gap` apart within the
    // cluster; neighbouring clusters merge while they overlap.
    struct Cluster {
        first: f64,
        len: usize,
        sum: f64,
    }
    let mut order: Vec<usize> = (0..xs.len()).collect();
    order.sort_by(|a, b| xs[*a].total_cmp(&xs[*b]));
    let mut clusters: Vec<Cluster> = Vec::new();
    for &i in &order {
        clusters.push(Cluster {
            first: xs[i],
            len: 1,
            sum: xs[i],
        });
        while let [.., prev, last] = clusters.as_slice() {
            #[expect(clippy::cast_precision_loss, reason = "a few labels")]
            let prev_end = prev.first + gap * prev.len as f64;
            if prev_end <= last.first {
                break;
            }
            let (len, sum) = (prev.len + last.len, prev.sum + last.sum);
            clusters.truncate(clusters.len() - 2);
            #[expect(clippy::cast_precision_loss, reason = "a few labels")]
            let first = sum / len as f64 - gap * (len - 1) as f64 / 2.0;
            clusters.push(Cluster { first, len, sum });
        }
    }
    let mut placed = vec![0.0; xs.len()];
    let mut sorted = order.iter();
    for c in &clusters {
        for (k, i) in sorted.by_ref().take(c.len).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few labels")]
            let x = c.first + gap * k as f64;
            placed[*i] = x.clamp(0.0, 1.0);
        }
    }
    placed
}

/// Lollipop figure of the MGMT promoter CpG island.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lollipop {
    /// The window, e.g. `chr10:129,466,536–129,467,536`.
    pub region: String,
    /// One per cytosine with reads.
    pub pops: Vec<Pop>,
    /// Axis ticks, 0–1.
    pub ticks: Vec<Tick>,
    /// Numbered CpGs.
    pub marks: Vec<Mark>,
    /// Per strand and half of the window.
    pub rows: Vec<[String; 3]>,
    /// The numbered CpGs: number, position, + strand, − strand.
    pub sites: Vec<[String; 4]>,
    /// How to read it.
    pub key: String,
    /// Text alternative.
    pub alt: String,
}

type Placed<'a> = (u64, &'a crate::ingest::robin::mgmt::MgmtSite);

/// Axis ticks every 200 bp to 2 kb, depending on the window.
fn ticks(region: &Region, x: impl Fn(u64) -> f64) -> Vec<Tick> {
    let step: u64 = match region.bp() {
        0..=1_500 => 200,
        1_501..=4_000 => 500,
        4_001..=10_000 => 1_000,
        _ => 2_000,
    };
    let first = region.start.div_ceil(step) * step;
    (first..=region.end)
        .step_by(usize::try_from(step).unwrap_or(usize::MAX))
        .map(|p| Tick {
            value: x(p),
            label: thousands(p),
        })
        .collect()
}

/// Per-strand means over the whole window and each half of it.
fn halves(region: &Region, cpgs: &[Placed<'_>], min: u32) -> Vec<[String; 3]> {
    let mid = region.start + region.bp() / 2;
    let mut rows = vec![[
        "Whole window".to_owned(),
        strand_mean(cpgs, '+', min),
        strand_mean(cpgs, '-', min),
    ]];
    for (a, b, name) in [
        (region.start, mid - 1, "Lower half"),
        (mid, region.end, "Upper half"),
    ] {
        let part: Vec<_> = cpgs
            .iter()
            .copied()
            .filter(|(c, _)| (a..=b).contains(c))
            .collect();
        rows.push([
            format!("{name} ({}–{})", thousands(a), thousands(b)),
            strand_mean(&part, '+', min),
            strand_mean(&part, '-', min),
        ]);
    }
    rows
}

/// One strand of one numbered CpG, e.g. `82.0 % (14 reads)`.
fn site_text(cpgs: &[Placed<'_>], cpg: u64, strand: char, min: u32) -> String {
    cpgs.iter()
        .find(|(c, s)| *c == cpg && s.strand == strand)
        .map_or_else(
            || "no reads".to_owned(),
            |(_, s)| {
                format!(
                    "{} ({} read{}{})",
                    pct(s.pct),
                    s.coverage,
                    if s.coverage == 1 { "" } else { "s" },
                    if s.coverage < min { ", too few" } else { "" }
                )
            },
        )
}

fn strand_mean(pops: &[Placed<'_>], strand: char, min: u32) -> String {
    let v: Vec<f64> = pops
        .iter()
        .filter(|(_, s)| s.strand == strand && s.coverage >= min)
        .map(|(_, s)| s.pct)
        .collect();
    if v.is_empty() {
        return "no CpG with enough reads".to_owned();
    }
    #[expect(clippy::cast_precision_loss, reason = "a few hundred CpGs")]
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    format!("{} mean over {} CpGs", pct(mean), v.len())
}

/// The lollipop figure of `m`'s pileup in `r.region`, if both are there.
///
/// Implements: SRS-RPT-012
fn lollipop(m: &MolecularSnapshot, r: &MgmtRules) -> Option<Lollipop> {
    let region = r.window()?;
    let pileup = m.mgmt.as_ref()?.pileup.as_ref()?;
    // Each cytosine at its CpG: the + strand C is the CpG's position, the − strand C one after.
    let cpgs: Vec<Placed<'_>> = pileup
        .rows
        .iter()
        .map(|s| (if s.strand == '-' { s.pos - 1 } else { s.pos }, s))
        .filter(|(c, _)| region.contains(*c))
        .collect();
    let span = (region.bp() - 1).max(1);
    #[expect(clippy::cast_precision_loss, reason = "positions within 20 kb")]
    let x = |pos: u64| (pos - region.start) as f64 / span as f64;
    let min = r.min_site_coverage;
    let pops = cpgs
        .iter()
        .map(|(c, s)| Pop {
            x: x(*c),
            strand: s.strand.to_string(),
            value: (s.pct / 100.0).clamp(0.0, 1.0),
            low: s.coverage < min,
        })
        .collect::<Vec<_>>();
    let ticks = ticks(&region, x);
    let mark_x: Vec<f64> = r.sites.iter().map(|p| x(*p)).collect();
    let marks = spread(&mark_x, 0.022)
        .into_iter()
        .zip(&mark_x)
        .enumerate()
        .map(|(i, (label_x, x))| Mark {
            x: *x,
            label_x,
            label: (i + 1).to_string(),
        })
        .collect();
    let rows = halves(&region, &cpgs, min);
    let sites: Vec<[String; 4]> = r
        .sites
        .iter()
        .enumerate()
        .map(|(i, p)| {
            [
                (i + 1).to_string(),
                thousands(*p),
                site_text(&cpgs, *p, '+', min),
                site_text(&cpgs, *p, '-', min),
            ]
        })
        .collect();
    let plus = cpgs.iter().filter(|(_, s)| s.strand == '+').count();
    let minus = cpgs.len() - plus;
    let region_text = format!(
        "{}:{}–{}",
        region.chrom,
        thousands(region.start),
        thousands(region.end)
    );
    Some(Lollipop {
        key: format!(
            "Each lollipop is one CpG: + strand above the axis, − strand below. Stem length and shade: % of reads methylated (5mC and 5hmC), 0–100 %. Hollow: fewer than {min} reads. Numbered: the CpGs set in [mgmt] sites. From ROBIN's pileup {}.",
            pileup
                .source
                .path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
        ),
        alt: format!(
            "Lollipop chart of the MGMT promoter window {region_text}: {plus} CpGs with reads on the + strand ({}) and {minus} on the − strand ({}).{}",
            rows[0][1],
            rows[0][2],
            sites.iter().fold(String::new(), |mut out, s| {
                let _ = write!(out, " CpG {} at {}: + {}, − {}.", s[0], s[1], s[2], s[3]);
                out
            })
        ),
        region: region_text,
        pops,
        ticks,
        marks,
        rows,
        sites,
    })
}

/// A 0–100 % bar with the cut-off, the grey zone and the value.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gauge {
    /// Value, 0–1.
    pub value: f64,
    /// Value text.
    pub label: String,
    /// Cut-off, 0–1.
    pub cutoff: f64,
    /// Grey zone from, 0–1.
    pub zone_from: f64,
    /// Grey zone to, 0–1.
    pub zone_to: f64,
    /// Ticks, 0–1.
    pub ticks: Vec<Tick>,
    /// Status written beside the marker.
    pub status: String,
    /// Key under the bar.
    pub key: String,
    /// Screen-reader description.
    pub alt: String,
}

/// Copy number.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CnvBlock {
    /// Events, e.g. `+7, −10`, or the reason there are none.
    pub events: String,
    /// Recognised combinations and focal changes.
    pub signatures: Vec<String>,
    /// ROBIN's summary card: genetic sex, bin width, variance, genes in gained and lost
    /// regions.
    pub summary: Vec<[String; 2]>,
    /// ROBIN's whole chromosome events: chromosome, state, mean CNV.
    pub whole: Vec<[String; 3]>,
    /// ROBIN's regional events: chromosome, region, start, end and length (Mb), mean CNV,
    /// state, panel genes.
    pub regions: Vec<[String; 8]>,
    /// ROBIN's arm events: chromosome, arm, state, mean CNV, proportion affected.
    pub arms: Vec<[String; 5]>,
    /// Genes of the panel BED with a high-level gain or deep loss: gene, position, value, call.
    pub genes: Vec<[String; 4]>,
    /// What the gene table lists.
    pub genes_note: String,
    /// ROBIN's note under the tables.
    pub note: String,
    /// Detail rows.
    pub rows: Vec<[String; 2]>,
    /// Arm chart, when there is a result.
    pub chart: Option<CnvChart>,
    /// Visual review statement.
    pub review: String,
}

/// Arm medians as bars around 0, with the gain and loss thresholds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CnvChart {
    /// One bar per arm, in genome order.
    pub bars: Vec<CnvBar>,
    /// Chromosome labels under their arms.
    pub chromosomes: Vec<ChromosomeLabel>,
    /// Axis runs from `-y_max` to `y_max`.
    pub y_max: f64,
    /// Y ticks.
    pub y_ticks: Vec<Tick>,
    /// Gain and loss lines.
    pub thresholds: Vec<Threshold>,
    /// Screen-reader description.
    pub alt: String,
}

/// One arm.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CnvBar {
    /// e.g. `7p`.
    pub label: String,
    /// Median, clamped to the axis; `None` for no data.
    pub value: Option<f64>,
    /// `gain`, `loss`, `normal` or `none`.
    pub call: String,
    /// Mark printed above a called bar: `+` or `−`.
    pub mark: String,
}

/// A chromosome label spanning its bars.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChromosomeLabel {
    /// e.g. `7`.
    pub label: String,
    /// Index of its first bar.
    pub first: usize,
    /// Number of bars.
    pub count: usize,
}

/// Fusions.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FusionBlock {
    /// e.g. `1 panel fusion detected` or `No panel fusion detected`.
    pub summary: String,
    /// Reported fusions: name, reads, location.
    pub rows: Vec<[String; 3]>,
    /// Genome-wide candidates outside the panel with at least `min_reads` reads, not reported:
    /// name, reads, location.
    pub genome_wide: Vec<[String; 3]>,
    /// What the genome-wide table is.
    pub genome_wide_note: String,
    /// Statements about the candidates not reported.
    pub notes: Vec<String>,
}

/// Coverage.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverageBlock {
    /// Summary rows.
    pub rows: Vec<[String; 2]>,
    /// Targets below the minimum depth: target, depth.
    pub low: Vec<[String; 2]>,
    /// Targets with higher or lower depth than expected on their chromosome: gene, chromosome,
    /// depth, chromosome median, expected range, higher or lower.
    pub outliers: Vec<[String; 6]>,
    /// How the expected range is set, and the chromosomes not assessed.
    pub outliers_note: String,
}

/// The layered integrated diagnosis (WHO CNS5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntegratedBlock {
    /// `[layer, text]`.
    pub rows: Vec<[String; 2]>,
    /// Whether the pathologist has given it.
    pub complete: bool,
}

/// An issued provisional or interim report of the same specimen, from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierReport {
    /// Report ID.
    pub report_id: String,
    /// Current version.
    pub version: u32,
    /// Kind.
    pub kind: ReportKind,
    /// Time point label, e.g. `T0 + 2 h 00 min`.
    pub timepoint: String,
    /// Authorisation time.
    pub issued: jiff::Timestamp,
    /// Whether it named a class.
    pub is_call: bool,
    /// Its headline (class or no-call statement).
    pub headline: String,
    /// Its CNS5 family.
    pub family: Option<String>,
}

/// One row of the agreement table (plan §3.2 rule 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgreementRow {
    /// `BAT-2026-00412 v1`.
    pub report: String,
    /// Kind and time point.
    pub timepoint: String,
    /// What it reported.
    pub reported: String,
    /// Agreement statement.
    pub agreement: String,
    /// Whether the final result differs.
    pub differs: bool,
}

/// Agreement of the final result with each earlier report.
///
/// Implements: SRS-RPT-010
#[must_use]
pub fn agreement(final_: &Headline, earlier: &[EarlierReport]) -> Vec<AgreementRow> {
    earlier
        .iter()
        .map(|e| {
            let reported = match &e.family {
                Some(f) if e.is_call => format!("{} ({f})", e.headline),
                _ => e.headline.clone(),
            };
            let (agreement, differs) = match (e.is_call, final_.is_call) {
                (false, false) => ("Agrees: neither names a class".to_owned(), false),
                (false, true) => (
                    format!(
                        "Consistent: no class at {}; the final report names {}",
                        e.timepoint, final_.headline
                    ),
                    false,
                ),
                (true, false) => ("DIFFERS: the final report names no class".to_owned(), true),
                (true, true) if e.family != final_.family => (
                    format!(
                        "DIFFERS: another CNS5 family ({})",
                        final_.family.clone().unwrap_or_default()
                    ),
                    true,
                ),
                (true, true) if e.headline != final_.headline => (
                    format!(
                        "Agrees on the family; the type differs ({})",
                        final_.headline
                    ),
                    false,
                ),
                (true, true) => ("Agrees".to_owned(), false),
            };
            AgreementRow {
                report: format!("{} v{}", e.report_id, e.version),
                timepoint: format!("{}, {}", e.kind.label(), e.timepoint),
                reported,
                agreement,
                differs,
            }
        })
        .collect()
}

/// The integrated diagnosis block: the review's `[integrated]`, or the statement that the
/// reporting pathologist still has to give it.
///
/// Implements: SRS-RPT-011
#[must_use]
pub fn integrated(review: Option<&Reviewed>, molecular: u8) -> IntegratedBlock {
    let layers = [
        "Integrated diagnosis",
        "Histopathological classification",
        "CNS WHO grade",
        "Molecular information",
    ];
    match review.and_then(|r| r.review.value.integrated.as_ref()) {
        Some(i) => IntegratedBlock {
            rows: layers
                .iter()
                .zip([&i.diagnosis, &i.histology, &i.grade, &i.molecular])
                .map(|(l, v)| {
                    [
                        (*l).to_owned(),
                        if v.trim().is_empty() {
                            format!("See section {molecular}")
                        } else {
                            v.trim().to_owned()
                        },
                    ]
                })
                .collect(),
            complete: true,
        },
        None => IntegratedBlock {
            rows: layers
                .iter()
                .map(|l| {
                    [
                        (*l).to_owned(),
                        "To be given by the reporting pathologist ([integrated] in review.toml)"
                            .to_owned(),
                    ]
                })
                .collect(),
            complete: false,
        },
    }
}

fn pct(v: f64) -> String {
    format!("{v:.1} %")
}

fn signed(v: f64) -> String {
    if v >= 0.0 {
        format!("+{v:.2}")
    } else {
        format!("−{:.2}", -v)
    }
}

/// Builds section 4 from the decision and the snapshot.
///
/// Implements: SRS-RPT-011
#[must_use]
pub fn block(
    d: &MolecularDecision,
    m: &MolecularSnapshot,
    review: Option<&Reviewed>,
    when: &impl Fn(jiff::Timestamp) -> String,
) -> MolecularBlock {
    let mgmt = mgmt_block(d.mgmt.as_ref(), m, when);
    let cnv = cnv_block(d.cnv.as_ref(), review);
    let fusions = fusion_block(d.fusions.as_ref());
    let coverage = coverage_block(d.coverage.as_ref());
    let summary = vec![
        ["MGMT promoter".to_owned(), mgmt.status.clone()],
        [
            "Copy number".to_owned(),
            if cnv.signatures.is_empty() {
                cnv.events.clone()
            } else {
                format!("{}; {}", cnv.events, cnv.signatures.join("; "))
            },
        ],
        ["Fusions".to_owned(), fusions.summary.clone()],
    ];
    MolecularBlock {
        summary,
        mgmt,
        cnv,
        fusions,
        coverage,
        robin: robin_rows(d.robin.as_ref()),
        excluded: d.excluded.clone(),
    }
}

fn mgmt_block(
    d: Option<&MgmtDecision>,
    m: &MolecularSnapshot,
    when: &impl Fn(jiff::Timestamp) -> String,
) -> MgmtBlock {
    let Some(d) = d else {
        return MgmtBlock {
            status: "Not available at the cut-off".into(),
            rows: Vec::new(),
            gauge: None,
            lollipop: None,
        };
    };
    let r = &d.rules;
    let written = m
        .mgmt
        .as_ref()
        .map_or_else(String::new, |f| when(f.source.modified));
    let status = d.status.label().to_owned();
    let rows = vec![
        ["Status (batman)".into(), status.clone()],
        ["Mean methylation".into(), pct(d.average_pct)],
        [
            "CpG sites used".into(),
            d.sites
                .map_or_else(|| "not reported".into(), thousands),
        ],
        [
            "Rule".into(),
            format!(
                "methylated at or above {}, unmethylated at or below {}, borderline between; at least {} sites",
                pct(r.cutoff_pct + r.grey_zone_pct),
                pct(r.cutoff_pct - r.grey_zone_pct),
                thousands(r.min_sites)
            ),
        ],
        [
            "ROBIN status".into(),
            match d.agrees_with_robin {
                Some(true) => format!("{} (agrees)", d.robin_status),
                Some(false) => format!("{} (DIFFERS)", d.robin_status),
                None => d.robin_status.clone(),
            },
        ],
        [
            "Model".into(),
            "ROBIN MGMT promoter model (logistic regression over the most predictive promoter CpG sites)".into(),
        ],
        [
            "Result file".into(),
            format!("{} ({} analyses by the cut-off), written {written}", d.file, m.mgmt_analyses),
        ],
    ];
    let unit = |v: f64| (v / 100.0).clamp(0.0, 1.0);
    let gauge = Gauge {
        value: unit(d.average_pct),
        label: pct(d.average_pct),
        cutoff: unit(r.cutoff_pct),
        zone_from: unit(r.cutoff_pct - r.grey_zone_pct),
        zone_to: unit(r.cutoff_pct + r.grey_zone_pct),
        ticks: [0.0, 25.0, 50.0, 75.0, 100.0]
            .iter()
            .map(|v| Tick {
                value: v / 100.0,
                label: format!("{v:.0}"),
            })
            .collect(),
        status: status.clone(),
        key: format!(
            "Mean methylation of the MGMT promoter CpG sites, 0–100 %. Dashed line: cut-off {}; hatched: borderline {} to {}.",
            pct(r.cutoff_pct),
            pct(r.cutoff_pct - r.grey_zone_pct),
            pct(r.cutoff_pct + r.grey_zone_pct)
        ),
        alt: format!(
            "MGMT promoter mean methylation {} against a cut-off of {} with a borderline zone from {} to {}: {}.",
            pct(d.average_pct),
            pct(r.cutoff_pct),
            pct(r.cutoff_pct - r.grey_zone_pct),
            pct(r.cutoff_pct + r.grey_zone_pct),
            status.to_lowercase()
        ),
    };
    MgmtBlock {
        status: format!("{status} ({} mean methylation)", pct(d.average_pct)),
        rows,
        gauge: Some(gauge),
        lollipop: lollipop(m, r),
    }
}

fn mb(bp: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "chromosome positions")]
    let v = bp as f64 / 1e6;
    format!("{v:.2}")
}

fn state(c: CnvCall) -> &'static str {
    match c {
        CnvCall::Gain => "GAIN",
        CnvCall::Loss => "LOSS",
        CnvCall::Normal => "NORMAL",
        CnvCall::NotCalled => "NO_DATA",
    }
}

/// ROBIN's arm events table: arms gained or lost on chromosomes without a whole-chromosome
/// event.
fn arm_rows(d: &CnvDecision) -> Vec<[String; 5]> {
    d.arms
        .iter()
        .filter(|a| matches!(a.call, CnvCall::Gain | CnvCall::Loss))
        .filter(|a| d.whole.iter().all(|w| w.chrom != a.chrom))
        .map(|a| {
            let prop = if a.call == CnvCall::Gain {
                a.fraction_gain
            } else {
                a.fraction_loss
            };
            [
                a.chrom.clone(),
                format!("{}-arm", a.arm),
                state(a.call).into(),
                a.median.map_or_else(|| "—".into(), |m| format!("{m:.2}")),
                format!("{:.1}%", prop * 100.0),
            ]
        })
        .collect()
}

/// The rules behind the calls, with ROBIN's fixed settings.
fn cnv_rows(d: &CnvDecision) -> Vec<[String; 2]> {
    let r = &d.rules;
    vec![
        [
            "Arm rule (ROBIN)".into(),
            format!(
                "gain when the median of the arm's bins (averaged up to {} bp) is above {} and more than {:.0} % of them are above it; loss likewise below {}; whole chromosome when both arms agree. Arms and bands with fewer than {:.0} % of their bins mappable are not assessed. Calls need {} bp bins or finer.",
                thousands(d.calling_bin_width),
                signed(r.gain),
                r.min_arm_fraction * 100.0,
                signed(r.loss),
                MIN_MAPPABLE_FRACTION * 100.0,
                thousands(r.max_bin_width)
            ),
        ],
        [
            "Regional rule (ROBIN)".into(),
            format!(
                "a cytoband is gained when its mean is at or above {}, lost at or below {}; bands over the centromere are not assessed; neighbouring bands of the same state are merged",
                signed(r.gain),
                signed(r.loss)
            ),
        ],
        [
            "Gene rule".into(),
            format!(
                "high-level gain at or above {}, deep loss at or below {} (ROBIN's gene value: mean of the bins over the gene, or a single bin at least {}× the gain threshold from 0)",
                signed(r.focal_gain),
                signed(r.focal_loss),
                FOCAL_RESCUE_MULTIPLE
            ),
        ],
    ]
}

fn empty_cnv(events: &str) -> CnvBlock {
    CnvBlock {
        events: events.into(),
        signatures: Vec::new(),
        summary: Vec::new(),
        whole: Vec::new(),
        regions: Vec::new(),
        arms: Vec::new(),
        genes: Vec::new(),
        genes_note: String::new(),
        note: String::new(),
        rows: Vec::new(),
        chart: None,
        review: String::new(),
    }
}

fn cnv_block(d: Option<&CnvDecision>, review: Option<&Reviewed>) -> CnvBlock {
    let Some(d) = d else {
        return empty_cnv("Not available at the cut-off");
    };
    let r = &d.rules;
    let events = if !d.track_ok {
        "Not called: the export has no ROBIN CNV.npy and CNV2.npy".into()
    } else if !d.resolution_ok {
        format!(
            "Not called: bins of {} bp are coarser than the {} bp allowed",
            thousands(d.bin_width),
            thousands(r.max_bin_width)
        )
    } else if d.events.is_empty() {
        "No whole-chromosome or arm event".into()
    } else {
        d.events.join(", ")
    };
    let summary = vec![
        ["Genetic sex".into(), d.sex_estimate.clone()],
        ["Bin width".into(), thousands(d.bin_width)],
        [
            "Variance".into(),
            format!("{:.2}", d.variance.unwrap_or(0.0)),
        ],
        ["Genes in gained regions".into(), d.genes_gained.to_string()],
        ["Genes in lost regions".into(), d.genes_lost.to_string()],
    ];
    let whole = d
        .whole
        .iter()
        .map(|w| {
            [
                w.chrom.clone(),
                state(w.call).into(),
                format!("{:.2}", w.mean),
            ]
        })
        .collect();
    let regions = d
        .regions
        .iter()
        .map(|x| {
            [
                x.chrom.clone(),
                x.name.clone(),
                mb(x.start),
                mb(x.end),
                mb(x.end.saturating_sub(x.start)),
                format!("{:.2}", x.mean),
                state(x.call).into(),
                if x.genes.is_empty() {
                    "—".into()
                } else {
                    x.genes.join(", ")
                },
            ]
        })
        .collect();
    let genes = d
        .genes
        .iter()
        .map(|g| {
            [
                g.gene.clone(),
                g.position.clone(),
                g.value.map_or_else(|| "—".into(), signed),
                g.call.label().into(),
            ]
        })
        .collect();
    let genes_note = if d.genes.is_empty() {
        "No gene of the panel BED has a high-level gain or deep loss.".into()
    } else {
        "Only genes of the panel BED with a high-level gain or deep loss are listed; gains and losses of whole regions are in the regional events.".into()
    };
    let reviewed = review.is_some_and(|x| x.review.value.cnv_reviewed);
    let review_text = match (r.require_visual_review, reviewed) {
        (_, true) => "Copy number plot reviewed by the reporting pathologist.".into(),
        (true, false) => {
            "Copy number calls need visual review of the plot (cnv_reviewed in review.toml).".into()
        }
        (false, false) => {
            "Copy number calls are made from ROBIN's track by rule; visual review is not required by the rules in force.".into()
        }
    };
    CnvBlock {
        events,
        signatures: d.signatures.clone(),
        summary,
        whole,
        regions,
        arms: arm_rows(d),
        genes,
        genes_note,
        note: "Note: Regional events are derived from merged cytoband analysis. Panel genes are targets from the sample analysis panel overlapping each called region. Arm-level events require visual inspection.".into(),
        rows: cnv_rows(d),
        chart: Some(cnv_chart(d)),
        review: review_text,
    }
}

fn cnv_chart(d: &CnvDecision) -> CnvChart {
    let r = &d.rules;
    let autosomes: Vec<_> = d
        .arms
        .iter()
        .filter(|a| a.chrom.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    let largest = autosomes
        .iter()
        .filter_map(|a| a.median)
        .map(f64::abs)
        .fold(r.gain.abs().max(r.loss.abs()) * 2.0, f64::max);
    let y_max = (largest * 1.15 * 2.0).ceil() / 2.0;
    let mut bars = Vec::new();
    let mut chromosomes: Vec<ChromosomeLabel> = Vec::new();
    for a in &autosomes {
        match chromosomes.last_mut() {
            Some(c) if c.label == a.chrom => c.count += 1,
            _ => chromosomes.push(ChromosomeLabel {
                label: a.chrom.clone(),
                first: bars.len(),
                count: 1,
            }),
        }
        let (call, mark) = match a.call {
            CnvCall::Gain => ("gain", "+"),
            CnvCall::Loss => ("loss", "−"),
            CnvCall::Normal => ("normal", ""),
            CnvCall::NotCalled => ("none", ""),
        };
        bars.push(CnvBar {
            label: format!("{}{}", a.chrom, a.arm),
            value: a.median.map(|m| m.clamp(-y_max, y_max)),
            call: call.into(),
            mark: mark.into(),
        });
    }
    let half = y_max / 2.0;
    CnvChart {
        bars,
        chromosomes,
        y_max,
        y_ticks: [-y_max, -half, 0.0, half, y_max]
            .iter()
            .map(|v| Tick {
                value: *v,
                label: if *v == 0.0 { "0".into() } else { signed(*v) },
            })
            .collect(),
        thresholds: vec![
            Threshold {
                value: r.gain,
                label: format!("gain {}", signed(r.gain)),
            },
            Threshold {
                value: r.loss,
                label: format!("loss {}", signed(r.loss)),
            },
        ],
        alt: format!(
            "Median copy number change of each autosome arm against ROBIN's reference, with lines at the gain ({}) and loss ({}) thresholds. Called changes: {}.",
            signed(r.gain),
            signed(r.loss),
            if d.events.is_empty() {
                "none".to_owned()
            } else {
                d.events.join(", ")
            }
        ),
    }
}

fn fusion_row(f: &FusionCall) -> [String; 3] {
    [f.name.clone(), f.reads.to_string(), f.location.clone()]
}

fn fusion_block(d: Option<&FusionDecision>) -> FusionBlock {
    let Some(d) = d else {
        return FusionBlock {
            summary: "Not available at the cut-off".into(),
            rows: Vec::new(),
            genome_wide: Vec::new(),
            genome_wide_note: String::new(),
            notes: Vec::new(),
        };
    };
    let summary = match d.reported.as_slice() {
        [] => format!(
            "No panel fusion with at least {} supporting reads",
            d.min_reads
        ),
        some => some
            .iter()
            .map(|f| format!("{} ({} reads)", f.name, f.reads))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let mut notes = vec![format!(
        "Fusions between panel genes with at least {} supporting reads are reported, named GENE1::GENE2 (HGNC) in the order ROBIN gives; that order does not establish the 5′ and 3′ partners. Reads grouped by {}.",
        d.min_reads,
        match d.method.as_str() {
            "robin-breakpoint-validation" => "ROBIN's breakpoint validation",
            "read-grouping" => "read (a read aligned to both genes supports the pair)",
            other => other,
        }
    )];
    if !d.below.is_empty() {
        notes.push(format!(
            "Not reported, fewer than {} reads: {}.",
            d.min_reads,
            d.below
                .iter()
                .map(|f| format!("{} ({})", f.name, f.reads))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let genome_wide_note = if d.genome_wide.is_empty() {
        format!(
            "No genome-wide candidate outside the panel with at least {} supporting reads.",
            d.min_reads
        )
    } else {
        format!(
            "Candidates between genes outside the panel with at least {} supporting reads, found by ROBIN's genome-wide search. They are not reported findings: they are listed for review and need confirmation by another method.",
            d.min_reads
        )
    };
    FusionBlock {
        summary,
        rows: d.reported.iter().map(fusion_row).collect(),
        genome_wide: d.genome_wide.iter().map(fusion_row).collect(),
        genome_wide_note,
        notes,
    }
}

fn depth(v: f64) -> String {
    format!("{v:.1}×")
}

fn coverage_block(d: Option<&CoverageDecision>) -> CoverageBlock {
    let Some(d) = d else {
        return CoverageBlock {
            rows: vec![[
                "Target coverage".into(),
                "Not available at the cut-off".into(),
            ]],
            low: Vec::new(),
            outliers: Vec::new(),
            outliers_note: String::new(),
        };
    };
    let mut rows = vec![
        ["Panel targets".into(), d.targets.to_string()],
        ["Mean target depth".into(), depth(d.mean_depth)],
        ["Median target depth".into(), depth(d.median_depth)],
        [
            format!("Targets below {}", depth(d.min_depth)),
            d.low.len().to_string(),
        ],
    ];
    if let Some(reads) = d.reads {
        rows.push(["Reads mapped".into(), thousands(reads)]);
    }
    if let Some(g) = d.genome_depth {
        rows.push(["Mean genome depth".into(), format!("{g:.2}×")]);
    }
    if let Some(e) = d.enrichment {
        rows.push([
            "Target enrichment".into(),
            format!("{e:.0}-fold over the genome"),
        ]);
    }
    rows.push(["Source".into(), d.file.clone()]);
    let higher = d
        .outliers
        .iter()
        .filter(|o| o.direction == Direction::Higher)
        .count();
    rows.insert(
        4,
        [
            "Targets outside the expected range".into(),
            format!("{higher} higher, {} lower", d.outliers.len() - higher),
        ],
    );
    let mut outliers_note = format!(
        "Expected range: the depths of the targets on the same chromosome, from the lower quartile minus {OUTLIER_IQR} interquartile ranges to the upper quartile plus {OUTLIER_IQR} (as in ROBIN's report). A target outside it may reflect a copy number change, a capture or mapping artefact, or low input; it is not a finding on its own."
    );
    if !d.outliers_skipped.is_empty() {
        let _ = write!(
            outliers_note,
            " Not assessed, fewer than {MIN_TARGETS_FOR_OUTLIERS} targets: {}.",
            d.outliers_skipped.join(", ")
        );
    }
    CoverageBlock {
        rows,
        low: d.low.iter().map(|(n, v)| [n.clone(), depth(*v)]).collect(),
        outliers: d
            .outliers
            .iter()
            .map(|o| {
                [
                    o.name.clone(),
                    o.chrom.clone(),
                    depth(o.depth),
                    depth(o.chrom_median),
                    format!("{}–{}", depth(o.low), depth(o.high)),
                    match o.direction {
                        Direction::Higher => "Higher".into(),
                        Direction::Lower => "Lower".into(),
                    },
                ]
            })
            .collect(),
        outliers_note,
    }
}

fn robin_rows(r: Option<&RobinCheck>) -> Vec<[String; 2]> {
    let Some(r) = r else {
        return vec![[
            "ROBIN export".into(),
            "none: version and model assets unknown".into(),
        ]];
    };
    let mut rows = vec![
        [
            "ROBIN version".into(),
            match (&r.version, r.version_ok) {
                (Some(v), true) => format!("{v} (validated with these rules)"),
                (Some(v), false) => format!("{v} (NOT in [final] robin_versions)"),
                (None, _) => "not recorded".into(),
            },
        ],
        [
            "Exporter".into(),
            if r.exporter_matches {
                "built into this batman".into()
            } else {
                "ANOTHER VERSION than the one built into batman".into()
            },
        ],
        [
            "Model assets".into(),
            if r.assets_ok {
                "all match ROBIN's assets.json".into()
            } else {
                "NOT VERIFIED".into()
            },
        ],
    ];
    rows.extend(r.assets.iter().map(|a| ["Asset".into(), a.clone()]));
    rows
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{EarlierReport, agreement, spread};
    use crate::decide::integrate::IntegratedState;
    use crate::report::headline::{BoxStyle, Headline};
    use crate::report::status::ReportKind;

    /// Verifies: SRS-RPT-012
    #[test]
    fn spread_keeps_lone_labels_and_centres_crowded_ones() {
        let placed = spread(&[0.9, 0.5, 0.51, 0.1], 0.04);
        assert!((placed[3] - 0.1).abs() < 1e-9);
        assert!((placed[0] - 0.9).abs() < 1e-9);
        assert!((placed[1] - 0.485).abs() < 1e-9);
        assert!((placed[2] - 0.525).abs() < 1e-9);
        let edge = spread(&[1.0, 1.0], 0.04);
        assert!(edge.iter().all(|x| (0.0..=1.0).contains(x)));
    }

    fn headline(is_call: bool, class: &str, family: Option<&str>) -> Headline {
        Headline {
            state: IntegratedState::Concordant,
            is_call,
            kicker: String::new(),
            headline: class.into(),
            family: family.map(Into::into),
            icc: None,
            lineage: None,
            candidates: Vec::new(),
            icon: String::new(),
            state_text: String::new(),
            agreement: String::new(),
            style: BoxStyle::Solid,
            manual_tier: None,
            proposed: String::new(),
            review_line: String::new(),
        }
    }

    fn earlier(is_call: bool, class: &str, family: Option<&str>) -> EarlierReport {
        EarlierReport {
            report_id: "TST-2026-00001".into(),
            version: 1,
            kind: ReportKind::Provisional,
            timepoint: "T0 + 2 h 00 min".into(),
            issued: "2026-11-03T14:45:00Z".parse().unwrap(),
            is_call,
            headline: class.into(),
            family: family.map(Into::into),
        }
    }

    /// Verifies: SRS-RPT-010
    #[test]
    fn the_final_report_states_agreement_with_each_earlier_report() {
        let fin = headline(true, "Glioblastoma, IDH-wildtype", Some("Glioblastoma"));
        let rows = agreement(
            &fin,
            &[
                earlier(true, "Glioblastoma, IDH-wildtype", Some("Glioblastoma")),
                earlier(true, "Glioblastoma, RTK II", Some("Glioblastoma")),
                earlier(true, "Astrocytoma, IDH-mutant", Some("Astrocytoma")),
                earlier(false, "NO CALL · insufficient data", None),
            ],
        );
        assert_eq!(rows[0].agreement, "Agrees");
        assert!(!rows[1].differs && rows[1].agreement.contains("type differs"));
        assert!(rows[2].differs && rows[2].agreement.starts_with("DIFFERS"));
        assert!(!rows[3].differs && rows[3].agreement.starts_with("Consistent"));
        assert_eq!(rows[0].report, "TST-2026-00001 v1");
        let none = headline(false, "NO CALL", None);
        let rows = agreement(
            &none,
            &[
                earlier(true, "X", Some("F")),
                earlier(false, "NO CALL", None),
            ],
        );
        assert!(rows[0].differs);
        assert!(!rows[1].differs);
    }
}
