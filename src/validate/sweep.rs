// SPDX-License-Identifier: AGPL-3.0-or-later
//! Threshold sweep (`sweep.toml`): the laboratory's grid of candidate rule values and its
//! acceptance criteria.
//!
//! ```toml
//! [grid]
//! "classifier.*.min_probes" = [1000, 3000, 5000]   # every classifier with a probe count
//! "classifier.sturgeon.tier_high" = [90.0, 95.0]
//! "integrate.concordant_min_high" = [1, 2]
//! "mgmt.cutoff_pct" = [20.0, 25.0, 30.0]
//!
//! [acceptance]
//! max_wrong_pct = 0.0                # wrong-family calls, % of runs, at every time point
//! min_family_accuracy_pct = 98.0     # % of calls, at every time point with calls
//! min_call_pct = { "2h" = 50.0 }     # % of runs called, at these time points
//! min_mgmt_agreement_pct = 95.0      # % of methylated/unmethylated calls
//! ```
//!
//! Each grid point is the rules file with these values replaced; every other value stays as it
//! is in `rules.toml`. A point whose rules fail [`Rules::validate`] is reported as invalid.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::ClassifierId;
use crate::model::rules::{Loaded, Rules, Severity};
use crate::snapshot::timepoint::Timepoint;
use crate::validate::metrics::{MgmtMetrics, TimepointMetrics};

/// Most grid points a sweep may have.
pub const MAX_POINTS: usize = 10_000;

/// A per-classifier rule value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// `tier_high`.
    TierHigh,
    /// `tier_medium`.
    TierMedium,
    /// `min_probes`.
    MinProbes,
    /// `min_stable_updates`.
    MinStableUpdates,
    /// `min_stable_minutes`.
    MinStableMinutes,
}

/// The rule value a grid key sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A classifier value; `None` for every classifier (`classifier.*`).
    Classifier(Option<ClassifierId>, Field),
    /// `integrate.concordant_min_high`.
    ConcordantMinHigh,
    /// `mgmt.cutoff_pct`.
    MgmtCutoff,
    /// `mgmt.grey_zone_pct`.
    MgmtGreyZone,
    /// `mgmt.min_sites`.
    MgmtMinSites,
}

impl Target {
    fn parse(key: &str) -> Option<Self> {
        let parts: Vec<&str> = key.split('.').collect();
        match parts.as_slice() {
            ["classifier", who, field] => {
                let id = if *who == "*" {
                    None
                } else {
                    Some(who.parse::<ClassifierId>().ok()?)
                };
                let field = match *field {
                    "tier_high" => Field::TierHigh,
                    "tier_medium" => Field::TierMedium,
                    "min_probes" => Field::MinProbes,
                    "min_stable_updates" => Field::MinStableUpdates,
                    "min_stable_minutes" => Field::MinStableMinutes,
                    _ => return None,
                };
                Some(Self::Classifier(id, field))
            }
            ["integrate", "concordant_min_high"] => Some(Self::ConcordantMinHigh),
            ["mgmt", "cutoff_pct"] => Some(Self::MgmtCutoff),
            ["mgmt", "grey_zone_pct"] => Some(Self::MgmtGreyZone),
            ["mgmt", "min_sites"] => Some(Self::MgmtMinSites),
            _ => None,
        }
    }

    fn whole(self) -> bool {
        !matches!(
            self,
            Self::Classifier(_, Field::TierHigh | Field::TierMedium)
                | Self::MgmtCutoff
                | Self::MgmtGreyZone
        )
    }
}

/// One swept rule value.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Param {
    /// The key as written, e.g. `classifier.*.min_probes`.
    pub key: String,
    /// What it sets.
    pub target: Target,
    /// Values, in the order given.
    pub values: Vec<f64>,
}

/// Acceptance criteria. A criterion left out is not checked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acceptance {
    /// Highest wrong-family call rate, % of runs, at every time point.
    pub max_wrong_pct: Option<f64>,
    /// Lowest family accuracy, % of calls, at every time point with calls.
    pub min_family_accuracy_pct: Option<f64>,
    /// Lowest call rate, % of runs, at the named time points.
    #[serde(default)]
    pub min_call_pct: BTreeMap<String, f64>,
    /// Lowest MGMT agreement, % of methylated and unmethylated calls.
    pub min_mgmt_agreement_pct: Option<f64>,
}

impl Acceptance {
    /// Whether any criterion is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.max_wrong_pct.is_none()
            && self.min_family_accuracy_pct.is_none()
            && self.min_call_pct.is_empty()
            && self.min_mgmt_agreement_pct.is_none()
    }

    /// The criteria in words, for the report.
    #[must_use]
    pub fn describe(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(v) = self.max_wrong_pct {
            out.push(format!(
                "Wrong-family calls at most {v} % of runs at every time point"
            ));
        }
        if let Some(v) = self.min_family_accuracy_pct {
            out.push(format!(
                "Family accuracy at least {v} % of calls at every time point with calls"
            ));
        }
        for (tp, v) in &self.min_call_pct {
            out.push(format!("Call rate at least {v} % of runs at {tp}"));
        }
        if let Some(v) = self.min_mgmt_agreement_pct {
            out.push(format!(
                "MGMT agreement at least {v} % of methylated and unmethylated calls"
            ));
        }
        out
    }

    /// The criteria `metrics` (one entry per time point) and `mgmt` fail, in words; empty when
    /// every criterion holds. An MGMT criterion without MGMT references fails.
    ///
    /// Implements: SRS-VAL-004
    #[must_use]
    pub fn failures(
        &self,
        metrics: &[TimepointMetrics],
        mgmt: Option<&MgmtMetrics>,
    ) -> Vec<String> {
        let mut out = Vec::new();
        for m in metrics {
            if let (Some(max), Some(p)) = (self.max_wrong_pct, m.wrong.pct)
                && p > max
            {
                out.push(format!("{}: wrong calls {p:.1} % > {max} %", m.timepoint));
            }
            if let (Some(min), Some(p)) = (self.min_family_accuracy_pct, m.family_accuracy.pct)
                && p < min
            {
                out.push(format!(
                    "{}: family accuracy {p:.1} % < {min} %",
                    m.timepoint
                ));
            }
            if let Some(min) = self.min_call_pct.get(&m.timepoint.to_string()) {
                let p = m.calls.pct.unwrap_or(0.0);
                if p < *min {
                    out.push(format!("{}: call rate {p:.1} % < {min} %", m.timepoint));
                }
            }
        }
        if let Some(min) = self.min_mgmt_agreement_pct {
            match mgmt.and_then(|m| m.agreement.pct) {
                Some(p) if p >= min => {}
                Some(p) => out.push(format!("MGMT agreement {p:.1} % < {min} %")),
                None => out.push("MGMT agreement not measured".to_owned()),
            }
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    grid: BTreeMap<String, Vec<toml::Value>>,
    #[serde(default)]
    acceptance: Acceptance,
}

/// A parsed `sweep.toml`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sweep {
    /// Swept values, in key order.
    pub params: Vec<Param>,
    /// Acceptance criteria.
    pub acceptance: Acceptance,
}

impl Sweep {
    /// Reads `sweep.toml`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if it cannot be read; [`Error::Config`] for an unknown key, an empty or
    /// non-numeric value list, a fractional or negative value for a whole-number rule, a
    /// percentage outside 0–100, a `min_call_pct` key that is not a time point, or more than
    /// [`MAX_POINTS`] grid points.
    ///
    /// Implements: SRS-VAL-004
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::config(path, "sweep file is not valid UTF-8"))?;
        Ok(Loaded {
            value: Self::parse(path, &text)?,
            source,
        })
    }

    /// Parses `sweep.toml` text; `path` names the file in errors.
    ///
    /// # Errors
    ///
    /// As [`Sweep::load`].
    ///
    /// Implements: SRS-VAL-004
    pub fn parse(path: &Path, text: &str) -> Result<Self> {
        let err = |m: String| Error::config(path, m);
        let file: File = toml::from_str(text).map_err(|e| err(e.to_string()))?;
        let mut params = Vec::new();
        let mut points = 1usize;
        for (key, raw) in file.grid {
            let target = Target::parse(&key).ok_or_else(|| {
                err(format!(
                    "[grid] {key:?} is not a rule batman can sweep (classifier.<id or *>.<tier_high, tier_medium, min_probes, min_stable_updates, min_stable_minutes>, integrate.concordant_min_high, mgmt.<cutoff_pct, grey_zone_pct, min_sites>)"
                ))
            })?;
            if raw.is_empty() {
                return Err(err(format!("[grid] {key} has no values")));
            }
            let mut values = Vec::new();
            for v in raw {
                #[expect(clippy::cast_precision_loss, reason = "rule values are small")]
                let x = match v {
                    toml::Value::Integer(i) => i as f64,
                    toml::Value::Float(f) => f,
                    other => return Err(err(format!("[grid] {key}: {other} is not a number"))),
                };
                if !x.is_finite() || x < 0.0 {
                    return Err(err(format!("[grid] {key}: {x} must be 0 or more")));
                }
                if target.whole() && (x.fract() != 0.0 || x > 1e9) {
                    return Err(err(format!("[grid] {key}: {x} must be a whole number")));
                }
                if !target.whole() && x > 100.0 {
                    return Err(err(format!(
                        "[grid] {key}: {x} must be a percentage (0–100)"
                    )));
                }
                values.push(x);
            }
            points = points.saturating_mul(values.len());
            params.push(Param {
                key,
                target,
                values,
            });
        }
        if params.is_empty() {
            return Err(err("[grid] is empty".to_owned()));
        }
        if points > MAX_POINTS {
            return Err(err(format!(
                "the grid has {points} points; at most {MAX_POINTS} are allowed"
            )));
        }
        for tp in file.acceptance.min_call_pct.keys() {
            tp.parse::<Timepoint>().map_err(|e| {
                err(format!(
                    "[acceptance] min_call_pct: {tp:?} is not a time point: {e}"
                ))
            })?;
        }
        Ok(Self {
            params,
            acceptance: file.acceptance,
        })
    }

    /// Number of grid points.
    #[must_use]
    pub fn points(&self) -> usize {
        self.params.iter().map(|p| p.values.len()).product()
    }

    /// The values of grid point `index` (`0..points()`), one per parameter; the last
    /// parameter varies fastest.
    #[must_use]
    pub fn point(&self, index: usize) -> Vec<f64> {
        let mut rest = index;
        let mut out = vec![0.0; self.params.len()];
        for (i, p) in self.params.iter().enumerate().rev() {
            let n = p.values.len();
            out[i] = p.values[rest % n];
            rest /= n;
        }
        out
    }

    /// `base` with the values of a grid point set, and the rules' own errors, if any.
    ///
    /// Implements: SRS-VAL-004
    #[must_use]
    pub fn apply(&self, base: &Rules, values: &[f64]) -> (Rules, Vec<String>) {
        let mut r = base.clone();
        let mut errors = Vec::new();
        for (p, &v) in self.params.iter().zip(values) {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked to be whole numbers from 0 to 1e9 when parsed"
            )]
            let whole = v as u64;
            let small = u32::try_from(whole).unwrap_or(u32::MAX);
            match p.target {
                Target::Classifier(who, field) => {
                    for (id, c) in &mut r.classifier {
                        if who.is_some_and(|w| w != *id) {
                            continue;
                        }
                        match field {
                            Field::TierHigh => c.tier_high = v,
                            Field::TierMedium => c.tier_medium = v,
                            // `classifier.*` leaves the random forest, which has no probe
                            // count, at 0.
                            Field::MinProbes if who.is_none() && !id.has_probe_count() => {}
                            Field::MinProbes => c.min_probes = whole,
                            Field::MinStableUpdates => c.min_stable_updates = small,
                            Field::MinStableMinutes => c.min_stable_minutes = small,
                        }
                    }
                }
                Target::ConcordantMinHigh => r.integrate.concordant_min_high = small,
                Target::MgmtCutoff | Target::MgmtGreyZone | Target::MgmtMinSites => {
                    match r.mgmt.as_mut() {
                        None => errors.push(format!("{}: rules.toml has no [mgmt]", p.key)),
                        Some(m) => match p.target {
                            Target::MgmtCutoff => m.cutoff_pct = v,
                            Target::MgmtGreyZone => m.grey_zone_pct = v,
                            _ => m.min_sites = whole,
                        },
                    }
                }
            }
        }
        errors.extend(
            r.validate()
                .into_iter()
                .filter(|f| f.severity == Severity::Error)
                .map(|f| f.message),
        );
        (r, errors)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use std::path::Path;

    use super::Sweep;
    use crate::model::ClassifierId;
    use crate::model::rules::Rules;

    fn rules() -> Rules {
        Rules::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config/rules.toml"))
            .unwrap()
            .value
    }

    /// Verifies: SRS-VAL-004
    #[test]
    fn grid_points_enumerate_every_combination_and_set_the_rules() {
        let s = Sweep::parse(
            Path::new("sweep.toml"),
            "[grid]\n\"classifier.*.min_probes\" = [1000, 3000]\n\"integrate.concordant_min_high\" = [1, 2, 3]\n\"classifier.sturgeon.tier_high\" = [90.0]\n[acceptance]\nmax_wrong_pct = 0.0\nmin_call_pct = { \"2h\" = 50.0 }\n",
        )
        .unwrap();
        // Keys sort: classifier.*.min_probes, classifier.sturgeon.tier_high, integrate...
        assert_eq!(s.points(), 6);
        assert_eq!(s.point(0), [1000.0, 90.0, 1.0]);
        assert_eq!(s.point(5), [3000.0, 90.0, 3.0]);
        let (r, errors) = s.apply(&rules(), &s.point(4));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(r.classifier[&ClassifierId::Sturgeon].min_probes, 3000);
        assert_eq!(r.classifier[&ClassifierId::RandomForest].min_probes, 0);
        assert!((r.classifier[&ClassifierId::Sturgeon].tier_high - 90.0).abs() < 1e-9);
        assert_eq!(r.integrate.concordant_min_high, 2);
        assert_eq!(s.acceptance.describe().len(), 2);

        // A point the rules reject is reported, not evaluated.
        let bad = Sweep::parse(
            Path::new("sweep.toml"),
            "[grid]\n\"classifier.nanodx.tier_high\" = [10.0]\n",
        )
        .unwrap();
        let (_, errors) = bad.apply(&rules(), &bad.point(0));
        assert!(!errors.is_empty());
    }

    /// Verifies: SRS-VAL-004
    #[test]
    fn sweep_files_are_checked_strictly() {
        for (text, want) in [
            (
                "[grid]\n\"classifier.x.tier_high\" = [90]\n",
                "not a rule batman can sweep",
            ),
            (
                "[grid]\n\"rules.version\" = [1]\n",
                "not a rule batman can sweep",
            ),
            (
                "[grid]\n\"classifier.*.min_probes\" = [1.5]\n",
                "whole number",
            ),
            ("[grid]\n\"mgmt.cutoff_pct\" = [120]\n", "percentage"),
            ("[grid]\n\"mgmt.cutoff_pct\" = []\n", "no values"),
            ("[grid]\n\"mgmt.cutoff_pct\" = [\"25\"]\n", "not a number"),
            ("[grid]\n", "[grid] is empty"),
            (
                "[grid]\n\"mgmt.cutoff_pct\" = [25]\n[acceptance]\nmin_call_pct = { soon = 50 }\n",
                "not a time point",
            ),
            (
                "[grid]\n\"mgmt.cutoff_pct\" = [25]\n[acceptance]\nmax_wrong = 1\n",
                "unknown field",
            ),
        ] {
            let e = Sweep::parse(Path::new("sweep.toml"), text)
                .unwrap_err()
                .to_string();
            assert!(e.contains(want), "{text}: {e}");
        }
        let many: Vec<String> = (0..101).map(|i| i.to_string()).collect();
        let text = format!(
            "[grid]\n\"classifier.*.min_probes\" = [{0}]\n\"classifier.*.min_stable_minutes\" = [{0}]\n",
            many.join(",")
        );
        let e = Sweep::parse(Path::new("sweep.toml"), &text)
            .unwrap_err()
            .to_string();
        assert!(e.contains("10201 points"), "{e}");
    }
}
