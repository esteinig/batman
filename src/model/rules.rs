// SPDX-License-Identifier: AGPL-3.0-or-later
//! Decision rules (`rules.toml`): panel check, time points, gates, tiers, stability and
//! concordance. Owned by the laboratory's validation lead; every value printed on a report
//! comes from the hashed file in force, never from code defaults.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::ClassifierId;
use crate::model::profile::Profile;
use crate::model::provenance::InputFile;
use crate::snapshot::timepoint::Timepoint;

/// Contents of `rules.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Version of this rules file, e.g. `2026.1`. A version containing `draft` is a draft.
    pub version: String,
    /// The assay these rules are for (default: CNS methylation).
    #[serde(default)]
    pub profile: Profile,
    /// Who approved this rules file; must be set for a non-draft report.
    #[serde(default)]
    pub approved_by: String,
    /// `false` suspends automated tiering: the reviewer must set the tier by hand (7.4.1.5).
    pub auto_tier: bool,
    /// ROBIN panel the run must have used (`analysis_panel` in `master.csv`).
    pub expected_panel: String,
    /// SHA-256 of the deployed panel BED (`rCNS2_panel_name_uniq.bed`).
    pub panel_bed_sha256: String,
    /// Report time points after T0.
    pub timepoints: Timepoints,
    /// Rules per classifier: every classifier the profile counts, and any it shows for
    /// information.
    pub classifier: BTreeMap<ClassifierId, ClassifierRules>,
    /// Specimen checks (acute leukaemia: the blast percentage below which page 1 carries a
    /// caution).
    #[serde(default)]
    pub specimen: Option<SpecimenRules>,
    /// Cross-classifier integration.
    pub integrate: IntegrateRules,
    /// MGMT rules; a final report cannot be issued without them.
    #[serde(default)]
    pub mgmt: Option<MgmtRules>,
    /// Copy number rules; a final report cannot be issued without them.
    #[serde(default)]
    pub cnv: Option<CnvRules>,
    /// Fusion rules; a final report cannot be issued without them.
    #[serde(default)]
    pub fusion: Option<FusionRules>,
    /// Final report rules; a final report cannot be issued without them.
    #[serde(default, rename = "final")]
    pub final_: Option<FinalRules>,
    /// Rules for issuing a report; `authorise` refuses without them.
    #[serde(default)]
    pub issue: Option<IssueRules>,
}

/// `[issue]`: what `authorise` requires beyond the decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueRules {
    /// Longest time from the data cut-off to authorisation, in minutes. A provisional result
    /// authorised later than this is stale: newer data exist and a later time point should be
    /// reported instead.
    pub max_age_minutes: u32,
}

/// `[specimen]`: checks on the specimen from the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecimenRules {
    /// Blast percentage (from the request) below which the result carries a caution that a
    /// low blast count can give a class resembling normal blood or a wrong class (0–100).
    pub min_blast_pct: u8,
}

/// Report time points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timepoints {
    /// Provisional intraoperative time points, e.g. `["1h", "2h", "4h"]`.
    pub provisional: Vec<String>,
    /// Optional interim time points.
    #[serde(default)]
    pub interim: Vec<String>,
    /// Final report time point.
    #[serde(rename = "final")]
    pub final_: String,
    /// Validation replay time points, used by `batman replay` when `--at` is not given, e.g.
    /// `["30m", "1h", "2h", "4h", "8h", "12h", "24h"]`.
    #[serde(default)]
    pub replay: Vec<String>,
}

/// Thresholds for one classifier (scores on the 0–100 scale).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassifierRules {
    /// Top score at or above which the tier is high.
    pub tier_high: f64,
    /// Top score at or above which the tier is medium.
    pub tier_medium: f64,
    /// Minimum `number_probes` (CpG sites) for a result to pass the data gate.
    #[serde(default)]
    pub min_probes: u64,
    /// Minimum consecutive updates with the same top class.
    pub min_stable_updates: u32,
    /// Minimum minutes the top class has been unchanged.
    pub min_stable_minutes: u32,
}

/// Level at which classifier calls are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareLevel {
    /// Compare CNS5 families.
    Family,
    /// Compare CNS5 types.
    Type,
}

/// Cross-classifier integration rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegrateRules {
    /// Minimum number of high, stable classifiers in one class for a concordant call.
    pub concordant_min_high: u32,
    /// Level of comparison.
    pub level: CompareLevel,
    /// A high, stable classifier in another class makes the result discordant.
    pub discordant_if_high_in_other_family: bool,
}

/// MGMT promoter methylation rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MgmtRules {
    /// Methylation cut-off (%).
    pub cutoff_pct: f64,
    /// Borderline zone around the cut-off (± %).
    pub grey_zone_pct: f64,
    /// Minimum CpG sites used.
    #[serde(default)]
    pub min_sites: u64,
    /// The promoter CpG island window drawn CpG by CpG and strand by strand on the final
    /// report, `chrom:start-end` (1-based, inclusive, the reference ROBIN aligns to), at most
    /// 20 kb. Without it the figure is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// CpGs numbered 1, 2, … on the figure: the 1-based position of the C on the + strand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<u64>,
    /// Fewest reads at a CpG on one strand for its methylation to be drawn as measured; fewer
    /// are drawn hollow.
    #[serde(default = "default_site_coverage")]
    pub min_site_coverage: u32,
}

fn default_site_coverage() -> u32 {
    5
}

/// Largest MGMT window, bp.
pub const MAX_MGMT_REGION: u64 = 20_000;

/// A genomic window, 1-based and inclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    /// Chromosome, e.g. `chr10`.
    pub chrom: String,
    /// First base.
    pub start: u64,
    /// Last base.
    pub end: u64,
}

impl Region {
    /// Parses `chrom:start-end` (commas allowed in the numbers).
    ///
    /// # Errors
    ///
    /// A message if the form is wrong or `start` is after `end`.
    pub fn parse(s: &str) -> std::result::Result<Self, String> {
        let bad = || format!("{s:?} is not chrom:start-end");
        let (chrom, span) = s.trim().split_once(':').ok_or_else(bad)?;
        let (a, b) = span.split_once('-').ok_or_else(bad)?;
        let num = |x: &str| x.replace(',', "").trim().parse::<u64>().map_err(|_| bad());
        let (start, end) = (num(a)?, num(b)?);
        if chrom.is_empty() || start == 0 || start > end {
            return Err(bad());
        }
        Ok(Self {
            chrom: chrom.to_owned(),
            start,
            end,
        })
    }

    /// Length in bp.
    #[must_use]
    pub fn bp(&self) -> u64 {
        self.end - self.start + 1
    }

    /// Whether 1-based `pos` is inside.
    #[must_use]
    pub fn contains(&self, pos: u64) -> bool {
        (self.start..=self.end).contains(&pos)
    }
}

impl MgmtRules {
    /// The figure's window, if set and valid.
    #[must_use]
    pub fn window(&self) -> Option<Region> {
        self.region.as_deref().and_then(|r| Region::parse(r).ok())
    }
}

/// The copy number track the `[cnv]` thresholds apply to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CnvTrack {
    /// log2(ploidy / expected copy number) from `CNV.npy`, masked where `CNV2.npy` (the
    /// reference) is not mappable: the track ROBIN 0.6 calls arm changes on (0 = expected,
    /// one-copy gain of a diploid region +0.58, one-copy loss −1).
    Log2,
    /// `CNV3.npy`, sample minus reference in copy number units (moving average): the track
    /// batman 0.6 called on. ±0.3 on it is about +0.20/−0.23 on the log2 track of a diploid
    /// region, so ROBIN's ±0.3 thresholds call more on it than ROBIN does.
    #[default]
    Difference,
}

impl CnvTrack {
    /// Text on the report.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Log2 => "log2(ploidy / expected copy number), ROBIN's CNV.npy masked by CNV2.npy",
            Self::Difference => "sample minus reference in copies, ROBIN's CNV3.npy",
        }
    }
}

fn default_min_mappable_fraction() -> f64 {
    0.4
}

fn default_min_calling_bin_width() -> u64 {
    1_000_000
}

/// Copy number rules, on the scale of `track` (0 is the expected copy number).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnvRules {
    /// The track the thresholds apply to; `difference` when not set (batman 0.6).
    #[serde(default)]
    pub track: CnvTrack,
    /// Largest bin width (bp) accepted.
    pub max_bin_width: u64,
    /// Arms are called on bins averaged up to at least this width (bp); ROBIN uses 1 Mb.
    #[serde(default = "default_min_calling_bin_width")]
    pub min_calling_bin_width: u64,
    /// An arm is called only when at least this fraction (0–1) of its bins is mappable
    /// (finite, and mappable in ROBIN's reference when the export has it); ROBIN uses 0.4.
    /// Short and mostly unmappable arms (13p, 14p, 15p, 21p, 22p) are otherwise called on a few
    /// residual bins.
    #[serde(default = "default_min_mappable_fraction")]
    pub min_mappable_fraction: f64,
    /// CNV findings need visual review before reporting (`cnv_reviewed` in `review.toml`).
    pub require_visual_review: bool,
    /// An arm whose median is above this, with enough bins above it, is gained.
    pub gain: f64,
    /// An arm whose median is below this, with enough bins below it, is lost.
    pub loss: f64,
    /// Fraction of an arm's bins that must be beyond the threshold (0–1).
    pub min_arm_fraction: f64,
    /// A gene whose median is at or above this is reported as a high-level gain.
    pub focal_gain: f64,
    /// A gene whose median is at or below this is reported as a deep loss.
    pub focal_loss: f64,
    /// No longer used: every gene of the panel BED is assessed and the changed ones listed.
    /// Accepted so that rules files of batman 0.6 still load; `batman check` warns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genes: Vec<String>,
}

/// Fusion rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FusionRules {
    /// Fewest supporting reads for a fusion to be reported.
    pub min_reads: u32,
}

/// `[final]`: what a final report needs beyond the classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinalRules {
    /// MGMT, copy number, fusion and coverage files written up to this many minutes after the
    /// data cut-off are taken as the results at the cut-off (ROBIN writes them after it has
    /// analysed the data); files written later are not used.
    pub settle_minutes: u32,
    /// Panel targets below this mean depth are listed as low coverage.
    pub min_target_depth: f64,
    /// ROBIN versions the rules were validated with; another version refuses a final report.
    pub robin_versions: Vec<String>,
}

/// A configuration file together with the record of the bytes it was parsed from.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    /// The parsed content.
    pub value: T,
    /// Path, size, modification time and SHA-256 of the file.
    pub source: InputFile,
}

/// Severity of a configuration finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Acceptable for draft reports only.
    Warning,
    /// The configuration cannot be used.
    Error,
}

/// One finding from validating a configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// How serious it is.
    pub severity: Severity,
    /// What was found.
    pub message: String,
}

impl Finding {
    pub(crate) fn error(message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            message: message.into(),
        }
    }

    pub(crate) fn warning(message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            message: message.into(),
        }
    }
}

impl Rules {
    /// Reads and parses `rules.toml`. Unknown keys are rejected.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Config`] if it does not parse or
    /// [`Rules::validate`] reports an error.
    ///
    /// Implements: SRS-CFG-001
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let loaded = Self::parse_file(path)?;
        if let Some(finding) = loaded
            .value
            .validate()
            .into_iter()
            .find(|f| f.severity == Severity::Error)
        {
            return Err(Error::config(path, finding.message));
        }
        Ok(loaded)
    }

    /// Reads and parses `rules.toml` without [`Rules::validate`]; for `config-check`, which
    /// reports every finding.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Config`] if it does not parse.
    ///
    /// Implements: SRS-CFG-001
    pub fn parse_file(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::config(path, "rules file is not valid UTF-8"))?;
        let value: Self = toml::from_str(&text).map_err(|e| Error::config(path, e.to_string()))?;
        Ok(Loaded { value, source })
    }

    /// Checks values that the parser cannot: ranges, ordering, hashes and time points.
    ///
    /// Errors make the file unusable. Warnings (draft version, no approver, placeholder data
    /// gates) are acceptable for draft reports only.
    ///
    /// Implements: SRS-CFG-001
    #[must_use]
    pub fn validate(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        if self.version.trim().is_empty() {
            findings.push(Finding::error("version is empty"));
        }
        if self.expected_panel.trim().is_empty() {
            findings.push(Finding::error("expected_panel is empty"));
        }
        if !is_sha256(&self.panel_bed_sha256) {
            findings.push(Finding::error(format!(
                "panel_bed_sha256 {:?} is not a SHA-256 (64 hex digits)",
                self.panel_bed_sha256
            )));
        }
        validate_profile(self, &mut findings);
        for (id, rules) in &self.classifier {
            validate_classifier(*id, rules, &mut findings);
        }
        if self.integrate.concordant_min_high == 0 {
            findings.push(Finding::error(
                "integrate.concordant_min_high must be at least 1",
            ));
        }
        let all_timepoints = self
            .timepoints
            .provisional
            .iter()
            .chain(&self.timepoints.interim)
            .chain(std::iter::once(&self.timepoints.final_))
            .chain(&self.timepoints.replay);
        for tp in all_timepoints {
            if let Err(e) = tp.parse::<Timepoint>() {
                findings.push(Finding::error(format!("timepoints: {e}")));
            }
        }
        if !self.is_approved() {
            findings.push(Finding::warning(format!(
                "rules version {:?} is not approved (approved_by empty or version is a draft): draft reports only",
                self.version
            )));
        }
        if !self.auto_tier {
            findings.push(Finding::warning(
                "auto_tier = false: the reviewer must set every tier by hand",
            ));
        }
        match self.issue {
            None => findings.push(Finding::warning(
                "[issue] max_age_minutes is not set: reports cannot be authorised",
            )),
            Some(IssueRules { max_age_minutes: 0 }) => {
                findings.push(Finding::error("[issue] max_age_minutes must be at least 1"));
            }
            Some(_) => {}
        }
        if self.profile.has_final_report() {
            validate_final(self, &mut findings);
        }
        findings
    }

    /// The configured classifiers in report order: those the profile counts first, then any
    /// shown for information.
    #[must_use]
    pub fn classifier_ids(&self) -> Vec<ClassifierId> {
        let counted = self.profile.counted();
        counted
            .iter()
            .copied()
            .filter(|id| self.classifier.contains_key(id))
            .chain(
                ClassifierId::KNOWN
                    .into_iter()
                    .filter(|id| !counted.contains(id) && self.classifier.contains_key(id)),
            )
            .collect()
    }

    /// Whether `id` counts towards the call (otherwise it is shown for information only).
    #[must_use]
    pub fn counts(&self, id: ClassifierId) -> bool {
        self.profile.counts(id)
    }

    /// Whether the rules may be used for non-draft reports: `approved_by` is set and the
    /// version is not a draft.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        !self.approved_by.trim().is_empty() && !self.version.to_ascii_lowercase().contains("draft")
    }

    /// Rules for one classifier; always present in rules that passed [`Rules::validate`].
    #[must_use]
    pub fn for_classifier(&self, id: ClassifierId) -> Option<&ClassifierRules> {
        self.classifier.get(&id)
    }
}

/// Checks the classifiers and specimen rules against the profile.
///
/// Implements: SRS-PRF-001
fn validate_profile(rules: &Rules, findings: &mut Vec<Finding>) {
    let profile = rules.profile;
    for id in profile.counted() {
        if !rules.classifier.contains_key(id) {
            findings.push(Finding::error(format!("[classifier.{id}] is missing")));
        }
    }
    for id in rules.classifier.keys() {
        if !profile.allows(*id) {
            findings.push(Finding::error(format!(
                "[classifier.{id}] is not allowed in the {profile} profile"
            )));
        }
    }
    if profile.single_evidence() && rules.integrate.concordant_min_high != 1 {
        findings.push(Finding::error(format!(
            "integrate.concordant_min_high must be 1 in the {profile} profile, which has one classifier"
        )));
    }
    match (profile.has_lineage(), &rules.specimen) {
        (true, None) => findings.push(Finding::error(format!(
            "[specimen] min_blast_pct is missing: the {profile} profile needs it"
        ))),
        (true, Some(s)) if s.min_blast_pct > 100 => {
            findings.push(Finding::error(
                "[specimen] min_blast_pct must be between 0 and 100",
            ));
        }
        (false, Some(_)) => findings.push(Finding::error(format!(
            "[specimen] is not used in the {profile} profile"
        ))),
        _ => {}
    }
    if !profile.has_final_report()
        && (rules.mgmt.is_some()
            || rules.cnv.is_some()
            || rules.fusion.is_some()
            || rules.final_.is_some())
    {
        findings.push(Finding::error(format!(
            "[mgmt], [cnv], [fusion] and [final] are not used in the {profile} profile, which has no final report yet"
        )));
    }
}

fn validate_classifier(id: ClassifierId, rules: &ClassifierRules, findings: &mut Vec<Finding>) {
    let in_range = |v: f64| v.is_finite() && (0.0..=100.0).contains(&v);
    if !in_range(rules.tier_high) || !in_range(rules.tier_medium) {
        findings.push(Finding::error(format!(
            "[classifier.{id}] tier thresholds must be between 0 and 100"
        )));
    }
    if rules.tier_high < rules.tier_medium {
        findings.push(Finding::error(format!(
            "[classifier.{id}] tier_high ({}) is below tier_medium ({})",
            rules.tier_high, rules.tier_medium
        )));
    }
    if id.has_probe_count() && rules.min_probes == 0 {
        findings.push(Finding::warning(format!(
            "[classifier.{id}] min_probes = 0 is a placeholder: set it from validation"
        )));
    }
    if !id.has_probe_count() && rules.min_probes > 0 {
        findings.push(Finding::error(format!(
            "[classifier.{id}] min_probes is set but ROBIN writes no probe count for {}",
            id.display_name()
        )));
    }
}

/// Checks the `[cnv]` values.
fn validate_cnv(c: &CnvRules, findings: &mut Vec<Finding>) {
    let finite = [
        c.gain,
        c.loss,
        c.focal_gain,
        c.focal_loss,
        c.min_arm_fraction,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite || c.loss >= 0.0 || c.gain <= 0.0 {
        findings.push(Finding::error(
            "[cnv] needs loss < 0 < gain (finite values)",
        ));
    }
    if c.focal_gain < c.gain || c.focal_loss > c.loss {
        findings.push(Finding::error(
            "[cnv] focal_gain must be at least gain and focal_loss at most loss",
        ));
    }
    if !(c.min_arm_fraction > 0.0 && c.min_arm_fraction <= 1.0) {
        findings.push(Finding::error("[cnv] min_arm_fraction must be in (0, 1]"));
    }
    if c.max_bin_width == 0 {
        findings.push(Finding::error("[cnv] max_bin_width must be at least 1"));
    }
    if !(c.min_mappable_fraction.is_finite() && (0.0..=1.0).contains(&c.min_mappable_fraction)) {
        findings.push(Finding::error(
            "[cnv] min_mappable_fraction must be in [0, 1]",
        ));
    }
    if c.track == CnvTrack::Difference {
        findings.push(Finding::warning(
            "[cnv] track is \"difference\" (ROBIN's CNV3.npy): ROBIN 0.6 calls arm changes on the log2 track, and ±0.3 on the difference track calls more than ROBIN does; set track = \"log2\" and validate the thresholds on it",
        ));
    }
    if !c.genes.is_empty() {
        findings.push(Finding::warning(
            "[cnv] genes is no longer used: every gene of the panel BED is assessed and the changed ones are listed",
        ));
    }
}

fn validate_final(rules: &Rules, findings: &mut Vec<Finding>) {
    let missing: Vec<&str> = [
        ("[mgmt]", rules.mgmt.is_none()),
        ("[cnv]", rules.cnv.is_none()),
        ("[fusion]", rules.fusion.is_none()),
        ("[final]", rules.final_.is_none()),
    ]
    .into_iter()
    .filter_map(|(name, absent)| absent.then_some(name))
    .collect();
    if !missing.is_empty() {
        findings.push(Finding::warning(format!(
            "{} not set: final reports cannot be authorised",
            missing.join(", ")
        )));
    }
    if let Some(m) = &rules.mgmt {
        if !(m.cutoff_pct.is_finite() && (0.0..=100.0).contains(&m.cutoff_pct)) {
            findings.push(Finding::error(
                "[mgmt] cutoff_pct must be between 0 and 100",
            ));
        }
        if !(m.grey_zone_pct.is_finite() && m.grey_zone_pct >= 0.0) {
            findings.push(Finding::error("[mgmt] grey_zone_pct must be 0 or more"));
        }
        if m.min_sites == 0 {
            findings.push(Finding::warning(
                "[mgmt] min_sites = 0 is a placeholder: set it from validation",
            ));
        }
        match m.region.as_deref().map(Region::parse) {
            None if !m.sites.is_empty() => {
                findings.push(Finding::error("[mgmt] sites needs a region"));
            }
            None => {}
            Some(Err(e)) => findings.push(Finding::error(format!("[mgmt] region: {e}"))),
            Some(Ok(r)) => {
                if r.bp() > MAX_MGMT_REGION {
                    findings.push(Finding::error(format!(
                        "[mgmt] region is {} bp; at most {MAX_MGMT_REGION} bp can be drawn",
                        r.bp()
                    )));
                }
                for site in m.sites.iter().filter(|s| !r.contains(**s)) {
                    findings.push(Finding::error(format!(
                        "[mgmt] site {site} is outside the region"
                    )));
                }
            }
        }
    }
    if let Some(c) = &rules.cnv {
        validate_cnv(c, findings);
    }
    if let Some(FusionRules { min_reads: 0 }) = rules.fusion {
        findings.push(Finding::error("[fusion] min_reads must be at least 1"));
    }
    if let Some(f) = &rules.final_ {
        if !(f.min_target_depth.is_finite() && f.min_target_depth >= 0.0) {
            findings.push(Finding::error("[final] min_target_depth must be 0 or more"));
        }
        if f.robin_versions.is_empty() {
            findings.push(Finding::warning(
                "[final] robin_versions is empty: final reports cannot be authorised",
            ));
        }
    }
}

/// Whether `s` is a lower- or upper-case hex SHA-256.
pub(crate) fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{MgmtRules, Rules, Severity};
    use crate::model::ClassifierId;

    pub(crate) const RULES: &str = r#"
version = "2026.1-draft"
approved_by = ""
auto_tier = true
expected_panel = "rCNS2"
panel_bed_sha256 = "0000000000000000000000000000000000000000000000000000000000000000"

[timepoints]
provisional = ["1h", "2h", "4h"]
interim = ["8h"]
final = "24h"

[classifier.sturgeon]
tier_high = 95.0
tier_medium = 80.0
min_probes = 1000
min_stable_updates = 3
min_stable_minutes = 15

[classifier.nanodx]
tier_high = 50.0
tier_medium = 25.0
min_probes = 1000
min_stable_updates = 3
min_stable_minutes = 15

[classifier.pannanodx]
tier_high = 50.0
tier_medium = 25.0
min_probes = 1000
min_stable_updates = 3
min_stable_minutes = 15

[classifier.random_forest]
tier_high = 85.0
tier_medium = 65.0
min_stable_updates = 2
min_stable_minutes = 30

[integrate]
concordant_min_high = 2
level = "family"
discordant_if_high_in_other_family = true
"#;

    pub(crate) fn rules() -> Rules {
        toml::from_str(RULES).unwrap()
    }

    fn errors(rules: &Rules) -> Vec<String> {
        rules
            .validate()
            .into_iter()
            .filter(|f| f.severity == Severity::Error)
            .map(|f| f.message)
            .collect()
    }

    /// Verifies: SRS-CFG-001
    #[test]
    fn example_rules_are_valid_but_unapproved() {
        let rules = rules();
        assert!(errors(&rules).is_empty(), "{:?}", errors(&rules));
        assert!(!rules.is_approved());
        assert!(
            rules
                .validate()
                .iter()
                .any(|f| f.severity == Severity::Warning && f.message.contains("not approved"))
        );
    }

    const LEUKAEMIA: &str = r#"
version = "2026.1-draft"
approved_by = ""
auto_tier = true
profile = "acute_leukaemia_methylation"
expected_panel = "AML"
panel_bed_sha256 = "0000000000000000000000000000000000000000000000000000000000000000"

[timepoints]
provisional = ["1h", "2h"]
interim = []
final = "24h"

[classifier.marlin]
tier_high = 80.0
tier_medium = 50.0
min_probes = 2000
min_stable_updates = 3
min_stable_minutes = 15

[integrate]
concordant_min_high = 1
level = "family"
discordant_if_high_in_other_family = true

[specimen]
min_blast_pct = 20
"#;

    /// Verifies: SRS-PRF-001
    #[test]
    fn profiles_fix_which_classifiers_and_sections_the_rules_may_have() {
        let leuk: Rules = toml::from_str(LEUKAEMIA).unwrap();
        assert!(errors(&leuk).is_empty(), "{:?}", errors(&leuk));
        assert_eq!(leuk.classifier_ids(), [ClassifierId::Marlin]);

        let with_sturgeon = LEUKAEMIA.replace(
            "[integrate]",
            "[classifier.sturgeon]\ntier_high = 95.0\ntier_medium = 80.0\nmin_probes = 1000\nmin_stable_updates = 3\nmin_stable_minutes = 15\n\n[integrate]",
        );
        let e = errors(&toml::from_str(&with_sturgeon).unwrap());
        assert!(
            e.iter()
                .any(|m| m.contains("[classifier.sturgeon] is not allowed")),
            "{e:?}"
        );

        let two = LEUKAEMIA.replace("concordant_min_high = 1", "concordant_min_high = 2");
        let e = errors(&toml::from_str(&two).unwrap());
        assert!(e.iter().any(|m| m.contains("must be 1")), "{e:?}");

        let no_specimen = LEUKAEMIA.replace("[specimen]\nmin_blast_pct = 20\n", "");
        let e = errors(&toml::from_str(&no_specimen).unwrap());
        assert!(
            e.iter().any(|m| m.contains("min_blast_pct is missing")),
            "{e:?}"
        );

        let over = LEUKAEMIA.replace("min_blast_pct = 20", "min_blast_pct = 120");
        let e = errors(&toml::from_str(&over).unwrap());
        assert!(e.iter().any(|m| m.contains("between 0 and 100")), "{e:?}");

        let fusion = format!("{LEUKAEMIA}\n[fusion]\nmin_reads = 4\n");
        let e = errors(&toml::from_str(&fusion).unwrap());
        assert!(e.iter().any(|m| m.contains("no final report yet")), "{e:?}");

        let no_marlin = LEUKAEMIA.replace("[classifier.marlin]", "[classifier.unused]");
        assert!(toml::from_str::<Rules>(&no_marlin).is_err());

        // The CNS profile counts ROBIN's four and may show MARLIN for information.
        let cns = RULES.replace(
            "[integrate]",
            "[classifier.marlin]\ntier_high = 80.0\ntier_medium = 50.0\nmin_probes = 2000\nmin_stable_updates = 3\nmin_stable_minutes = 15\n\n[integrate]",
        );
        let cns: Rules = toml::from_str(&cns).unwrap();
        assert!(errors(&cns).is_empty(), "{:?}", errors(&cns));
        assert_eq!(cns.classifier_ids().last(), Some(&ClassifierId::Marlin));
        assert!(!cns.counts(ClassifierId::Marlin));
        let mut specimen = rules();
        specimen.specimen = Some(super::SpecimenRules { min_blast_pct: 20 });
        let e = errors(&specimen);
        assert!(
            e.iter().any(|m| m.contains("[specimen] is not used")),
            "{e:?}"
        );
    }

    /// Verifies: SRS-CFG-001
    #[test]
    fn unknown_keys_are_rejected() {
        let text = RULES.replace("auto_tier = true", "auto_tier = true\nautotier = false");
        assert!(toml::from_str::<Rules>(&text).is_err());
    }

    /// Verifies: SRS-RPT-012
    #[test]
    fn mgmt_window_must_parse_fit_and_hold_its_sites() {
        let mut rules = rules();
        let mgmt = |region: Option<&str>, sites: Vec<u64>| MgmtRules {
            cutoff_pct: 25.0,
            grey_zone_pct: 5.0,
            min_sites: 50,
            region: region.map(Into::into),
            sites,
            min_site_coverage: 5,
        };
        rules.mgmt = Some(mgmt(
            Some("chr10:129,466,536-129,467,536"),
            vec![129_467_255],
        ));
        assert!(errors(&rules).is_empty(), "{:?}", errors(&rules));
        let w = rules.mgmt.as_ref().unwrap().window().unwrap();
        assert_eq!(
            (w.chrom.as_str(), w.start, w.end, w.bp()),
            ("chr10", 129_466_536, 129_467_536, 1001)
        );
        for (region, sites, message) in [
            (Some("chr10:200-100"), vec![], "not chrom:start-end"),
            (Some("chr10129466536"), vec![], "not chrom:start-end"),
            (Some("chr10:1-30000"), vec![], "at most 20000 bp"),
            (Some("chr10:100-200"), vec![250], "site 250 is outside"),
            (None, vec![150], "sites needs a region"),
        ] {
            rules.mgmt = Some(mgmt(region, sites));
            let e = errors(&rules);
            assert!(e.iter().any(|m| m.contains(message)), "{region:?}: {e:?}");
        }
    }

    /// Verifies: SRS-CFG-001
    #[test]
    fn inverted_or_out_of_range_thresholds_are_errors() {
        let mut rules = rules();
        rules
            .classifier
            .get_mut(&crate::model::ClassifierId::Nanodx)
            .unwrap()
            .tier_medium = 60.0;
        assert!(
            errors(&rules)
                .iter()
                .any(|m| m.contains("below tier_medium"))
        );

        let mut rules = super::tests::rules();
        rules
            .classifier
            .get_mut(&crate::model::ClassifierId::Sturgeon)
            .unwrap()
            .tier_high = 120.0;
        assert!(
            errors(&rules)
                .iter()
                .any(|m| m.contains("between 0 and 100"))
        );
    }

    /// Verifies: SRS-CFG-001
    #[test]
    fn missing_classifier_bad_hash_and_bad_timepoint_are_errors() {
        let mut rules = rules();
        rules
            .classifier
            .remove(&crate::model::ClassifierId::RandomForest);
        rules.panel_bed_sha256 = "<sha256 of the BED>".into();
        rules.timepoints.provisional.push("soon".into());
        rules.timepoints.replay.push("8d".into());
        let errors = errors(&rules);
        assert!(errors.iter().any(|m| m.contains("random_forest")));
        assert!(errors.iter().any(|m| m.contains("not a SHA-256")));
        assert!(errors.iter().any(|m| m.contains("soon")));
        assert!(errors.iter().any(|m| m.contains("8d")));
    }

    /// Verifies: SRS-CFG-001
    #[test]
    fn approval_needs_approver_and_non_draft_version() {
        let mut rules = rules();
        rules.approved_by = "Dr V Lead".into();
        assert!(!rules.is_approved(), "draft version");
        rules.version = "2026.1".into();
        assert!(rules.is_approved());
    }
}
