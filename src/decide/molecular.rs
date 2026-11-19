// SPDX-License-Identifier: AGPL-3.0-or-later
//! MGMT, copy number, fusion and coverage decisions for the final report (plan §4.4 section 3).
//!
//! batman makes these calls itself from ROBIN's values with the laboratory's rules, so every
//! threshold printed is the one applied; ROBIN's own MGMT status is printed beside batman's
//! and a disagreement is flagged. Copy number calls follow ROBIN's arm rule (median beyond the
//! threshold and enough of the arm's bins beyond it); sex chromosomes are not called because
//! their expected value depends on the sex of the sample and of ROBIN's reference.

use serde::{Deserialize, Serialize};

use crate::ingest::robin::export::FusionCandidate;
use crate::model::rules::{CnvRules, FinalRules, FusionRules, MgmtRules, Rules};
use crate::model::snapshot::{ArmValues, CnvSnapshot, MolecularSnapshot};
use crate::report::charts::thousands;

/// MGMT promoter methylation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MgmtStatus {
    /// At or above the cut-off plus the grey zone.
    Methylated,
    /// At or below the cut-off minus the grey zone.
    Unmethylated,
    /// Inside the grey zone.
    Borderline,
    /// Too few CpG sites.
    NotAssessable,
}

impl MgmtStatus {
    /// Text on the report.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Methylated => "Methylated",
            Self::Unmethylated => "Unmethylated",
            Self::Borderline => "Borderline",
            Self::NotAssessable => "Not assessable",
        }
    }
}

/// The MGMT decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MgmtDecision {
    /// batman's status.
    pub status: MgmtStatus,
    /// Mean methylation, %.
    pub average_pct: f64,
    /// CpG sites used.
    pub sites: Option<u64>,
    /// ROBIN's status.
    pub robin_status: String,
    /// Whether ROBIN's status agrees; `None` when batman's is borderline or not assessable.
    pub agrees_with_robin: Option<bool>,
    /// The rules applied.
    pub rules: MgmtRules,
    /// File used.
    pub file: String,
}

/// Call for an arm, chromosome or gene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CnvCall {
    /// Gain (for a gene: high-level gain).
    Gain,
    /// Loss (for a gene: deep loss).
    Loss,
    /// Neither.
    Normal,
    /// No finite bins, too coarse a resolution, or a sex chromosome.
    NotCalled,
}

/// One chromosome arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmCall {
    /// Chromosome without `chr`, e.g. `7`.
    pub chrom: String,
    /// `p` or `q`.
    pub arm: String,
    /// Median of the finite bins.
    pub median: Option<f64>,
    /// Finite bins.
    pub bins: usize,
    /// Fraction of finite bins above `gain`.
    pub fraction_gain: f64,
    /// Fraction of finite bins below `loss`.
    pub fraction_loss: f64,
    /// Call.
    pub call: CnvCall,
}

/// One gene in `[cnv] genes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneCall {
    /// Gene.
    pub gene: String,
    /// Position in the panel BED, e.g. `chr7:55,019,017-55,211,628`.
    pub position: Option<String>,
    /// Median of the bins over it.
    pub median: Option<f64>,
    /// Bins.
    pub bins: usize,
    /// Call.
    pub call: CnvCall,
}

/// The copy number decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CnvDecision {
    /// Bin width in base pairs.
    pub bin_width: u64,
    /// Whether the bin width is within `max_bin_width`.
    pub resolution_ok: bool,
    /// ROBIN's sex estimate.
    pub sex_estimate: String,
    /// Arms in genome order.
    pub arms: Vec<ArmCall>,
    /// Whole-chromosome and arm events, e.g. `+7`, `−10`, `+1q`.
    pub events: Vec<String>,
    /// Recognised combinations, e.g. `+7/−10`, `1p/19q codeletion`.
    pub signatures: Vec<String>,
    /// Genes.
    pub genes: Vec<GeneCall>,
    /// The rules applied.
    pub rules: CnvRules,
}

/// Where a fusion candidate was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FusionScope {
    /// Between panel genes.
    Panel,
    /// Genome-wide.
    GenomeWide,
}

/// One fusion candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FusionCall {
    /// HGNC name, `GENE1::GENE2` in the order ROBIN gives.
    pub name: String,
    /// Supporting reads.
    pub reads: u32,
    /// Aligned spans, e.g. `chr4:1,806,000-1,806,960 · chr4:1,739,000-1,740,142`.
    pub location: String,
    /// Where it was found.
    pub scope: FusionScope,
}

/// The fusion decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FusionDecision {
    /// How reads were grouped.
    pub method: String,
    /// Fewest reads to report.
    pub min_reads: u32,
    /// Panel fusions with at least `min_reads` reads, most reads first.
    pub reported: Vec<FusionCall>,
    /// Panel candidates with fewer reads.
    pub below: Vec<FusionCall>,
    /// Genome-wide candidates with at least `min_reads` reads that are not panel fusions.
    pub genome_wide: Vec<FusionCall>,
}

/// The coverage summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverageDecision {
    /// Panel targets.
    pub targets: usize,
    /// Mean of the target depths.
    pub mean_depth: f64,
    /// Median of the target depths.
    pub median_depth: f64,
    /// Targets below `min_target_depth`, lowest first.
    pub low: Vec<(String, f64)>,
    /// `[final] min_target_depth`.
    pub min_depth: f64,
    /// Reads mapped, from the genome coverage.
    pub reads: Option<u64>,
    /// Mean depth over the genome.
    pub genome_depth: Option<f64>,
    /// Target over genome depth.
    pub enrichment: Option<f64>,
    /// Target file used.
    pub file: String,
}

/// ROBIN version, exporter and asset check (RCM-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobinCheck {
    /// ROBIN version.
    pub version: Option<String>,
    /// Whether it is in `[final] robin_versions`.
    pub version_ok: bool,
    /// Whether the export came from the exporter built into batman.
    pub exporter_matches: bool,
    /// Whether every asset was hashed and matched.
    pub assets_ok: bool,
    /// One line per asset.
    pub assets: Vec<String>,
}

/// Every molecular decision, and what stops a final report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MolecularDecision {
    /// MGMT.
    pub mgmt: Option<MgmtDecision>,
    /// Copy number.
    pub cnv: Option<CnvDecision>,
    /// Fusions.
    pub fusions: Option<FusionDecision>,
    /// Coverage.
    pub coverage: Option<CoverageDecision>,
    /// ROBIN check.
    pub robin: Option<RobinCheck>,
    /// Results the snapshot did not use, and why.
    pub excluded: Vec<String>,
    /// Why a final report cannot be issued; empty when it can.
    pub problems: Vec<String>,
}

/// MGMT status of `average_pct` with `sites` under `rules`.
///
/// Implements: SRS-DEC-008
#[must_use]
pub fn mgmt_status(average_pct: f64, sites: Option<u64>, rules: &MgmtRules) -> MgmtStatus {
    let enough = match sites {
        Some(n) => n >= rules.min_sites,
        None => rules.min_sites == 0,
    };
    if !enough {
        MgmtStatus::NotAssessable
    } else if average_pct >= rules.cutoff_pct + rules.grey_zone_pct {
        MgmtStatus::Methylated
    } else if average_pct <= rules.cutoff_pct - rules.grey_zone_pct {
        MgmtStatus::Unmethylated
    } else {
        MgmtStatus::Borderline
    }
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        f64::midpoint(values[n / 2 - 1], values[n / 2])
    })
}

#[expect(clippy::cast_precision_loss, reason = "bin counts are small")]
fn fraction(n: usize, of: usize) -> f64 {
    if of == 0 { 0.0 } else { n as f64 / of as f64 }
}

fn short_chrom(chrom: &str) -> String {
    chrom.strip_prefix("chr").unwrap_or(chrom).to_owned()
}

fn is_sex(chrom: &str) -> bool {
    matches!(short_chrom(chrom).as_str(), "X" | "Y")
}

/// The call for one arm.
///
/// Implements: SRS-DEC-009
fn arm_call(a: &ArmValues, rules: &CnvRules, resolution_ok: bool) -> ArmCall {
    let mut finite: Vec<f64> = a.values.iter().flatten().copied().collect();
    let gains = finite.iter().filter(|v| **v > rules.gain).count();
    let losses = finite.iter().filter(|v| **v < rules.loss).count();
    let n = finite.len();
    let m = median(&mut finite);
    let (fg, fl) = (fraction(gains, n), fraction(losses, n));
    let call = match m {
        _ if !resolution_ok || is_sex(&a.chrom) => CnvCall::NotCalled,
        None => CnvCall::NotCalled,
        Some(m) if m > rules.gain && fg > rules.min_arm_fraction => CnvCall::Gain,
        Some(m) if m < rules.loss && fl > rules.min_arm_fraction => CnvCall::Loss,
        Some(_) => CnvCall::Normal,
    };
    ArmCall {
        chrom: short_chrom(&a.chrom),
        arm: a.arm.clone(),
        median: m,
        bins: n,
        fraction_gain: fg,
        fraction_loss: fl,
        call,
    }
}

/// Copy number calls for a snapshot.
///
/// Implements: SRS-DEC-009
#[must_use]
pub fn cnv(c: &CnvSnapshot, rules: &CnvRules) -> CnvDecision {
    let resolution_ok = c.bin_width <= rules.max_bin_width;
    let arms: Vec<ArmCall> = c
        .arms
        .iter()
        .map(|a| arm_call(a, rules, resolution_ok))
        .collect();
    let mut events = Vec::new();
    let mut chroms: Vec<&str> = Vec::new();
    for a in &arms {
        if !chroms.contains(&a.chrom.as_str()) {
            chroms.push(&a.chrom);
        }
    }
    let call_of = |chrom: &str, arm: &str| {
        arms.iter()
            .find(|a| a.chrom == chrom && a.arm == arm)
            .map_or(CnvCall::NotCalled, |a| a.call)
    };
    let sign = |c: CnvCall| if c == CnvCall::Gain { "+" } else { "−" };
    for chrom in &chroms {
        let (p, q) = (call_of(chrom, "p"), call_of(chrom, "q"));
        let changed = |c: CnvCall| matches!(c, CnvCall::Gain | CnvCall::Loss);
        if changed(p) && p == q {
            events.push(format!("{}{chrom}", sign(p)));
        } else {
            for (arm, c) in [("p", p), ("q", q)] {
                if changed(c) {
                    events.push(format!("{}{chrom}{arm}", sign(c)));
                }
            }
        }
    }
    let has = |e: &str| events.iter().any(|x| x == e);
    let arm_is = |chrom: &str, arm: &str, c: CnvCall| call_of(chrom, arm) == c;
    let mut signatures = Vec::new();
    if has("+7") && has("−10") {
        signatures.push("+7/−10 (gain of chromosome 7 and loss of chromosome 10)".to_owned());
    }
    if arm_is("1", "p", CnvCall::Loss) && arm_is("19", "q", CnvCall::Loss) {
        signatures.push("1p/19q codeletion (whole-arm losses of 1p and 19q)".to_owned());
    }
    let genes: Vec<GeneCall> = c
        .genes
        .iter()
        .map(|g| {
            let mut finite: Vec<f64> = g.values.iter().flatten().copied().collect();
            let bins = finite.len();
            let m = median(&mut finite);
            let call = match (m, &g.span) {
                (_, None) | (None, _) => CnvCall::NotCalled,
                _ if !resolution_ok => CnvCall::NotCalled,
                (Some(m), _) if m >= rules.focal_gain => CnvCall::Gain,
                (Some(m), _) if m <= rules.focal_loss => CnvCall::Loss,
                _ => CnvCall::Normal,
            };
            GeneCall {
                gene: g.gene.clone(),
                position: g
                    .span
                    .as_ref()
                    .map(|(c, s, e)| format!("{c}:{}-{}", thousands(*s), thousands(*e))),
                median: m,
                bins,
                call,
            }
        })
        .collect();
    for g in &genes {
        match g.call {
            CnvCall::Gain => signatures.push(format!(
                "{} high-level gain (possible amplification)",
                g.gene
            )),
            CnvCall::Loss => signatures.push(format!(
                "{} deep loss (possible homozygous deletion)",
                g.gene
            )),
            CnvCall::Normal | CnvCall::NotCalled => {}
        }
    }
    CnvDecision {
        bin_width: c.bin_width,
        resolution_ok,
        sex_estimate: c.sex_estimate.clone(),
        arms,
        events,
        signatures,
        genes,
        rules: rules.clone(),
    }
}

fn fusion_call(f: &FusionCandidate, scope: FusionScope) -> FusionCall {
    FusionCall {
        name: format!("{}::{}", f.gene1, f.gene2),
        reads: f.reads,
        location: format!(
            "{}:{}-{} · {}:{}-{}",
            f.chrom1,
            thousands(f.start1),
            thousands(f.end1),
            f.chrom2,
            thousands(f.start2),
            thousands(f.end2)
        ),
        scope,
    }
}

/// Fusions with at least `min_reads` supporting reads, named `GENE1::GENE2` (HGNC).
///
/// Implements: SRS-DEC-010
#[must_use]
pub fn fusions(
    method: &str,
    panel: &[FusionCandidate],
    genome_wide: &[FusionCandidate],
    rules: FusionRules,
) -> FusionDecision {
    let key = |f: &FusionCandidate| {
        let mut k = [f.gene1.clone(), f.gene2.clone()];
        k.sort();
        k
    };
    let order = |v: &mut Vec<FusionCall>| {
        v.sort_by(|a, b| b.reads.cmp(&a.reads).then_with(|| a.name.cmp(&b.name)));
    };
    let (mut reported, mut below): (Vec<_>, Vec<_>) = panel
        .iter()
        .map(|f| fusion_call(f, FusionScope::Panel))
        .partition(|f| f.reads >= rules.min_reads);
    let panel_keys: Vec<[String; 2]> = panel.iter().map(key).collect();
    let mut genome: Vec<FusionCall> = genome_wide
        .iter()
        .filter(|f| f.reads >= rules.min_reads && !panel_keys.contains(&key(f)))
        .map(|f| fusion_call(f, FusionScope::GenomeWide))
        .collect();
    order(&mut reported);
    order(&mut below);
    order(&mut genome);
    FusionDecision {
        method: method.to_owned(),
        min_reads: rules.min_reads,
        reported,
        below,
        genome_wide: genome,
    }
}

/// The MGMT decision, adding to `problems` what stops a final report.
fn mgmt_decision(
    m: &MolecularSnapshot,
    rules: &Rules,
    problems: &mut Vec<String>,
) -> Option<MgmtDecision> {
    match (&m.mgmt, &rules.mgmt) {
        (Some(f), Some(r)) => {
            let status = mgmt_status(f.average_pct, f.sites, r);
            let robin = f.robin_status.trim().to_ascii_lowercase();
            let agrees = match status {
                MgmtStatus::Methylated => Some(robin == "methylated"),
                MgmtStatus::Unmethylated => Some(robin == "unmethylated"),
                MgmtStatus::Borderline | MgmtStatus::NotAssessable => None,
            };
            if agrees == Some(false) {
                problems.push(format!(
                    "MGMT: batman calls {} but ROBIN reports {:?}; check the cut-off in force",
                    status.label().to_lowercase(),
                    f.robin_status
                ));
            }
            Some(MgmtDecision {
                status,
                average_pct: f.average_pct,
                sites: f.sites,
                robin_status: f.robin_status.clone(),
                agrees_with_robin: agrees,
                rules: r.clone(),
                file: f.name.clone(),
            })
        }
        (None, _) => {
            problems.push("no MGMT result at the cut-off".to_owned());
            None
        }
        (Some(_), None) => {
            problems.push("rules.toml has no [mgmt]: a final report cannot be issued".to_owned());
            None
        }
    }
}

/// Decides every molecular result of a snapshot.
///
/// Implements: SRS-DEC-008, SRS-DEC-009, SRS-DEC-010, SRS-DEC-011
#[must_use]
pub fn decide(m: &MolecularSnapshot, rules: &Rules) -> MolecularDecision {
    let mut problems = Vec::new();
    let need = |what: &str, problems: &mut Vec<String>| {
        problems.push(format!(
            "rules.toml has no [{what}]: a final report cannot be issued"
        ));
    };
    let mgmt = mgmt_decision(m, rules, &mut problems);
    let cnv = match (&m.cnv, &rules.cnv) {
        (Some(c), Some(r)) => {
            let d = cnv(c, r);
            if !d.resolution_ok {
                problems.push(format!(
                    "copy number bins are {} bp, coarser than max_bin_width = {}",
                    thousands(d.bin_width),
                    thousands(r.max_bin_width)
                ));
            }
            Some(d)
        }
        (None, _) => {
            problems.push("no copy number result at the cut-off".to_owned());
            None
        }
        (Some(_), None) => {
            need("cnv", &mut problems);
            None
        }
    };
    let fusions = match (&m.fusions, rules.fusion) {
        (Some(f), Some(r)) => {
            if f.panel.is_none() {
                problems.push("no panel fusion result at the cut-off".to_owned());
            }
            Some(fusions(
                &f.method,
                f.panel.as_deref().unwrap_or_default(),
                f.genome_wide.as_deref().unwrap_or_default(),
                r,
            ))
        }
        (None, _) => {
            problems.push("no fusion result at the cut-off".to_owned());
            None
        }
        (Some(_), None) => {
            need("fusion", &mut problems);
            None
        }
    };
    let coverage = match (&m.targets, &rules.final_) {
        (Some(t), Some(f)) => Some(coverage(m, t, f)),
        (None, _) => {
            problems.push("no target coverage at the cut-off".to_owned());
            None
        }
        (Some(_), None) => {
            need("final", &mut problems);
            None
        }
    };
    let robin = robin_check(m, rules.final_.as_ref(), &mut problems);
    MolecularDecision {
        mgmt,
        cnv,
        fusions,
        coverage,
        robin,
        excluded: m.excluded.clone(),
        problems,
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "depths and lengths are far below 2^52"
)]
fn coverage(
    m: &MolecularSnapshot,
    t: &crate::model::snapshot::TargetCoverage,
    rules: &FinalRules,
) -> CoverageDecision {
    let mut depths: Vec<f64> = t.rows.iter().map(|r| r.depth).collect();
    let n = depths.len();
    let mean = if n == 0 {
        0.0
    } else {
        depths.iter().sum::<f64>() / n as f64
    };
    let med = median(&mut depths).unwrap_or(0.0);
    let mut low: Vec<(String, f64)> = t
        .rows
        .iter()
        .filter(|r| r.depth < rules.min_target_depth)
        .map(|r| (r.name.clone(), r.depth))
        .collect();
    low.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let (reads, genome_depth) = match &m.genome {
        Some(g) if !g.rows.is_empty() => {
            let length: u64 = g.rows.iter().map(|r| r.length).sum();
            let weighted: f64 = g.rows.iter().map(|r| r.depth * r.length as f64).sum();
            let depth = if length == 0 {
                None
            } else {
                Some(weighted / length as f64)
            };
            (Some(g.rows.iter().map(|r| r.reads).sum()), depth)
        }
        _ => (None, None),
    };
    CoverageDecision {
        targets: n,
        mean_depth: mean,
        median_depth: med,
        low,
        min_depth: rules.min_target_depth,
        reads,
        genome_depth,
        enrichment: genome_depth.filter(|g| *g > 0.0).map(|g| mean / g),
        file: t
            .source
            .path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned(),
    }
}

/// Implements: SRS-DEC-011
fn robin_check(
    m: &MolecularSnapshot,
    rules: Option<&FinalRules>,
    problems: &mut Vec<String>,
) -> Option<RobinCheck> {
    let Some(r) = &m.robin else {
        problems.push("no ROBIN export (batman_export.json): version and assets unknown".into());
        return None;
    };
    let accepted = rules
        .map(|f| f.robin_versions.as_slice())
        .unwrap_or_default();
    let version_ok = r
        .version
        .as_ref()
        .is_some_and(|v| accepted.iter().any(|a| a == v));
    match &r.version {
        None => problems.push("ROBIN version not recorded by the exporter".into()),
        Some(v) if !version_ok => problems.push(format!(
            "ROBIN {v} is not in [final] robin_versions ({})",
            if accepted.is_empty() {
                "none listed".to_owned()
            } else {
                accepted.join(", ")
            }
        )),
        Some(_) => {}
    }
    if !r.exporter_matches {
        problems.push(format!(
            "the export was written by another exporter (SHA-256 {}); write it with `batman exporter`",
            r.exporter_sha256.get(..12).unwrap_or(&r.exporter_sha256)
        ));
    }
    let a = &r.assets;
    let assets_ok = a.checked && !a.assets.is_empty() && a.assets.iter().all(|x| x.status == "ok");
    if a.manifest.is_none() {
        problems.push("ROBIN assets.json was not found by the exporter".into());
    } else if !a.checked {
        problems.push("ROBIN model assets were not hashed (--no-asset-hashes)".into());
    } else if !assets_ok {
        for x in a.assets.iter().filter(|x| x.status != "ok") {
            problems.push(format!("ROBIN asset {}: {}", x.name, x.status));
        }
    }
    Some(RobinCheck {
        version: r.version.clone(),
        version_ok,
        exporter_matches: r.exporter_matches,
        assets_ok,
        assets: a
            .assets
            .iter()
            .map(|x| format!("{} {}: {}", x.name, x.version, x.status.replace('_', " ")))
            .collect(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{CnvCall, MgmtStatus, mgmt_status};
    use crate::ingest::robin::export::FusionCandidate;
    use crate::model::rules::{CnvRules, FusionRules, MgmtRules};
    use crate::model::snapshot::{ArmValues, CnvSnapshot, GeneValues};

    fn mgmt_rules() -> MgmtRules {
        MgmtRules {
            cutoff_pct: 25.0,
            grey_zone_pct: 5.0,
            min_sites: 50,
            region: None,
            sites: Vec::new(),
            min_site_coverage: 5,
        }
    }

    /// Verifies: SRS-DEC-008
    #[test]
    fn mgmt_status_uses_the_cutoff_grey_zone_and_sites() {
        let r = mgmt_rules();
        assert_eq!(mgmt_status(30.0, Some(136), &r), MgmtStatus::Methylated);
        assert_eq!(mgmt_status(29.9, Some(136), &r), MgmtStatus::Borderline);
        assert_eq!(mgmt_status(20.1, Some(136), &r), MgmtStatus::Borderline);
        assert_eq!(mgmt_status(20.0, Some(136), &r), MgmtStatus::Unmethylated);
        assert_eq!(mgmt_status(60.0, Some(49), &r), MgmtStatus::NotAssessable);
        assert_eq!(mgmt_status(60.0, None, &r), MgmtStatus::NotAssessable);
        let none = MgmtRules {
            grey_zone_pct: 0.0,
            min_sites: 0,
            ..r.clone()
        };
        assert_eq!(mgmt_status(25.0, None, &none), MgmtStatus::Methylated);
        assert_eq!(mgmt_status(24.9, None, &none), MgmtStatus::Unmethylated);
    }

    fn cnv_rules() -> CnvRules {
        CnvRules {
            max_bin_width: 10_000_000,
            require_visual_review: true,
            gain: 0.3,
            loss: -0.3,
            min_arm_fraction: 0.4,
            focal_gain: 1.5,
            focal_loss: -1.0,
            genes: vec!["EGFR".into(), "CDKN2A".into(), "MYCN".into()],
        }
    }

    fn arm(chrom: &str, arm: &str, values: &[f64]) -> ArmValues {
        ArmValues {
            chrom: chrom.into(),
            arm: arm.into(),
            start: 0,
            end: 1,
            values: values.iter().map(|v| Some(*v)).collect(),
        }
    }

    /// Verifies: SRS-DEC-009
    #[test]
    fn arm_and_gene_calls_follow_the_rules() {
        let snap = CnvSnapshot {
            bin_width: 1_000_000,
            variance: None,
            sex_estimate: "XX".into(),
            arms: vec![
                arm("chr1", "p", &[-0.5, -0.6, -0.4, 0.0]),
                arm("chr1", "q", &[0.0, 0.1, -0.1]),
                arm("chr7", "p", &[0.9, 1.0, 0.8]),
                arm("chr7", "q", &[0.9, 0.7, 0.2]),
                arm("chr10", "p", &[-0.9, -0.8]),
                arm("chr10", "q", &[-0.9, -1.0, -0.2]),
                arm("chr19", "p", &[0.0]),
                arm("chr19", "q", &[-0.7, -0.6]),
                arm("chr13", "p", &[]),
                arm("chrX", "p", &[1.0, 1.0]),
                // A few strongly gained bins do not make an arm gain.
                arm("chr2", "q", &[0.29, 0.29, 0.29, 0.9, 0.9]),
            ],
            genes: vec![
                GeneValues {
                    gene: "EGFR".into(),
                    span: Some(("chr7".into(), 55_019_017, 55_211_628)),
                    values: vec![Some(2.4)],
                },
                GeneValues {
                    gene: "CDKN2A".into(),
                    span: Some(("chr9".into(), 21_967_752, 21_995_301)),
                    values: vec![Some(-1.2)],
                },
                GeneValues {
                    gene: "MYCN".into(),
                    span: None,
                    values: vec![],
                },
            ],
            sources: vec![],
        };
        let d = super::cnv(&snap, &cnv_rules());
        assert_eq!(d.events, ["−1p", "+7", "−10", "−19q"]);
        assert_eq!(d.signatures.len(), 4, "{:?}", d.signatures);
        assert!(d.signatures[0].starts_with("+7/−10"));
        assert!(d.signatures[1].starts_with("1p/19q codeletion"));
        assert!(d.signatures[2].starts_with("EGFR high-level gain"));
        assert!(d.signatures[3].starts_with("CDKN2A deep loss"));
        let call = |c: &str, a: &str| {
            d.arms
                .iter()
                .find(|x| x.chrom == c && x.arm == a)
                .unwrap()
                .call
        };
        assert_eq!(call("13", "p"), CnvCall::NotCalled);
        assert_eq!(call("X", "p"), CnvCall::NotCalled);
        assert_eq!(call("2", "q"), CnvCall::Normal);
        assert_eq!(d.genes[2].call, CnvCall::NotCalled);
        let coarse = CnvSnapshot {
            bin_width: 20_000_000,
            ..snap
        };
        let d = super::cnv(&coarse, &cnv_rules());
        assert!(!d.resolution_ok);
        assert!(d.events.is_empty() && d.signatures.is_empty());
    }

    /// Verifies: SRS-DEC-011
    #[test]
    fn robin_version_exporter_and_assets_are_checked() {
        use crate::ingest::robin::export::{Asset, AssetCheck};
        use crate::model::snapshot::{MolecularSnapshot, RobinSnapshot};
        let mut rules = crate::model::rules::tests::rules();
        let none = MolecularSnapshot {
            settle_minutes: 0,
            window_end: "2026-11-04T12:31:02Z".parse().unwrap(),
            mgmt: None,
            mgmt_analyses: 0,
            targets: None,
            genome: None,
            cnv: None,
            fusions: None,
            robin: None,
            export: None,
            excluded: vec![],
        };
        let d = super::decide(&none, &rules);
        let all = d.problems.join("\n");
        for want in [
            "no MGMT",
            "no copy number",
            "no fusion",
            "no target coverage",
            "no ROBIN export",
        ] {
            assert!(all.contains(want), "{want}: {all}");
        }
        let asset = |status: &str| Asset {
            key: "m".into(),
            name: "model.pkl".into(),
            version: "0.5".into(),
            expected_sha256: "a".repeat(64),
            sha256: Some("b".repeat(64)),
            status: status.into(),
        };
        let mut with = none.clone();
        with.robin = Some(RobinSnapshot {
            version: Some("0.6.0".into()),
            exporter_version: "1.0.0".into(),
            exporter_sha256: "c".repeat(64),
            exporter_matches: false,
            python: "3.12".into(),
            exported_at: "2026-11-04T12:40:00Z".parse().unwrap(),
            assets: AssetCheck {
                manifest: Some("0.5".into()),
                checked: true,
                assets: vec![asset("ok"), asset("mismatch")],
            },
        });
        rules.final_ = Some(crate::model::rules::FinalRules {
            settle_minutes: 0,
            min_target_depth: 10.0,
            robin_versions: vec!["0.6.0".into()],
        });
        let d = super::decide(&with, &rules);
        let r = d.robin.as_ref().unwrap();
        assert!(r.version_ok && !r.exporter_matches && !r.assets_ok);
        let all = d.problems.join("\n");
        assert!(all.contains("another exporter"), "{all}");
        assert!(all.contains("model.pkl: mismatch"), "{all}");
        assert!(!all.contains("robin_versions"), "{all}");
        rules.final_.as_mut().unwrap().robin_versions = vec!["0.5.0".into()];
        let all = super::decide(&with, &rules).problems.join("\n");
        assert!(
            all.contains("ROBIN 0.6.0 is not in [final] robin_versions (0.5.0)"),
            "{all}"
        );
    }

    fn cand(g1: &str, g2: &str, reads: u32) -> FusionCandidate {
        FusionCandidate {
            gene1: g1.into(),
            gene2: g2.into(),
            chrom1: "chr4".into(),
            chrom2: "chr4".into(),
            start1: 1_806_000,
            end1: 1_806_960,
            start2: 1_739_000,
            end2: 1_740_142,
            reads,
        }
    }

    /// Verifies: SRS-DEC-010
    #[test]
    fn fusions_need_the_minimum_reads_and_use_hgnc_names() {
        let d = super::fusions(
            "read-grouping",
            &[cand("EGFR", "SEPTIN14", 2), cand("FGFR3", "TACC3", 7)],
            &[
                cand("TACC3", "FGFR3", 9),
                cand("A", "B", 5),
                cand("C", "D", 1),
            ],
            FusionRules { min_reads: 4 },
        );
        assert_eq!(d.reported.len(), 1);
        assert_eq!(d.reported[0].name, "FGFR3::TACC3");
        assert_eq!(
            d.reported[0].location,
            "chr4:1,806,000-1,806,960 · chr4:1,739,000-1,740,142"
        );
        assert_eq!(d.below[0].name, "EGFR::SEPTIN14");
        assert_eq!(
            d.genome_wide
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["A::B"]
        );
    }
}
