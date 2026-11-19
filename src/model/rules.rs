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
use crate::model::provenance::InputFile;
use crate::snapshot::timepoint::Timepoint;

/// Contents of `rules.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Version of this rules file, e.g. `2026.1`. A version containing `draft` is a draft.
    pub version: String,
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
    /// Rules per classifier; every classifier must be present.
    pub classifier: BTreeMap<ClassifierId, ClassifierRules>,
    /// Cross-classifier integration.
    pub integrate: IntegrateRules,
    /// MGMT rules (used by the final report; parsed and kept for provenance in v1).
    #[serde(default)]
    pub mgmt: Option<MgmtRules>,
    /// CNV rules (used by the final report; parsed and kept for provenance in v1).
    #[serde(default)]
    pub cnv: Option<CnvRules>,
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MgmtRules {
    /// Methylation cut-off (%).
    pub cutoff_pct: f64,
    /// Borderline zone around the cut-off (± %).
    pub grey_zone_pct: f64,
    /// Minimum CpG sites used.
    #[serde(default)]
    pub min_sites: u64,
}

/// CNV rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnvRules {
    /// Largest bin width (bp) accepted.
    pub max_bin_width: u64,
    /// CNV findings need visual review before reporting.
    pub require_visual_review: bool,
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
        for id in ClassifierId::ALL {
            let Some(rules) = self.classifier.get(&id) else {
                findings.push(Finding::error(format!("[classifier.{id}] is missing")));
                continue;
            };
            validate_classifier(id, rules, &mut findings);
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
        findings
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

/// Whether `s` is a lower- or upper-case hex SHA-256.
pub(crate) fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{Rules, Severity};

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

    /// Verifies: SRS-CFG-001
    #[test]
    fn unknown_keys_are_rejected() {
        let text = RULES.replace("auto_tier = true", "auto_tier = true\nautotier = false");
        assert!(toml::from_str::<Rules>(&text).is_err());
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
