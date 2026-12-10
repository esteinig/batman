// SPDX-License-Identifier: AGPL-3.0-or-later
//! MGMT, copy number, fusion and coverage decisions for the final report (plan §4.4 section 3).
//!
//! batman makes these calls itself from ROBIN's values with the laboratory's rules, so every
//! threshold printed is the one applied; ROBIN's own MGMT status is printed beside batman's
//! and a disagreement is flagged. Copy number calls follow ROBIN's arm rule (median beyond the
//! threshold and enough of the arm's bins beyond it) on ROBIN 0.6's log2 track, with ROBIN's
//! fixed calling width, mappability gate and regional (cytoband) analysis.

use serde::{Deserialize, Serialize};

use crate::ingest::robin::export::{Band, FusionCandidate};
use crate::model::rules::{CnvRules, CnvTrack, FinalRules, FusionRules, MgmtRules, Rules};
use crate::model::snapshot::{CnvSnapshot, GeneValues, MolecularSnapshot};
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

/// ROBIN 0.6: arms and whole chromosomes are called on bins averaged up to at least 1 Mb.
pub const CALLING_BIN_WIDTH: u64 = 1_000_000;

/// ROBIN 0.6: an arm or band is assessed only when at least this fraction of its bins is
/// mappable (finite after ROBIN's reference mask).
pub const MIN_MAPPABLE_FRACTION: f64 = 0.4;

/// ROBIN 0.6: a gene's value is the mean of its bins, unless one bin is at least this multiple
/// of the gain threshold from 0 (focal rescue), when it is that bin's value.
pub const FOCAL_RESCUE_MULTIPLE: f64 = 3.0;

/// One chromosome arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmCall {
    /// Chromosome without `chr`, e.g. `7`.
    pub chrom: String,
    /// `p` or `q`.
    pub arm: String,
    /// Median of the calling bins; `None` without enough mappable bins.
    pub median: Option<f64>,
    /// Fraction of calling bins above `gain`.
    pub fraction_gain: f64,
    /// Fraction of calling bins below `loss`.
    pub fraction_loss: f64,
    /// Call.
    pub call: CnvCall,
}

/// A whole-chromosome event: both arms called in the same direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WholeCall {
    /// Chromosome without `chr`.
    pub chrom: String,
    /// Gain or loss.
    pub call: CnvCall,
    /// Mean of the chromosome's calling bins.
    pub mean: f64,
}

/// A run of neighbouring cytobands gained or lost (ROBIN's regional event).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionCall {
    /// Chromosome without `chr`.
    pub chrom: String,
    /// e.g. `chr9 p21.3-p21.1`.
    pub name: String,
    /// Start.
    pub start: u64,
    /// End.
    pub end: u64,
    /// Mean of the band means.
    pub mean: f64,
    /// Gain or loss.
    pub call: CnvCall,
    /// Panel BED genes overlapping it, sorted.
    pub genes: Vec<String>,
}

/// Gene-level copy number call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneLevel {
    /// At or above `focal_gain`.
    HighLevelGain,
    /// At or below `focal_loss`.
    DeepLoss,
    /// Between them.
    NoChange,
    /// No bins with a value, or no call possible.
    NotCalled,
}

impl GeneLevel {
    /// Text on the report.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::HighLevelGain => "high-level gain",
            Self::DeepLoss => "deep loss",
            Self::NoChange => "no change",
            Self::NotCalled => "not called",
        }
    }
}

/// One gene of the panel BED with a high-level gain or deep loss.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneCall {
    /// Gene.
    pub gene: String,
    /// Chromosome without `chr`, for ordering.
    pub chrom: String,
    /// Start in the panel BED.
    pub start: u64,
    /// Position in the panel BED, e.g. `chr7:55,019,017-55,211,628`.
    pub position: String,
    /// ROBIN's gene value: mean of its bins, or the focal bin.
    pub value: Option<f64>,
    /// Call.
    pub call: GeneLevel,
}

/// The copy number decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CnvDecision {
    /// Bin width in base pairs.
    pub bin_width: u64,
    /// Width of the bins arms are called on.
    pub calling_bin_width: u64,
    /// Whether the bin width is within `max_bin_width`.
    pub resolution_ok: bool,
    /// Whether the snapshot has ROBIN's log2 track; without it nothing is called.
    pub track_ok: bool,
    /// ROBIN's sex estimate.
    pub sex_estimate: String,
    /// Variance of ROBIN's analysis.
    pub variance: Option<f64>,
    /// Arms in genome order.
    pub arms: Vec<ArmCall>,
    /// Whole-chromosome events.
    pub whole: Vec<WholeCall>,
    /// Regional (cytoband) events.
    pub regions: Vec<RegionCall>,
    /// Whole-chromosome and arm events, e.g. `+7`, `−10`, `+1q`.
    pub events: Vec<String>,
    /// Recognised combinations, e.g. `+7/−10`, `1p/19q codeletion`, and gene findings.
    pub signatures: Vec<String>,
    /// Genes of the panel BED with a high-level gain or deep loss, in genome order.
    pub genes: Vec<GeneCall>,
    /// Panel genes in gained regions.
    pub genes_gained: usize,
    /// Panel genes in lost regions.
    pub genes_lost: usize,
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
    /// Targets whose depth is outside the range expected from the other targets of their
    /// chromosome, in genome order.
    pub outliers: Vec<CoverageOutlier>,
    /// Chromosomes with fewer than [`MIN_TARGETS_FOR_OUTLIERS`] targets, not assessed.
    pub outliers_skipped: Vec<String>,
    /// Target file used.
    pub file: String,
}

/// Fewest targets on a chromosome for its expected range (ROBIN's report uses 4).
pub const MIN_TARGETS_FOR_OUTLIERS: usize = 4;

/// Width of the expected range in interquartile ranges beyond the quartiles (Tukey's fences, as
/// in ROBIN's report).
pub const OUTLIER_IQR: f64 = 1.5;

/// Higher or lower than expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Above the expected range.
    Higher,
    /// Below the expected range.
    Lower,
}

/// A target whose depth is outside the range expected on its chromosome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverageOutlier {
    /// Target (gene) name.
    pub name: String,
    /// Chromosome.
    pub chrom: String,
    /// Start.
    pub start: u64,
    /// Mean depth.
    pub depth: f64,
    /// Median depth of the targets of its chromosome.
    pub chrom_median: f64,
    /// Expected range: lower fence (not below 0).
    pub low: f64,
    /// Expected range: upper fence.
    pub high: f64,
    /// Higher or lower.
    pub direction: Direction,
}

/// Quantile `q` (0–1) of sorted `v` by linear interpolation (pandas' default).
fn quantile(v: &[f64], q: f64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a few hundred targets")]
    let pos = q * (v.len() - 1) as f64;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "pos is in 0..len"
    )]
    let i = pos.floor() as usize;
    let frac = pos - pos.floor();
    match v.get(i + 1) {
        Some(next) => v[i] + (next - v[i]) * frac,
        None => v[i],
    }
}

/// Targets outside Tukey's fences of the depths on their chromosome, as in ROBIN's report; and
/// the chromosomes with too few targets to tell.
///
/// Implements: SRS-DEC-011
#[must_use]
pub fn coverage_outliers(
    rows: &[crate::ingest::robin::coverage::Target],
) -> (Vec<CoverageOutlier>, Vec<String>) {
    let mut chroms: Vec<&str> = Vec::new();
    for r in rows {
        if !chroms.contains(&r.chrom.as_str()) {
            chroms.push(&r.chrom);
        }
    }
    chroms.sort_by_key(|c| chrom_order(&short_chrom(c)));
    let (mut out, mut skipped) = (Vec::new(), Vec::new());
    for chrom in chroms {
        let on: Vec<_> = rows.iter().filter(|r| r.chrom == chrom).collect();
        if on.len() < MIN_TARGETS_FOR_OUTLIERS {
            skipped.push(chrom.to_owned());
            continue;
        }
        let mut d: Vec<f64> = on.iter().map(|r| r.depth).collect();
        d.sort_by(f64::total_cmp);
        let (q1, q3) = (quantile(&d, 0.25), quantile(&d, 0.75));
        let iqr = q3 - q1;
        let (low, high) = (q1 - OUTLIER_IQR * iqr, q3 + OUTLIER_IQR * iqr);
        let med = quantile(&d, 0.5);
        let mut found: Vec<CoverageOutlier> = on
            .iter()
            .filter_map(|r| {
                let direction = if r.depth > high {
                    Direction::Higher
                } else if r.depth < low {
                    Direction::Lower
                } else {
                    return None;
                };
                Some(CoverageOutlier {
                    name: r.name.clone(),
                    chrom: r.chrom.clone(),
                    start: r.start,
                    depth: r.depth,
                    chrom_median: med,
                    low: low.max(0.0),
                    high,
                    direction,
                })
            })
            .collect();
        found.sort_by_key(|o| o.start);
        out.extend(found);
    }
    (out, skipped)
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

/// ROBIN's coarsening to the calling width: groups of `ceil(calling / bin_width)` bins from the
/// start of the chromosome, the mean of the finite ones each; a trailing partial group is
/// dropped.
fn coarsen(values: &[Option<f64>], bin_width: u64) -> (Vec<Option<f64>>, u64) {
    if bin_width >= CALLING_BIN_WIDTH {
        return (values.to_vec(), bin_width);
    }
    let group = usize::try_from(CALLING_BIN_WIDTH.div_ceil(bin_width.max(1))).unwrap_or(1);
    let whole = values.len() / group * group;
    if whole == 0 {
        return (values.to_vec(), bin_width);
    }
    let out = values[..whole]
        .chunks(group)
        .map(|run| {
            let finite: Vec<f64> = run.iter().flatten().copied().collect();
            #[expect(clippy::cast_precision_loss, reason = "a few bins")]
            let n = finite.len() as f64;
            (!finite.is_empty()).then(|| finite.iter().sum::<f64>() / n)
        })
        .collect();
    (out, bin_width * group as u64)
}

/// ROBIN's bins over `[start, end]`: from `start / width` to `end / width` inclusive, within the
/// track.
fn span_bins(values: &[Option<f64>], start: u64, end: u64, width: u64) -> &[Option<f64>] {
    let Some(last) = values.len().checked_sub(1) else {
        return &[];
    };
    let first = usize::try_from(start / width.max(1)).unwrap_or(usize::MAX);
    let end = usize::try_from(end / width.max(1))
        .unwrap_or(usize::MAX)
        .min(last);
    if first > end {
        return &[];
    }
    &values[first..=end]
}

fn mappable(values: &[Option<f64>]) -> bool {
    fraction(values.iter().flatten().count(), values.len()) >= MIN_MAPPABLE_FRACTION
}

fn mean(values: &[f64]) -> Option<f64> {
    #[expect(clippy::cast_precision_loss, reason = "a few thousand bins")]
    let n = values.len() as f64;
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / n)
}

/// ROBIN's arm rule on one arm: median of the calling bins of its bands, and the fractions
/// beyond the thresholds; not called without enough mappable analysis bins over the arm.
///
/// Implements: SRS-DEC-009
fn arm_call(
    chrom: &str,
    arm: &str,
    bands: &[&Band],
    track: &[Option<f64>],
    coarse: (&[Option<f64>], u64),
    bin_width: u64,
    rules: &CnvRules,
) -> ArmCall {
    let mine: Vec<&&Band> = bands.iter().filter(|b| b.name.starts_with(arm)).collect();
    let span = mine
        .iter()
        .map(|b| (b.start, b.end))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    let supported = span.is_some_and(|(s, e)| mappable(span_bins(track, s, e, bin_width)));
    let mut values: Vec<f64> = mine
        .iter()
        .flat_map(|b| span_bins(coarse.0, b.start, b.end, coarse.1))
        .flatten()
        .copied()
        .collect();
    let n = values.len();
    let fg = fraction(values.iter().filter(|v| **v > rules.gain).count(), n);
    let fl = fraction(values.iter().filter(|v| **v < rules.loss).count(), n);
    let m = median(&mut values).filter(|_| supported);
    let call = match m {
        None => CnvCall::NotCalled,
        Some(m) if m > rules.gain && fg > rules.min_arm_fraction => CnvCall::Gain,
        Some(m) if m < rules.loss && fl > rules.min_arm_fraction => CnvCall::Loss,
        Some(_) => CnvCall::Normal,
    };
    ArmCall {
        chrom: short_chrom(chrom),
        arm: arm.to_owned(),
        median: m,
        fraction_gain: fg,
        fraction_loss: fl,
        call,
    }
}

/// ROBIN's regional analysis of one chromosome: each band's mean on the analysis track (bands
/// over the centromere or with too few mappable bins are not assessed), gain at or above `gain`,
/// loss at or below `loss`; neighbouring bands of the same state merged.
///
/// Implements: SRS-DEC-009
fn regions(
    chrom: &str,
    bands: &[&Band],
    track: &[Option<f64>],
    c: &CnvSnapshot,
    rules: &CnvRules,
    panel: &[GeneValues],
) -> Vec<RegionCall> {
    let cen = c.centromeres.iter().find(|r| r.chrom == chrom);
    let states: Vec<(CnvCall, Option<f64>)> = bands
        .iter()
        .map(|b| {
            if cen.is_some_and(|r| b.start < r.end && b.end > r.start) {
                return (CnvCall::NotCalled, None);
            }
            let bins = span_bins(track, b.start, b.end, c.bin_width);
            let finite: Vec<f64> = bins.iter().flatten().copied().collect();
            match mean(&finite) {
                Some(m) if mappable(bins) => (
                    if m >= rules.gain {
                        CnvCall::Gain
                    } else if m <= rules.loss {
                        CnvCall::Loss
                    } else {
                        CnvCall::Normal
                    },
                    Some(m),
                ),
                _ => (CnvCall::NotCalled, None),
            }
        })
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bands.len() {
        let state = states[i].0;
        let mut j = i;
        while j + 1 < bands.len() && states[j + 1].0 == state {
            j += 1;
        }
        if matches!(state, CnvCall::Gain | CnvCall::Loss) {
            let means: Vec<f64> = states[i..=j].iter().filter_map(|s| s.1).collect();
            let (start, end) = (bands[i].start, bands[j].end);
            let mut genes: Vec<String> = panel
                .iter()
                .filter_map(|g| {
                    let (gc, gs, ge) = g.span.as_ref()?;
                    (gc == chrom && *gs <= end && *ge >= start).then(|| g.gene.clone())
                })
                .collect();
            genes.sort();
            genes.dedup();
            out.push(RegionCall {
                chrom: short_chrom(chrom),
                name: format!("{chrom} {}-{}", bands[i].name, bands[j].name),
                start,
                end,
                mean: mean(&means).unwrap_or(f64::NAN),
                call: state,
                genes,
            });
        }
        i = j + 1;
    }
    out
}

/// ROBIN's gene value: the mean of the finite bins over the gene, or the most extreme bin when
/// one is at least `FOCAL_RESCUE_MULTIPLE` × `gain` from 0.
fn gene_value(values: &[Option<f64>], rules: &CnvRules) -> Option<f64> {
    let finite: Vec<f64> = values.iter().flatten().copied().collect();
    let rescue = FOCAL_RESCUE_MULTIPLE * rules.gain.abs();
    finite
        .iter()
        .copied()
        .filter(|v| v.abs() >= rescue)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
        .or_else(|| mean(&finite))
}

fn gene_level(v: Option<f64>, rules: &CnvRules) -> GeneLevel {
    match v {
        None => GeneLevel::NotCalled,
        Some(v) if v >= rules.focal_gain => GeneLevel::HighLevelGain,
        Some(v) if v <= rules.focal_loss => GeneLevel::DeepLoss,
        Some(_) => GeneLevel::NoChange,
    }
}

fn chrom_order(chrom: &str) -> (u32, String) {
    match chrom.parse::<u32>() {
        Ok(n) => (n, String::new()),
        Err(_) => (u32::MAX, chrom.to_owned()),
    }
}

fn is_male(sex: &str) -> bool {
    matches!(
        sex.trim().to_ascii_uppercase().as_str(),
        "XY" | "MALE" | "M"
    )
}

/// The panel BED genes with a high-level gain or deep loss, in genome order.
fn high_level_genes(c: &CnvSnapshot, rules: &CnvRules, ok: bool) -> Vec<GeneCall> {
    let mut genes: Vec<GeneCall> = c
        .genes
        .iter()
        .filter(|_| ok)
        .filter_map(|g| {
            let (chrom, start, end) = g.span.clone()?;
            let value = gene_value(&g.values, rules);
            let call = gene_level(value, rules);
            matches!(call, GeneLevel::HighLevelGain | GeneLevel::DeepLoss).then(|| GeneCall {
                gene: g.gene.clone(),
                position: format!("{chrom}:{}-{}", thousands(start), thousands(end)),
                chrom: short_chrom(&chrom),
                start,
                value,
                call,
            })
        })
        .collect();
    genes.sort_by(|a, b| {
        chrom_order(&a.chrom)
            .cmp(&chrom_order(&b.chrom))
            .then(a.start.cmp(&b.start))
    });
    genes
}

/// `+7`, `−10`, `+1q`: whole-chromosome events, then arm events of the other chromosomes.
fn events_of(arms: &[ArmCall], whole: &[WholeCall]) -> Vec<String> {
    let sign = |c: CnvCall| if c == CnvCall::Gain { "+" } else { "−" };
    let mut events = Vec::new();
    for a in arms {
        if let Some(w) = whole.iter().find(|w| w.chrom == a.chrom) {
            if a.arm == "p" {
                events.push(format!("{}{}", sign(w.call), w.chrom));
            }
        } else if matches!(a.call, CnvCall::Gain | CnvCall::Loss) {
            events.push(format!("{}{}{}", sign(a.call), a.chrom, a.arm));
        }
    }
    events
}

/// Copy number calls for a snapshot, as ROBIN 0.6 makes them: arms and whole chromosomes on
/// the log2 track averaged up to 1 Mb, regional events on cytobands, and the high-level gains
/// and deep losses of the panel BED genes.
///
/// Implements: SRS-DEC-009
#[must_use]
pub fn cnv(c: &CnvSnapshot, rules: &CnvRules) -> CnvDecision {
    let resolution_ok = c.bin_width <= rules.max_bin_width;
    let track_ok = c.track == CnvTrack::Log2 && !c.chromosomes.is_empty();
    let ok = resolution_ok && track_ok;
    let mut chroms: Vec<&String> = c
        .chromosomes
        .keys()
        .filter(|k| {
            let s = short_chrom(k);
            s.parse::<u32>().is_ok() || s == "X" || (s == "Y" && !is_male(&c.sex_estimate))
        })
        .collect();
    chroms.sort_by_key(|k| chrom_order(&short_chrom(k)));
    let (mut arms, mut whole, mut regional) = (Vec::new(), Vec::new(), Vec::new());
    let mut calling_bin_width = c.bin_width.max(CALLING_BIN_WIDTH);
    for chrom in chroms.iter().filter(|_| ok) {
        let track = &c.chromosomes[*chrom];
        let bands: Vec<&Band> = c.bands.iter().filter(|b| &b.chrom == *chrom).collect();
        let (coarse, width) = coarsen(track, c.bin_width);
        calling_bin_width = width;
        let p = arm_call(
            chrom,
            "p",
            &bands,
            track,
            (&coarse, width),
            c.bin_width,
            rules,
        );
        let q = arm_call(
            chrom,
            "q",
            &bands,
            track,
            (&coarse, width),
            c.bin_width,
            rules,
        );
        if matches!(p.call, CnvCall::Gain | CnvCall::Loss) && p.call == q.call {
            let finite: Vec<f64> = coarse.iter().flatten().copied().collect();
            whole.push(WholeCall {
                chrom: short_chrom(chrom),
                call: p.call,
                mean: mean(&finite).unwrap_or(f64::NAN),
            });
        }
        regional.extend(regions(chrom, &bands, track, c, rules, &c.genes));
        arms.push(p);
        arms.push(q);
    }
    let events = events_of(&arms, &whole);
    let has = |e: &str| events.iter().any(|x| x == e);
    let arm_is = |chrom: &str, arm: &str, call: CnvCall| {
        arms.iter()
            .any(|a| a.chrom == chrom && a.arm == arm && a.call == call)
    };
    let mut signatures = Vec::new();
    if has("+7") && has("−10") {
        signatures.push("+7/−10 (gain of chromosome 7 and loss of chromosome 10)".to_owned());
    }
    if arm_is("1", "p", CnvCall::Loss) && arm_is("19", "q", CnvCall::Loss) {
        signatures.push("1p/19q codeletion (whole-arm losses of 1p and 19q)".to_owned());
    }
    let genes = high_level_genes(c, rules, ok);
    for g in &genes {
        signatures.push(match g.call {
            GeneLevel::HighLevelGain => {
                format!("{} high-level gain (possible amplification)", g.gene)
            }
            _ => format!("{} deep loss (possible homozygous deletion)", g.gene),
        });
    }
    let count = |call: CnvCall| {
        let mut all: Vec<&String> = regional
            .iter()
            .filter(|r| r.call == call)
            .flat_map(|r| &r.genes)
            .collect();
        all.sort();
        all.dedup();
        all.len()
    };
    CnvDecision {
        bin_width: c.bin_width,
        calling_bin_width,
        resolution_ok,
        track_ok,
        sex_estimate: c.sex_estimate.clone(),
        variance: c.variance,
        genes_gained: count(CnvCall::Gain),
        genes_lost: count(CnvCall::Loss),
        arms,
        whole,
        regions: regional,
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
            if !d.track_ok {
                problems.push(
                    "copy number: the export has no ROBIN CNV.npy and CNV2.npy (exporter 1.0); export again with this batman's exporter".to_owned(),
                );
            } else if !d.resolution_ok {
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
    let (outliers, outliers_skipped) = coverage_outliers(&t.rows);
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
        outliers,
        outliers_skipped,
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
    use super::{
        CnvCall, Direction, GeneLevel, MgmtStatus, arm_call, coarsen, coverage_outliers,
        gene_level, gene_value, mgmt_status, quantile, span_bins,
    };
    use crate::ingest::robin::export::{Band, FusionCandidate};
    use crate::model::rules::{CnvRules, CnvTrack, FusionRules, MgmtRules};
    use crate::model::snapshot::{CnvSnapshot, GeneValues};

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
            focal_loss: -1.5,
            genes: vec![],
        }
    }

    fn band(chrom: &str, start: u64, end: u64, name: &str) -> Band {
        Band {
            chrom: chrom.into(),
            start,
            end,
            name: name.into(),
        }
    }

    /// A 20-bin chromosome of 1 Mb bins with `p` over bins 0–9 and `q` over 10–19 in two bands
    /// each.
    fn chrom(name: &str, bins: Vec<Option<f64>>) -> (String, Vec<Option<f64>>, Vec<Band>) {
        let bands = vec![
            band(name, 0, 4_999_999, "p2"),
            band(name, 5_000_000, 9_999_999, "p1"),
            band(name, 10_000_000, 14_999_999, "q1"),
            band(name, 15_000_000, 19_999_999, "q2"),
        ];
        (name.into(), bins, bands)
    }

    fn flat(v: f64) -> Vec<Option<f64>> {
        vec![Some(v); 20]
    }

    fn snapshot(
        chroms: Vec<(String, Vec<Option<f64>>, Vec<Band>)>,
        genes: Vec<GeneValues>,
    ) -> CnvSnapshot {
        let mut bands = Vec::new();
        let mut map = std::collections::BTreeMap::new();
        for (name, bins, b) in chroms {
            map.insert(name, bins);
            bands.extend(b);
        }
        CnvSnapshot {
            bin_width: 1_000_000,
            variance: Some(0.01),
            sex_estimate: "XY".into(),
            track: CnvTrack::Log2,
            reference_mask: true,
            arms: vec![],
            genes,
            chromosomes: map,
            bands,
            centromeres: vec![],
            sources: vec![],
        }
    }

    /// Verifies: SRS-DEC-009
    #[test]
    fn whole_chromosome_arm_regional_and_gene_calls_follow_robin() {
        let mut one = flat(0.0);
        for v in &mut one[..10] {
            *v = Some(-0.6);
        }
        let mut nine = flat(0.0);
        nine[3] = Some(-3.0); // CDKN2A: a single deep bin
        let mut nineteen = flat(0.0);
        for v in &mut nineteen[10..] {
            *v = Some(-0.7);
        }
        let mut twentyone = vec![None; 20];
        for v in &mut twentyone[2..5] {
            *v = Some(0.45); // three residual mappable bins of ten on the p arm
        }
        for v in &mut twentyone[10..] {
            *v = Some(0.0);
        }
        let gene = |name: &str, chrom: &str, start: u64, values: Vec<Option<f64>>| GeneValues {
            gene: name.into(),
            span: Some((chrom.into(), start, start + 100_000)),
            values,
        };
        let snap = snapshot(
            vec![
                chrom("chr1", one),
                chrom("chr7", flat(0.58)),
                chrom("chr9", nine),
                chrom("chr10", flat(-1.0)),
                chrom("chr19", nineteen),
                chrom("chr21", twentyone),
                chrom("chrY", flat(-1.0)),
            ],
            vec![
                gene("EGFR", "chr7", 3_000_000, vec![Some(2.7)]),
                gene("CDKN2A", "chr9", 3_000_000, vec![Some(-3.0)]),
                gene("PTEN", "chr10", 8_000_000, vec![Some(-1.0)]),
                gene("MET", "chr7", 12_000_000, vec![Some(0.6)]),
            ],
        );
        let d = super::cnv(&snap, &cnv_rules());
        assert!(d.track_ok && d.resolution_ok);
        assert_eq!(d.events, ["−1p", "+7", "−10", "−19q"]);
        assert_eq!(
            d.whole
                .iter()
                .map(|w| (w.chrom.as_str(), w.call))
                .collect::<Vec<_>>(),
            [("7", CnvCall::Gain), ("10", CnvCall::Loss)]
        );
        assert!((d.whole[0].mean - 0.58).abs() < 1e-9);
        let call = |c: &str, a: &str| {
            d.arms
                .iter()
                .find(|x| x.chrom == c && x.arm == a)
                .unwrap()
                .call
        };
        // 21p: 3 of 10 bins mappable, below ROBIN's 40 % gate: not called.
        assert_eq!(call("21", "p"), CnvCall::NotCalled);
        assert_eq!(call("21", "q"), CnvCall::Normal);
        // Y of a male sample is not called.
        assert!(d.arms.iter().all(|a| a.chrom != "Y"));
        // Regional: 1p and 19q merged across their two bands; chr9 p2 band mean (−3 + 0×4)/5.
        let regions: Vec<(&str, CnvCall)> = d
            .regions
            .iter()
            .map(|r| (r.name.as_str(), r.call))
            .collect();
        assert!(
            regions.contains(&("chr1 p2-p1", CnvCall::Loss)),
            "{regions:?}"
        );
        assert!(
            regions.contains(&("chr7 p2-q2", CnvCall::Gain)),
            "{regions:?}"
        );
        assert!(
            regions.contains(&("chr9 p2-p2", CnvCall::Loss)),
            "{regions:?}"
        );
        let r7 = d.regions.iter().find(|r| r.chrom == "7").unwrap();
        assert_eq!(r7.genes, ["EGFR", "MET"]);
        assert_eq!((d.genes_gained, d.genes_lost), (2, 2));
        // Only high-level gains and deep losses are in the gene table: not PTEN (−1.0) or MET.
        assert_eq!(
            d.genes
                .iter()
                .map(|g| (g.gene.as_str(), g.call))
                .collect::<Vec<_>>(),
            [
                ("EGFR", GeneLevel::HighLevelGain),
                ("CDKN2A", GeneLevel::DeepLoss)
            ]
        );
        assert!(d.signatures.iter().any(|s| s.starts_with("+7/−10")));
        assert!(
            d.signatures
                .iter()
                .any(|s| s.starts_with("1p/19q codeletion"))
        );
        assert_nothing_called_when_coarse_or_without_the_log2_track(snap);
    }

    fn assert_nothing_called_when_coarse_or_without_the_log2_track(snap: CnvSnapshot) {
        let coarse = CnvSnapshot {
            bin_width: 20_000_000,
            ..snap.clone()
        };
        let d = super::cnv(&coarse, &cnv_rules());
        assert!(!d.resolution_ok && d.events.is_empty() && d.genes.is_empty());
        let old = CnvSnapshot {
            track: CnvTrack::Difference,
            ..snap
        };
        let d = super::cnv(&old, &cnv_rules());
        assert!(!d.track_ok && d.events.is_empty() && d.regions.is_empty());
    }

    /// Verifies: SRS-DEC-009
    #[test]
    fn sparse_arms_are_not_called_and_bins_are_averaged_to_1_mb() {
        let rules = cnv_rules();
        let bands = [
            band("chr21", 0, 9_999_999, "p1"),
            band("chr21", 10_000_000, 19_999_999, "q1"),
        ];
        let refs: Vec<&Band> = bands.iter().collect();
        // Three residual bins at +0.45 of ten (30 % mappable): not called.
        let mut track = vec![None; 20];
        for v in &mut track[2..5] {
            *v = Some(0.45);
        }
        let arm = arm_call(
            "chr21",
            "p",
            &refs,
            &track,
            (&track, 1_000_000),
            1_000_000,
            &rules,
        );
        assert_eq!(arm.call, CnvCall::NotCalled);
        assert!(arm.median.is_none());
        // ROBIN's coarsening: groups from the chromosome start, trailing partial group dropped.
        let bins: Vec<Option<f64>> = [0.4, 0.1, 0.4, 0.1, 0.4].iter().map(|x| Some(*x)).collect();
        let (coarse, width) = coarsen(&bins, 500_000);
        assert_eq!(width, 1_000_000);
        assert_eq!(coarse.len(), 2);
        assert!((coarse[0].unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(
            coarsen(&[Some(1.0), None, None, None], 500_000).0,
            [Some(1.0), None]
        );
        // ROBIN's gene value: mean, or a focal bin at least 3 × 0.3 from 0.
        assert!((gene_value(&[Some(0.2), Some(0.4)], &rules).unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(
            gene_value(&[Some(0.1), Some(-2.0), Some(1.0)], &rules),
            Some(-2.0)
        );
        assert_eq!(gene_level(Some(1.5), &rules), GeneLevel::HighLevelGain);
        assert_eq!(gene_level(Some(-1.0), &rules), GeneLevel::NoChange);
        assert_eq!(
            span_bins(&[Some(1.0); 5], 1_500_000, 9_000_000, 1_000_000).len(),
            4
        );
    }

    /// Verifies: SRS-DEC-011
    #[test]
    fn coverage_outliers_follow_robins_per_chromosome_fences() {
        use crate::ingest::robin::coverage::Target;
        let t = |chrom: &str, name: &str, start: u64, depth: f64| Target {
            name: name.into(),
            chrom: chrom.into(),
            start,
            end: start + 1000,
            depth,
        };
        let rows = [
            t("chr7", "EGFR", 55, 118.4),
            t("chr7", "CDK6", 92, 61.2),
            t("chr7", "MET", 116, 58.9),
            t("chr7", "KIAA1549", 138, 63.0),
            t("chr7", "BRAF", 140, 60.4),
            t("chr9", "CDKN2A", 21, 6.2),
            t("chr9", "PTCH1", 95, 40.6),
            t("chr9", "ABL1", 130, 41.9),
            t("chr9", "TSC1", 132, 42.7),
            t("chr10", "PTEN", 87, 24.9),
        ];
        let (out, skipped) = coverage_outliers(&rows);
        assert_eq!(skipped, ["chr10"]);
        assert_eq!(
            out.iter()
                .map(|o| (o.name.as_str(), o.direction))
                .collect::<Vec<_>>(),
            [("EGFR", Direction::Higher), ("CDKN2A", Direction::Lower)]
        );
        // pandas: chr7 depths 58.9, 60.4, 61.2, 63.0, 118.4 have Q1 60.4 and Q3 63.0.
        assert!((out[0].high - (63.0 + 1.5 * 2.6)).abs() < 1e-9);
        assert!((out[0].chrom_median - 61.2).abs() < 1e-9);
        assert!((quantile(&[1.0, 2.0, 3.0, 4.0], 0.25) - 1.75).abs() < 1e-9);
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
