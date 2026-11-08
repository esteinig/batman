// SPDX-License-Identifier: AGPL-3.0-or-later
//! Time points after T0: `"2h"`, `"90m"`, `"1h30m"`.

use std::fmt;
use std::str::FromStr;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Longest time point accepted: 7 days.
const MAX_MINUTES: u32 = 7 * 24 * 60;

/// A time point after sequencing start (T0), in whole minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timepoint {
    minutes: u32,
}

impl Timepoint {
    /// A time point `minutes` after T0.
    ///
    /// # Errors
    ///
    /// If `minutes` is 0 or more than 7 days.
    pub fn from_minutes(minutes: u32) -> Result<Self, String> {
        if minutes == 0 || minutes > MAX_MINUTES {
            return Err(format!(
                "time point must be between 1 minute and 7 days, got {minutes} min"
            ));
        }
        Ok(Self { minutes })
    }

    /// Minutes after T0.
    #[must_use]
    pub fn minutes(self) -> u32 {
        self.minutes
    }

    /// Duration after T0.
    #[must_use]
    pub fn duration(self) -> SignedDuration {
        SignedDuration::from_mins(i64::from(self.minutes))
    }

    /// The data cut-off for a run that started at `t0`.
    ///
    /// Implements: SRS-SNP-001
    #[must_use]
    pub fn cutoff(self, t0: Timestamp) -> Timestamp {
        t0.saturating_add(self.duration()).unwrap_or(Timestamp::MAX)
    }

    /// ISO 8601 duration, e.g. `PT2H`, `PT1H30M`.
    #[must_use]
    pub fn iso8601(self) -> String {
        let (h, m) = (self.minutes / 60, self.minutes % 60);
        match (h, m) {
            (0, m) => format!("PT{m}M"),
            (h, 0) => format!("PT{h}H"),
            (h, m) => format!("PT{h}H{m}M"),
        }
    }

    /// Report form, e.g. `T0 + 2 h 00 min`.
    #[must_use]
    pub fn label(self) -> String {
        format!("T0 + {} h {:02} min", self.minutes / 60, self.minutes % 60)
    }
}

impl FromStr for Timepoint {
    type Err = String;

    /// Parses `<n>h`, `<n>m` or `<n>h<n>m` (case-insensitive).
    ///
    /// Implements: SRS-SNP-001
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || format!("{s:?} is not a time point like 1h, 90m or 1h30m");
        let text = s.trim().to_ascii_lowercase();
        let (hours, rest) = match text.split_once('h') {
            Some((h, rest)) => (Some(h), rest),
            None => (None, text.as_str()),
        };
        let minutes = match rest {
            "" => None,
            m => Some(m.strip_suffix('m').ok_or_else(bad)?),
        };
        if hours.is_none() && minutes.is_none() {
            return Err(bad());
        }
        let number = |part: Option<&str>| -> Result<u32, String> {
            match part {
                None => Ok(0),
                Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                    p.parse().map_err(|_| bad())
                }
                Some(_) => Err(bad()),
            }
        };
        let (h, m) = (number(hours)?, number(minutes)?);
        let total = h
            .checked_mul(60)
            .and_then(|h| h.checked_add(m))
            .ok_or_else(bad)?;
        Self::from_minutes(total).map_err(|e| format!("{s:?}: {e}"))
    }
}

impl fmt::Display for Timepoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m) = (self.minutes / 60, self.minutes % 60);
        match (h, m) {
            (0, m) => write!(f, "{m}m"),
            (h, 0) => write!(f, "{h}h"),
            (h, m) => write!(f, "{h}h{m}m"),
        }
    }
}

impl Serialize for Timepoint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Timepoint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::Timepoint;

    /// Verifies: SRS-SNP-001
    #[test]
    fn parses_hours_minutes_and_both() {
        let tp = |s: &str| s.parse::<Timepoint>().map(Timepoint::minutes);
        assert_eq!(tp("2h"), Ok(120));
        assert_eq!(tp("90m"), Ok(90));
        assert_eq!(tp("1h30m"), Ok(90));
        assert_eq!(tp(" 24H "), Ok(1440));
        for bad in [
            "", "h", "m", "2", "2x", "1.5h", "-1h", "0h", "1h30", "30m1h", "8d", "999999h",
        ] {
            assert!(tp(bad).is_err(), "{bad:?} should not parse");
        }
    }

    /// Verifies: SRS-SNP-001
    #[test]
    fn formats_for_files_and_reports() {
        let tp: Timepoint = "1h30m".parse().unwrap();
        assert_eq!(tp.to_string(), "1h30m");
        assert_eq!(tp.iso8601(), "PT1H30M");
        assert_eq!(tp.label(), "T0 + 1 h 30 min");
        let tp: Timepoint = "2h".parse().unwrap();
        assert_eq!(tp.iso8601(), "PT2H");
        assert_eq!(tp.label(), "T0 + 2 h 00 min");
    }

    /// Verifies: SRS-SNP-001
    #[test]
    fn cutoff_is_t0_plus_timepoint() {
        let t0 = "2026-11-03T12:31:02Z".parse().unwrap();
        let tp: Timepoint = "2h".parse().unwrap();
        assert_eq!(tp.cutoff(t0).to_string(), "2026-11-03T14:31:02Z");
    }
}
