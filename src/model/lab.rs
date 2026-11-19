// SPDX-License-Identifier: AGPL-3.0-or-later
//! Laboratory configuration (`lab.toml`): who issues the report, under which jurisdiction, in
//! which time zone, and how the report looks (date style, paper, font set).
//!
//! Owned by the laboratory. Every fact printed in a report header or footer comes from this
//! hashed file; batman supplies only the jurisdiction's defaults and checks that the fields the
//! jurisdiction needs are present.

use std::path::Path;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::jurisdiction::{self, DateStyle, Jurisdiction, LabField, Paper};
use crate::model::rules::{Finding, Loaded, Severity};

/// Contents of `lab.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lab {
    /// Name of the laboratory as printed on the report.
    pub name: String,
    /// Postal address of the laboratory that performed the test.
    #[serde(default)]
    pub address: String,
    /// Telephone number for enquiries about a report.
    #[serde(default)]
    pub phone: String,
    /// Jurisdiction whose conventions and requirements apply: `AU`, `UK`, `US` or `EU`.
    pub jurisdiction: Jurisdiction,
    /// IANA time zone in which report times are shown, e.g. `Australia/Sydney`.
    pub time_zone: String,
    /// Prefix of report identifiers: 2 to 8 upper-case letters or digits.
    pub report_id_prefix: String,
    /// Retention of reports, snapshots and manifests in years; at least the jurisdiction's
    /// published minimum where batman knows one.
    #[serde(default)]
    pub retention_years: Option<u32>,
    /// Accreditation of the laboratory.
    #[serde(default)]
    pub accreditation: Accreditation,
    /// Other laboratory identifiers.
    #[serde(default)]
    pub identifiers: Identifiers,
    /// Regulatory status of the test.
    #[serde(default)]
    pub regulatory: Regulatory,
    /// Report appearance; every field defaults from the jurisdiction profile.
    #[serde(default)]
    pub report: ReportStyle,
    /// Report store; `authorise` and `amend` refuse without it.
    #[serde(default)]
    pub store: Option<StoreConfig>,
    /// People who may report or authorise (decision D3).
    #[serde(default)]
    pub staff: Vec<Staff>,
}

/// `[store]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreConfig {
    /// Directory of the append-only report store, relative to `lab.toml`; a laboratory share
    /// with backups (decision D10). Created with `batman store-init`.
    pub path: std::path::PathBuf,
}

/// One `[[staff]]` entry of the roster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Staff {
    /// Operating system account (the hospital sign-on), matched exactly.
    pub account: String,
    /// Name as printed on reports, e.g. `Dr A Pathologist`.
    pub name: String,
    /// Role, e.g. `Neuropathologist`.
    pub role: String,
    /// Professional registration, e.g. an AHPRA number (`MED0000000000`); required to
    /// authorise.
    #[serde(default)]
    pub registration: String,
    /// May be named as the reporter in `review.toml`.
    #[serde(default)]
    pub report: bool,
    /// May run `authorise` and `amend`.
    #[serde(default)]
    pub authorise: bool,
    /// May also authorise final reports: a consultant (plan §9.2). Needs `authorise`.
    #[serde(default)]
    pub authorise_final: bool,
}

impl Staff {
    /// `Dr A Pathologist, Neuropathologist (MED0000000001)`.
    #[must_use]
    pub fn signature(&self) -> String {
        if self.registration.trim().is_empty() {
            format!("{}, {}", self.name, self.role)
        } else {
            format!("{}, {} ({})", self.name, self.role, self.registration)
        }
    }
}

/// `[accreditation]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accreditation {
    /// Accreditation body, e.g. `NATA`; the profile's usual body when empty.
    #[serde(default)]
    pub body: String,
    /// Accreditation or site number.
    #[serde(default)]
    pub number: String,
    /// Standard accredited against, e.g. `AS ISO 15189:2023`.
    #[serde(default)]
    pub standard: String,
}

/// `[identifiers]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identifiers {
    /// CLIA certificate number (US): two digits, `D`, seven digits.
    #[serde(default)]
    pub clia: String,
}

/// `[regulatory]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Regulatory {
    /// Statement printed on every report, in the laboratory's words (e.g. that the test is an
    /// in-house IVD developed and validated by the laboratory).
    #[serde(default)]
    pub statement: String,
    /// TGA in-house IVD class, 1 to 4 (AU).
    #[serde(default)]
    pub in_house_ivd_class: Option<u8>,
}

/// `[report]`: overrides of the profile's defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportStyle {
    /// Date style; the profile's when absent.
    #[serde(default)]
    pub date_style: Option<DateStyle>,
    /// Paper size; the profile's when absent.
    #[serde(default)]
    pub paper: Option<Paper>,
    /// Font set; `source` when absent.
    #[serde(default)]
    pub fonts: FontSet,
    /// Orthography of the Sarasa font set (`SC`, `TC`, `HC`, `J`, `K`, `CL`); `SC` when absent.
    #[serde(default)]
    pub orthography: Option<Orthography>,
    /// Directory of the font files of the font set, relative to `lab.toml`. Every file is
    /// hashed into the report's provenance. Without it, embedded fallback fonts are used and
    /// the draft says so.
    #[serde(default)]
    pub fonts_dir: Option<std::path::PathBuf>,
    /// Logo (PNG, JPEG or SVG), relative to `lab.toml`.
    #[serde(default)]
    pub logo: Option<std::path::PathBuf>,
}

/// Font set of the rendered report. Both are SIL Open Font License families, so the font files
/// can be embedded in PDF/A reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontSet {
    /// Source Sans 3 (text), Source Serif 4 (headings), JetBrains Mono (identifiers, tables).
    /// Latin, Greek and Cyrillic only.
    #[default]
    Source,
    /// Sarasa Gothic (<https://github.com/be5invis/Sarasa-Gothic>): Sarasa UI for text and
    /// headings, Sarasa Mono for identifiers and tables. Adds Chinese, Japanese and Korean, for
    /// laboratories whose patient names or comments use those scripts.
    Sarasa,
    /// The fonts built into batman: Libertinus Serif (text and headings) and `DejaVu Sans Mono`.
    /// Needs no font files; chosen by the laboratory, so not a fallback.
    Embedded,
}

/// Regional orthography of Sarasa Gothic's CJK glyphs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orthography {
    /// Simplified Chinese.
    #[default]
    #[serde(rename = "SC")]
    Sc,
    /// Traditional Chinese (Taiwan).
    #[serde(rename = "TC")]
    Tc,
    /// Traditional Chinese (Hong Kong).
    #[serde(rename = "HC")]
    Hc,
    /// Japanese.
    #[serde(rename = "J")]
    J,
    /// Korean.
    #[serde(rename = "K")]
    K,
    /// Classical Chinese.
    #[serde(rename = "CL")]
    Cl,
}

impl Orthography {
    fn code(self) -> &'static str {
        match self {
            Self::Sc => "SC",
            Self::Tc => "TC",
            Self::Hc => "HC",
            Self::J => "J",
            Self::K => "K",
            Self::Cl => "CL",
        }
    }
}

/// Font family names the renderer asks for, resolved from the font set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fonts {
    /// Body text.
    pub text: String,
    /// Headings.
    pub heading: String,
    /// Identifiers, scores and tables (fixed width, so columns of figures line up).
    pub mono: String,
}

impl FontSet {
    /// The families of this set; `orthography` applies to Sarasa only.
    ///
    /// Implements: SRS-RPT-001
    #[must_use]
    pub fn families(self, orthography: Orthography) -> Fonts {
        match self {
            Self::Source => Fonts {
                text: "Source Sans 3".into(),
                heading: "Source Serif 4".into(),
                mono: "JetBrains Mono".into(),
            },
            Self::Embedded => Fonts {
                text: "Libertinus Serif".into(),
                heading: "Libertinus Serif".into(),
                mono: "DejaVu Sans Mono".into(),
            },
            Self::Sarasa => {
                let o = orthography.code();
                Fonts {
                    text: format!("Sarasa UI {o}"),
                    heading: format!("Sarasa UI {o}"),
                    mono: format!("Sarasa Mono {o}"),
                }
            }
        }
    }
}

impl Lab {
    /// Reads, parses and validates `lab.toml`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Config`] if it does not parse or
    /// [`Lab::validate`] reports an error.
    ///
    /// Implements: SRS-CFG-003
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

    /// Reads and parses `lab.toml` without [`Lab::validate`]; for `config-check`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Config`] if it does not parse.
    ///
    /// Implements: SRS-CFG-003
    pub fn parse_file(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::config(path, "lab file is not valid UTF-8"))?;
        let value: Self = toml::from_str(&text).map_err(|e| Error::config(path, e.to_string()))?;
        Ok(Loaded { value, source })
    }

    /// Checks the fields the jurisdiction requires and the values the parser cannot.
    ///
    /// Implements: SRS-CFG-003
    #[must_use]
    pub fn validate(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        let profile = self.jurisdiction.profile();
        if self.name.trim().is_empty() {
            findings.push(Finding::error("name is empty"));
        }
        let prefix_ok = (2..=8).contains(&self.report_id_prefix.len())
            && self
                .report_id_prefix
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        if !prefix_ok {
            findings.push(Finding::error(format!(
                "report_id_prefix {:?} must be 2 to 8 upper-case letters or digits",
                self.report_id_prefix
            )));
        }
        match jurisdiction::time_zone(&self.time_zone) {
            Err(e) => findings.push(Finding::error(format!("time_zone: {e}"))),
            Ok(_)
                if !profile
                    .time_zone_prefixes
                    .iter()
                    .any(|p| self.time_zone.starts_with(p)) =>
            {
                findings.push(Finding::warning(format!(
                    "time_zone {:?} is outside {}",
                    self.time_zone, profile.name
                )));
            }
            Ok(_) => {}
        }
        for field in profile.required {
            if let Some(missing) = self.missing(*field) {
                findings.push(Finding::error(format!(
                    "{missing} is required in {}",
                    profile.name
                )));
            }
        }
        self.validate_regulatory(&mut findings);
        if let (Some(years), Some(min)) = (self.retention_years, profile.min_report_retention_years)
            && years < min
        {
            findings.push(Finding::error(format!(
                "retention_years {years} is below the {min}-year minimum for reports in {}",
                profile.name
            )));
        }
        self.validate_staff(&mut findings);
        if self.report.orthography.is_some() && self.report.fonts != FontSet::Sarasa {
            findings.push(Finding::warning(
                "[report] orthography applies to the sarasa font set only and is ignored",
            ));
        }
        findings
    }

    fn validate_staff(&self, findings: &mut Vec<Finding>) {
        let mut seen = std::collections::BTreeSet::new();
        for (i, p) in self.staff.iter().enumerate() {
            let at = format!("[[staff]] entry {}", i + 1);
            if p.account.trim().is_empty() || p.account.trim() != p.account {
                findings.push(Finding::error(format!(
                    "{at}: account must be set, without spaces around it"
                )));
            }
            if !seen.insert(p.account.as_str()) {
                findings.push(Finding::error(format!(
                    "{at}: account {:?} is listed twice",
                    p.account
                )));
            }
            if p.name.trim().is_empty() || p.role.trim().is_empty() {
                findings.push(Finding::error(format!("{at}: name and role must be set")));
            }
            if p.authorise && p.registration.trim().is_empty() {
                findings.push(Finding::error(format!(
                    "{at}: registration is required to authorise"
                )));
            }
            if self.jurisdiction == Jurisdiction::Au
                && !p.registration.is_empty()
                && !is_ahpra(&p.registration)
            {
                findings.push(Finding::error(format!(
                    "{at}: registration {:?} is not an AHPRA number (three letters and ten digits)",
                    p.registration
                )));
            }
            if !p.report && !p.authorise {
                findings.push(Finding::warning(format!(
                    "{at}: neither report nor authorise is set"
                )));
            }
        }
    }

    /// The roster entry of `account`.
    #[must_use]
    pub fn staff_member(&self, account: &str) -> Option<&Staff> {
        self.staff.iter().find(|s| s.account == account)
    }

    fn validate_regulatory(&self, findings: &mut Vec<Finding>) {
        match (self.jurisdiction, self.regulatory.in_house_ivd_class) {
            (Jurisdiction::Au, Some(class)) if !(1..=4).contains(&class) => {
                findings.push(Finding::error(format!(
                    "[regulatory] in_house_ivd_class {class} must be 1 to 4"
                )));
            }
            (Jurisdiction::Au, Some(4)) => findings.push(Finding::warning(
                "[regulatory] in_house_ivd_class 4 needs inclusion in the ARTG before clinical use",
            )),
            (Jurisdiction::Uk | Jurisdiction::Us | Jurisdiction::Eu, Some(_)) => {
                findings.push(Finding::warning(
                    "[regulatory] in_house_ivd_class is a TGA class and is ignored outside AU",
                ));
            }
            _ => {}
        }
        let clia = &self.identifiers.clia;
        if !clia.is_empty() && !is_clia(clia) {
            findings.push(Finding::error(format!(
                "[identifiers] clia {clia:?} must be two digits, D and seven digits"
            )));
        }
    }

    /// The name of `field` when this file leaves it empty.
    fn missing(&self, field: LabField) -> Option<&'static str> {
        let empty = match field {
            LabField::Address => self.address.trim().is_empty(),
            LabField::AccreditationNumber => self.accreditation.number.trim().is_empty(),
            LabField::RegulatoryStatement => self.regulatory.statement.trim().is_empty(),
            LabField::InHouseIvdClass => self.regulatory.in_house_ivd_class.is_none(),
            LabField::CliaNumber => self.identifiers.clia.trim().is_empty(),
        };
        empty.then_some(match field {
            LabField::Address => "address",
            LabField::AccreditationNumber => "[accreditation] number",
            LabField::RegulatoryStatement => "[regulatory] statement",
            LabField::InHouseIvdClass => "[regulatory] in_house_ivd_class",
            LabField::CliaNumber => "[identifiers] clia",
        })
    }

    /// The time zone of report times.
    ///
    /// # Errors
    ///
    /// If `time_zone` is not a known IANA zone.
    pub fn zone(&self) -> std::result::Result<TimeZone, String> {
        jurisdiction::time_zone(&self.time_zone)
    }

    /// Date style in force: the override, else the profile's.
    #[must_use]
    pub fn date_style(&self) -> DateStyle {
        self.report
            .date_style
            .unwrap_or(self.jurisdiction.profile().date_style)
    }

    /// Paper size in force: the override, else the profile's.
    #[must_use]
    pub fn paper(&self) -> Paper {
        self.report
            .paper
            .unwrap_or(self.jurisdiction.profile().paper)
    }

    /// Accreditation body in force: the file's, else the profile's usual body.
    #[must_use]
    pub fn accreditation_body(&self) -> &str {
        if self.accreditation.body.trim().is_empty() {
            self.jurisdiction.profile().accreditation_body
        } else {
            &self.accreditation.body
        }
    }

    /// Font families in force.
    ///
    /// Implements: SRS-RPT-001
    #[must_use]
    pub fn fonts(&self) -> Fonts {
        self.report
            .fonts
            .families(self.report.orthography.unwrap_or_default())
    }
}

/// `AAANNNNNNNNNN`: an AHPRA registration number (profession code and ten digits).
fn is_ahpra(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 13
        && b[..3].iter().all(u8::is_ascii_uppercase)
        && b[3..].iter().all(u8::is_ascii_digit)
}

/// `NNDNNNNNNN`: the CLIA certificate number format.
fn is_clia(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[2] == b'D'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::{FontSet, Lab, Orthography};
    use crate::model::jurisdiction::{DateStyle, Jurisdiction, Paper};
    use crate::model::rules::Severity;

    const AU: &str = r#"
name = "Example Neuropathology Laboratory"
address = "1 Example Street, Sydney NSW 2000"
phone = "+61 2 0000 0000"
jurisdiction = "AU"
time_zone = "Australia/Sydney"
report_id_prefix = "BAT"
retention_years = 10

[accreditation]
number = "0000"
standard = "AS ISO 15189:2023"

[regulatory]
statement = "This test is an in-house IVD developed and validated by the laboratory."
in_house_ivd_class = 3
"#;

    fn lab(text: &str) -> Lab {
        toml::from_str(text).unwrap()
    }

    fn messages(lab: &Lab, severity: Severity) -> Vec<String> {
        lab.validate()
            .into_iter()
            .filter(|f| f.severity == severity)
            .map(|f| f.message)
            .collect()
    }

    /// Verifies: SRS-CFG-003, SRS-JUR-001
    #[test]
    fn australian_lab_is_valid_and_takes_profile_defaults() {
        let lab = lab(AU);
        assert!(lab.validate().is_empty(), "{:?}", lab.validate());
        assert_eq!(lab.jurisdiction, Jurisdiction::Au);
        assert_eq!(lab.date_style(), DateStyle::DayMonYear);
        assert_eq!(lab.paper(), Paper::A4);
        assert_eq!(lab.accreditation_body(), "NATA");
        assert!(lab.zone().is_ok());
    }

    /// Verifies: SRS-CFG-003
    #[test]
    fn jurisdiction_required_fields_are_errors_when_missing() {
        let lab = lab(r#"
name = "X"
jurisdiction = "AU"
time_zone = "Australia/Perth"
report_id_prefix = "BAT"
"#);
        let errors = messages(&lab, Severity::Error);
        for field in [
            "address",
            "[accreditation] number",
            "[regulatory] statement",
            "[regulatory] in_house_ivd_class",
        ] {
            assert!(
                errors.iter().any(|e| e.starts_with(field)),
                "{field} not in {errors:?}"
            );
        }
        let us = self::lab(
            r#"
name = "X"
address = "1 Main St"
jurisdiction = "US"
time_zone = "America/Chicago"
report_id_prefix = "BAT"
[regulatory]
statement = "Laboratory-developed test."
"#,
        );
        assert_eq!(
            messages(&us, Severity::Error),
            ["[identifiers] clia is required in United States"]
        );
        assert_eq!(us.date_style(), DateStyle::MonDayYear);
        assert_eq!(us.paper(), Paper::Letter);
    }

    /// Verifies: SRS-CFG-003
    #[test]
    fn values_are_checked_against_the_jurisdiction() {
        let bad = AU
            .replace("Australia/Sydney", "Europe/London")
            .replace("retention_years = 10", "retention_years = 7")
            .replace("in_house_ivd_class = 3", "in_house_ivd_class = 5")
            .replace("\"BAT\"", "\"bat-1\"");
        let lab = lab(&bad);
        let errors = messages(&lab, Severity::Error);
        assert!(errors.iter().any(|e| e.contains("retention_years 7")));
        assert!(errors.iter().any(|e| e.contains("in_house_ivd_class 5")));
        assert!(errors.iter().any(|e| e.contains("report_id_prefix")));
        let warnings = messages(&lab, Severity::Warning);
        assert!(warnings.iter().any(|w| w.contains("outside Australia")));

        let class4 = self::lab(&AU.replace("in_house_ivd_class = 3", "in_house_ivd_class = 4"));
        assert!(messages(&class4, Severity::Warning)[0].contains("ARTG"));

        let zone = self::lab(&AU.replace("Australia/Sydney", "Australia/Gotham"));
        assert!(messages(&zone, Severity::Error)[0].starts_with("time_zone"));

        let clia = self::lab(&format!("{AU}\n[identifiers]\nclia = \"12X3456789\"\n"));
        assert!(messages(&clia, Severity::Error)[0].contains("clia"));
        assert!(super::is_clia("05D1234567"));

        assert!(toml::from_str::<Lab>(&format!("{AU}\nunknown = 1\n")).is_err());
        assert!(toml::from_str::<Lab>(&AU.replace("\"AU\"", "\"NZ\"")).is_err());
        assert_eq!(
            self::lab(&AU.replace("\"AU\"", "\"GB\"")).jurisdiction,
            Jurisdiction::Uk
        );
    }

    /// Verifies: SRS-RPT-001
    #[test]
    fn font_set_defaults_to_source_and_sarasa_takes_an_orthography() {
        let lab = lab(AU);
        assert_eq!(lab.report.fonts, FontSet::Source);
        assert_eq!(lab.fonts().text, "Source Sans 3");
        assert_eq!(lab.fonts().mono, "JetBrains Mono");

        let sarasa = self::lab(&format!("{AU}\n[report]\nfonts = \"sarasa\"\n"));
        assert_eq!(sarasa.fonts().text, "Sarasa UI SC");
        assert_eq!(sarasa.fonts().mono, "Sarasa Mono SC");
        assert!(sarasa.validate().is_empty());

        let japanese = self::lab(&format!(
            "{AU}\n[report]\nfonts = \"sarasa\"\northography = \"J\"\ndate_style = \"iso\"\n"
        ));
        assert_eq!(japanese.report.orthography, Some(Orthography::J));
        assert_eq!(japanese.fonts().heading, "Sarasa UI J");
        assert_eq!(japanese.date_style(), DateStyle::Iso);

        let ignored = self::lab(&format!("{AU}\n[report]\northography = \"K\"\n"));
        assert!(messages(&ignored, Severity::Warning)[0].contains("ignored"));
        assert!(toml::from_str::<Lab>(&format!("{AU}\n[report]\nfonts = \"comic\"\n")).is_err());
    }
}
