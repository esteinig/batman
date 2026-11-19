// SPDX-License-Identifier: AGPL-3.0-or-later
//! Jurisdiction profiles: the conventions a report follows in Australia (the primary
//! jurisdiction), the United Kingdom, the United States and the European Union, and the date and
//! time formats that go with them.
//!
//! A profile supplies defaults and labels; the laboratory's `lab.toml` supplies the facts
//! (accreditation number, regulatory statement, time zone). Regulatory text is never invented
//! here: the profile only names the framework so `config-check` can ask for the right fields.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

/// A reporting jurisdiction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Jurisdiction {
    /// Australia: TGA in-house IVD framework, NATA accreditation, NPAAC requirements.
    #[serde(rename = "AU")]
    Au,
    /// United Kingdom: UKAS accreditation, MHRA, UK MDR 2002 health institution exemption.
    #[serde(rename = "UK", alias = "GB")]
    Uk,
    /// United States: CLIA (42 CFR 493), CAP accreditation where held.
    #[serde(rename = "US")]
    Us,
    /// European Union: IVDR 2017/746 Article 5(5) in-house devices, EN ISO 15189.
    #[serde(rename = "EU")]
    Eu,
}

impl Jurisdiction {
    /// All jurisdictions, primary first.
    pub const ALL: [Self; 4] = [Self::Au, Self::Uk, Self::Us, Self::Eu];

    /// The profile of this jurisdiction.
    ///
    /// Implements: SRS-JUR-001
    #[must_use]
    pub fn profile(self) -> &'static Profile {
        match self {
            Self::Au => &AU,
            Self::Uk => &UK,
            Self::Us => &US,
            Self::Eu => &EU,
        }
    }

    /// Two-letter code used in `lab.toml`.
    #[must_use]
    pub fn code(self) -> &'static str {
        self.profile().code
    }
}

impl fmt::Display for Jurisdiction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for Jurisdiction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        Self::ALL
            .into_iter()
            .find(|j| {
                j.code().eq_ignore_ascii_case(s) || (s.eq_ignore_ascii_case("GB") && *j == Self::Uk)
            })
            .ok_or_else(|| format!("unknown jurisdiction {s:?} (expected AU, UK, US or EU)"))
    }
}

/// How dates are written. Numeric day/month orders (`03/11/2026`, `11/03/2026`) are never
/// offered: they read differently across the jurisdictions batman supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DateStyle {
    /// `03-Nov-2026` (NPAAC form, with a four-digit year).
    DayMonYear,
    /// `Nov 03, 2026` (US).
    MonDayYear,
    /// `2026-11-03` (ISO 8601).
    Iso,
}

/// Paper size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Paper {
    /// ISO A4.
    A4,
    /// US Letter.
    Letter,
}

/// Field of `lab.toml` that a jurisdiction requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabField {
    /// `[accreditation] number`.
    AccreditationNumber,
    /// `[regulatory] statement`, printed on every report.
    RegulatoryStatement,
    /// `[regulatory] in_house_ivd_class` (TGA class 1 to 4).
    InHouseIvdClass,
    /// `[identifiers] clia` (CLIA certificate number).
    CliaNumber,
    /// `address`: the address of the laboratory that performed the test.
    Address,
}

/// Conventions of one jurisdiction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    /// `AU`, `UK`, `US`, `EU`.
    pub code: &'static str,
    /// Name.
    pub name: &'static str,
    /// Default report language (BCP 47); the template's spelling follows it.
    pub language: &'static str,
    /// Default paper size.
    pub paper: Paper,
    /// Default date style.
    pub date_style: DateStyle,
    /// Usual accreditation body.
    pub accreditation_body: &'static str,
    /// Label for professional registration numbers of reporters and authorisers.
    pub registration_label: &'static str,
    /// Label for the patient identifier.
    pub patient_id_label: &'static str,
    /// Regulatory framework for a laboratory-developed test, as cited in the lab's documents.
    pub framework: &'static str,
    /// Fields `lab.toml` must set.
    pub required: &'static [LabField],
    /// Minimum report retention in years where batman knows a published minimum; the lab's
    /// records policy may require longer.
    pub min_report_retention_years: Option<u32>,
    /// Prefix of IANA time zones expected for the jurisdiction (a warning if another is set).
    pub time_zone_prefixes: &'static [&'static str],
}

const AU: Profile = Profile {
    code: "AU",
    name: "Australia",
    language: "en-AU",
    paper: Paper::A4,
    date_style: DateStyle::DayMonYear,
    accreditation_body: "NATA",
    registration_label: "AHPRA",
    patient_id_label: "MRN",
    framework: "TGA in-house IVD (Therapeutic Goods (Medical Devices) Regulations 2002); NPAAC requirements; NATA accreditation to AS ISO 15189",
    required: &[
        LabField::Address,
        LabField::AccreditationNumber,
        LabField::RegulatoryStatement,
        LabField::InHouseIvdClass,
    ],
    // NPAAC Requirements for the Retention of Laboratory Records and Diagnostic Material,
    // 9th ed. 2022: anatomical pathology reports and somatic genetic reports, 10 years.
    min_report_retention_years: Some(10),
    time_zone_prefixes: &["Australia/"],
};

const UK: Profile = Profile {
    code: "UK",
    name: "United Kingdom",
    language: "en-GB",
    paper: Paper::A4,
    date_style: DateStyle::DayMonYear,
    accreditation_body: "UKAS",
    registration_label: "GMC / HCPC",
    patient_id_label: "NHS number",
    framework: "UK MDR 2002 health institution exemption; UKAS accreditation to ISO 15189",
    required: &[
        LabField::Address,
        LabField::AccreditationNumber,
        LabField::RegulatoryStatement,
    ],
    min_report_retention_years: None,
    time_zone_prefixes: &["Europe/London", "Europe/Belfast"],
};

const US: Profile = Profile {
    code: "US",
    name: "United States",
    language: "en-US",
    paper: Paper::Letter,
    date_style: DateStyle::MonDayYear,
    accreditation_body: "CAP",
    registration_label: "NPI",
    patient_id_label: "MRN",
    framework: "CLIA (42 CFR 493) laboratory-developed test; CAP accreditation where held",
    required: &[
        LabField::Address,
        LabField::CliaNumber,
        LabField::RegulatoryStatement,
    ],
    min_report_retention_years: None,
    time_zone_prefixes: &["America/", "Pacific/Honolulu", "US/"],
};

const EU: Profile = Profile {
    code: "EU",
    name: "European Union",
    language: "en",
    paper: Paper::A4,
    date_style: DateStyle::DayMonYear,
    accreditation_body: "national accreditation body",
    registration_label: "Registration",
    patient_id_label: "Patient ID",
    framework: "IVDR (EU) 2017/746 Article 5(5) in-house device; EN ISO 15189 accreditation",
    required: &[
        LabField::Address,
        LabField::AccreditationNumber,
        LabField::RegulatoryStatement,
    ],
    min_report_retention_years: None,
    time_zone_prefixes: &["Europe/"],
};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Looks up an IANA time zone in batman's bundled time zone database, so output does not
/// depend on the host's zone files.
///
/// # Errors
///
/// If `name` is not a known IANA zone.
///
/// Implements: SRS-JUR-003
pub fn time_zone(name: &str) -> Result<TimeZone, String> {
    TimeZone::get(name).map_err(|e| format!("unknown time zone {name:?}: {e}"))
}

/// The date of `ts` in `tz`, written in `style`.
///
/// Implements: SRS-JUR-002
#[must_use]
pub fn format_date(ts: Timestamp, tz: &TimeZone, style: DateStyle) -> String {
    format_civil_date(ts.to_zoned(tz.clone()).date(), style)
}

/// A calendar date without a time (e.g. a date of birth), written in `style`.
///
/// Implements: SRS-JUR-002
#[must_use]
pub fn format_civil_date(date: Date, style: DateStyle) -> String {
    let (y, m, d) = (date.year(), date.month(), date.day());
    let mon = usize::try_from(m - 1)
        .ok()
        .and_then(|i| MONTHS.get(i))
        .copied()
        .unwrap_or("???");
    match style {
        DateStyle::DayMonYear => format!("{d:02}-{mon}-{y:04}"),
        DateStyle::MonDayYear => format!("{mon} {d:02}, {y:04}"),
        DateStyle::Iso => format!("{y:04}-{m:02}-{d:02}"),
    }
}

/// The time of `ts` in `tz`: 24-hour clock with the zone abbreviation in force at that
/// instant, e.g. `14:32 AEDT`.
///
/// Implements: SRS-JUR-003
#[must_use]
pub fn format_time(ts: Timestamp, tz: &TimeZone) -> String {
    let local = ts.to_zoned(tz.clone());
    let abbreviation = tz.to_offset_info(ts).abbreviation().to_owned();
    format!("{:02}:{:02} {abbreviation}", local.hour(), local.minute())
}

/// Date and time, e.g. `03-Nov-2026 14:32 AEDT`.
///
/// Implements: SRS-JUR-002, SRS-JUR-003
#[must_use]
pub fn format_date_time(ts: Timestamp, tz: &TimeZone, style: DateStyle) -> String {
    format!("{} {}", format_date(ts, tz, style), format_time(ts, tz))
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::{
        DateStyle, Jurisdiction, Paper, format_date, format_date_time, format_time, time_zone,
    };

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    /// Verifies: SRS-JUR-001
    #[test]
    fn every_jurisdiction_has_a_profile_and_australia_is_primary() {
        assert_eq!(Jurisdiction::ALL[0], Jurisdiction::Au);
        for j in Jurisdiction::ALL {
            let p = j.profile();
            assert_eq!(p.code.parse::<Jurisdiction>(), Ok(j));
            assert!(!p.framework.is_empty());
            assert!(!p.required.is_empty());
        }
        let au = Jurisdiction::Au.profile();
        assert_eq!(au.language, "en-AU");
        assert_eq!(au.accreditation_body, "NATA");
        assert_eq!(au.date_style, DateStyle::DayMonYear);
        assert_eq!(au.min_report_retention_years, Some(10));
        assert_eq!(Jurisdiction::Us.profile().paper, Paper::Letter);
        assert_eq!("gb".parse::<Jurisdiction>(), Ok(Jurisdiction::Uk));
        assert!("NZ".parse::<Jurisdiction>().is_err());
    }

    /// Verifies: SRS-JUR-002
    #[test]
    fn dates_are_never_numeric_day_month() {
        let tz = time_zone("Australia/Sydney").unwrap();
        // 13:00 UTC on 3 Nov is already 4 Nov in Sydney (UTC+11).
        let t = ts("2026-11-03T13:00:00Z");
        assert_eq!(format_date(t, &tz, DateStyle::DayMonYear), "04-Nov-2026");
        assert_eq!(format_date(t, &tz, DateStyle::MonDayYear), "Nov 04, 2026");
        assert_eq!(format_date(t, &tz, DateStyle::Iso), "2026-11-04");
        let dob = jiff::civil::date(1970, 1, 9);
        assert_eq!(
            super::format_civil_date(dob, DateStyle::DayMonYear),
            "09-Jan-1970"
        );
        assert_eq!(
            super::format_civil_date(dob, DateStyle::MonDayYear),
            "Jan 09, 1970"
        );
        for style in [DateStyle::DayMonYear, DateStyle::MonDayYear, DateStyle::Iso] {
            assert!(!format_date(t, &tz, style).contains('/'));
        }
    }

    /// Verifies: SRS-JUR-003
    #[test]
    fn times_carry_the_zone_in_force_including_daylight_saving() {
        let t = ts("2026-11-03T03:32:00Z");
        let at = |zone: &str| format_time(t, &time_zone(zone).unwrap());
        assert_eq!(at("Australia/Sydney"), "14:32 AEDT");
        assert_eq!(at("Australia/Brisbane"), "13:32 AEST");
        assert_eq!(at("Australia/Adelaide"), "14:02 ACDT");
        assert_eq!(at("Australia/Perth"), "11:32 AWST");
        assert_eq!(at("Europe/London"), "03:32 GMT");
        assert_eq!(at("America/New_York"), "22:32 EST");
        assert_eq!(at("Europe/Berlin"), "04:32 CET");
        // Winter in Sydney, summer in London.
        let june = ts("2026-06-15T09:00:00Z");
        assert_eq!(
            format_time(june, &time_zone("Australia/Sydney").unwrap()),
            "19:00 AEST"
        );
        assert_eq!(
            format_time(june, &time_zone("Europe/London").unwrap()),
            "10:00 BST"
        );
        assert_eq!(
            format_date_time(
                t,
                &time_zone("Australia/Sydney").unwrap(),
                DateStyle::DayMonYear
            ),
            "03-Nov-2026 14:32 AEDT"
        );
        assert!(time_zone("Australia/Gotham").is_err());
    }
}
