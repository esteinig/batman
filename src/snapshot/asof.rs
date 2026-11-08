// SPDX-License-Identifier: AGPL-3.0-or-later
//! As-of selection: the state of a classifier at a cut-off, using only updates written at or
//! before it, with its stability streak and lag.

use std::cmp::Ordering;

use jiff::Timestamp;

use crate::ingest::robin::scores::{ScoreRow, ScoreSeries};
use crate::model::snapshot::{
    ClassScore, ClassifierSnapshot, ClassifierStatus, SERIES_TOP_N, SeriesPoint,
};

/// The classifier's state at `cutoff`.
///
/// Updates after `cutoff` are never used. With no update at or before `cutoff` the status is
/// [`ClassifierStatus::NoResult`].
///
/// Implements: SRS-SNP-002, SRS-SNP-003
#[must_use]
pub fn as_of(series: &ScoreSeries, cutoff: Timestamp) -> ClassifierSnapshot {
    let rows: Vec<&ScoreRow> = series.rows.iter().filter(|r| r.time <= cutoff).collect();
    let Some(latest) = rows.last() else {
        return ClassifierSnapshot::empty(ClassifierStatus::NoResult);
    };
    let points: Vec<SeriesPoint> = rows
        .iter()
        .map(|row| SeriesPoint {
            time: row.time,
            number_probes: row.number_probes,
            top: top_n(&series.classes, &row.scores_pct, SERIES_TOP_N),
        })
        .collect();

    let top = points.last().and_then(|p| p.top.first()).cloned();
    let top_label = top.as_ref().map(|t| t.label.as_str());
    let streak: Vec<&SeriesPoint> = points
        .iter()
        .rev()
        .take_while(|p| p.top.first().map(|t| t.label.as_str()) == top_label)
        .collect();
    let stable_since = streak.last().map(|p| p.time);

    ClassifierSnapshot {
        status: ClassifierStatus::Ok,
        result_time: Some(latest.time),
        lag_s: Some(seconds_between(latest.time, cutoff)),
        number_probes: latest.number_probes,
        n_updates: count(rows.len()),
        top_class: top.as_ref().map(|t| t.label.clone()),
        top_pct: top.as_ref().map(|t| t.pct),
        stable_updates: count(streak.len()),
        stable_since,
        stable_s: stable_since.map(|since| seconds_between(since, latest.time)),
        scores_pct: series
            .classes
            .iter()
            .cloned()
            .zip(latest.scores_pct.iter().copied())
            .collect(),
        series: points,
    }
}

/// The `n` highest-scoring classes, highest first; equal scores sort by label.
#[must_use]
pub fn top_n(classes: &[String], scores_pct: &[f64], n: usize) -> Vec<ClassScore> {
    let mut all: Vec<ClassScore> = classes
        .iter()
        .zip(scores_pct)
        .map(|(label, pct)| ClassScore {
            label: label.clone(),
            pct: *pct,
        })
        .collect();
    all.sort_by(|a, b| match b.pct.total_cmp(&a.pct) {
        Ordering::Equal => a.label.cmp(&b.label),
        other => other,
    });
    all.truncate(n);
    all
}

fn seconds_between(from: Timestamp, to: Timestamp) -> i64 {
    to.duration_since(from).as_secs()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use jiff::Timestamp;

    use super::{as_of, top_n};
    use crate::ingest::robin::scores::{ScoreRow, ScoreSeries};
    use crate::model::ClassifierId;
    use crate::model::provenance::InputFile;
    use crate::model::snapshot::ClassifierStatus;

    pub(crate) fn t(minutes: i64) -> Timestamp {
        Timestamp::from_second(1_793_709_062 + minutes * 60).unwrap()
    }

    /// A series with classes A and B; `rows` are `(minutes after T0, score A, score B, probes)`.
    pub(crate) fn series(rows: &[(i64, f64, f64, u64)]) -> ScoreSeries {
        ScoreSeries {
            classifier: ClassifierId::Sturgeon,
            classes: vec!["A".into(), "B".into()],
            rows: rows
                .iter()
                .map(|&(m, a, b, p)| ScoreRow {
                    time: t(m),
                    number_probes: Some(p),
                    scores_pct: vec![a, b],
                })
                .collect(),
            source: InputFile {
                path: "s.csv".into(),
                size: 0,
                modified: Timestamp::UNIX_EPOCH,
                sha256: String::new(),
            },
        }
    }

    /// Verifies: SRS-SNP-002
    #[test]
    fn updates_after_the_cutoff_are_never_used() {
        let s = series(&[
            (10, 60.0, 40.0, 100),
            (20, 70.0, 30.0, 200),
            (30, 10.0, 90.0, 300),
        ]);
        let snap = as_of(&s, t(25));
        assert_eq!(snap.status, ClassifierStatus::Ok);
        assert_eq!(snap.n_updates, 2);
        assert_eq!(snap.result_time, Some(t(20)));
        assert_eq!(snap.lag_s, Some(300));
        assert_eq!(snap.number_probes, Some(200));
        assert_eq!(snap.top_class.as_deref(), Some("A"));
        assert!(snap.series.iter().all(|p| p.time <= t(25)));
    }

    /// Verifies: SRS-SNP-002
    #[test]
    fn an_update_exactly_at_the_cutoff_is_used() {
        let s = series(&[(10, 60.0, 40.0, 100), (20, 10.0, 90.0, 200)]);
        assert_eq!(as_of(&s, t(20)).top_class.as_deref(), Some("B"));
        assert_eq!(as_of(&s, t(20)).lag_s, Some(0));
    }

    /// Verifies: SRS-SNP-002
    #[test]
    fn no_update_before_the_cutoff_is_no_result() {
        let s = series(&[(30, 60.0, 40.0, 100)]);
        let snap = as_of(&s, t(29));
        assert_eq!(snap.status, ClassifierStatus::NoResult);
        assert!(snap.top_class.is_none());
        assert_eq!(snap.n_updates, 0);
    }

    /// Verifies: SRS-SNP-003
    #[test]
    fn stability_counts_the_latest_unbroken_streak() {
        let s = series(&[
            (0, 60.0, 40.0, 1),
            (10, 40.0, 60.0, 2),
            (20, 30.0, 70.0, 3),
            (30, 20.0, 80.0, 4),
            (40, 55.0, 45.0, 5),
            (50, 51.0, 49.0, 6),
        ]);
        let snap = as_of(&s, t(60));
        assert_eq!(snap.top_class.as_deref(), Some("A"));
        assert_eq!(snap.stable_updates, 2);
        assert_eq!(snap.stable_since, Some(t(40)));
        assert_eq!(snap.stable_s, Some(600));

        let snap = as_of(&s, t(35));
        assert_eq!(snap.top_class.as_deref(), Some("B"));
        assert_eq!(snap.stable_updates, 3);
        assert_eq!(snap.stable_s, Some(1200));
    }

    /// Verifies: SRS-SNP-003
    #[test]
    fn ties_go_to_the_label_that_sorts_first() {
        let top = top_n(
            &["B".into(), "A".into(), "C".into()],
            &[50.0, 50.0, 10.0],
            2,
        );
        assert_eq!(top[0].label, "A");
        assert_eq!(top[1].label, "B");
        assert_eq!(top.len(), 2);
    }
}
