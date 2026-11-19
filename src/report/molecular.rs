// SPDX-License-Identifier: AGPL-3.0-or-later
//! The final report's molecular findings (section 3), its integrated diagnosis and its
//! agreement with the provisional reports of the same specimen, formatted for the templates.

use serde::Serialize;

use crate::audit::review::Reviewed;
use crate::decide::molecular::{
    CnvCall, CnvDecision, CoverageDecision, FusionCall, FusionDecision, MgmtDecision,
    MolecularDecision, RobinCheck,
};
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
    /// Gene rows: gene, position, median, call.
    pub genes: Vec<[String; 4]>,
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
pub fn integrated(review: Option<&Reviewed>) -> IntegratedBlock {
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
                            "See section 3".to_owned()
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

/// Builds section 3 from the decision and the snapshot.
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
        };
    };
    let r = d.rules;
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
    }
}

fn call_text(c: CnvCall, gene: bool) -> &'static str {
    match (c, gene) {
        (CnvCall::Gain, false) => "gain",
        (CnvCall::Loss, false) => "loss",
        (CnvCall::Gain, true) => "high-level gain",
        (CnvCall::Loss, true) => "deep loss",
        (CnvCall::Normal, _) => "no change",
        (CnvCall::NotCalled, _) => "not called",
    }
}

fn cnv_block(d: Option<&CnvDecision>, review: Option<&Reviewed>) -> CnvBlock {
    let Some(d) = d else {
        return CnvBlock {
            events: "Not available at the cut-off".into(),
            signatures: Vec::new(),
            genes: Vec::new(),
            rows: Vec::new(),
            chart: None,
            review: String::new(),
        };
    };
    let r = &d.rules;
    let events = if !d.resolution_ok {
        format!(
            "Not called: bins of {} bp are coarser than the {} bp allowed",
            thousands(d.bin_width),
            thousands(r.max_bin_width)
        )
    } else if d.events.is_empty() {
        "No arm-level gain or loss".into()
    } else {
        d.events.join(", ")
    };
    let genes = d
        .genes
        .iter()
        .map(|g| {
            [
                g.gene.clone(),
                g.position
                    .clone()
                    .unwrap_or_else(|| "not in the panel BED".into()),
                g.median.map_or_else(|| "—".into(), signed),
                call_text(g.call, true).into(),
            ]
        })
        .collect();
    let rows = vec![
        ["Bin width".into(), format!("{} bp", thousands(d.bin_width))],
        ["Sex estimate (ROBIN)".into(), d.sex_estimate.clone()],
        [
            "Arm rule".into(),
            format!(
                "gain when the arm median is above {} and more than {:.0} % of its bins are above it; loss likewise below {}. Sex chromosomes are not called.",
                signed(r.gain),
                r.min_arm_fraction * 100.0,
                signed(r.loss)
            ),
        ],
        [
            "Gene rule".into(),
            format!(
                "high-level gain at or above {}, deep loss at or below {} (median of the bins over the gene)",
                signed(r.focal_gain),
                signed(r.focal_loss)
            ),
        ],
    ];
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
        genes,
        rows,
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
    if !d.genome_wide.is_empty() {
        notes.push(format!(
            "Genome-wide candidates outside the panel, not reported: {}.",
            d.genome_wide
                .iter()
                .map(|f| format!("{} ({})", f.name, f.reads))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    FusionBlock {
        summary,
        rows: d.reported.iter().map(fusion_row).collect(),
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
    CoverageBlock {
        rows,
        low: d.low.iter().map(|(n, v)| [n.clone(), depth(*v)]).collect(),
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
    use super::{EarlierReport, agreement};
    use crate::decide::integrate::IntegratedState;
    use crate::report::headline::{BoxStyle, Headline};
    use crate::report::status::ReportKind;

    fn headline(is_call: bool, class: &str, family: Option<&str>) -> Headline {
        Headline {
            state: IntegratedState::Concordant,
            is_call,
            kicker: String::new(),
            headline: class.into(),
            family: family.map(Into::into),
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
