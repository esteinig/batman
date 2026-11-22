// SPDX-License-Identifier: AGPL-3.0-or-later
//! Verification of the plots. Every drawn element is checked against values worked out here,
//! independently of the chart code, from the snapshot data and from decisions on snapshots
//! frozen directly at each time point (not rewound):
//!
//! - the time axis: T0 at the left edge, each time point at the centre of an equal column,
//!   linear in between;
//! - every point of every line is an update at or before the cut-off, at its own time and value,
//!   and lines break where a value is unknown instead of bridging the gap;
//! - downsampled lines keep the first and last update and only real updates;
//! - every marker sits at its time point with the score, tier, stability, gate and support of
//!   that time point's own decision;
//! - every heading gives the call that the report at that time point gives in its headline;
//! - threshold and data-gate lines are the values in the rules;
//! - the text alternative states the call at every time point;
//! - the rendered page prints every heading and marker label;
//! - lineage bars are the sums of the class scores by lineage.

#![allow(clippy::unwrap_used, reason = "tests")]
#![allow(
    clippy::format_push_string,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::struct_excessive_bools,
    clippy::trivially_copy_pass_by_ref,
    reason = "verification test code: short names follow the requirement text"
)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use batman::decide::ProposedResult;
use batman::decide::integrate::IntegratedState;
use batman::decide::tiers::Tier;
use batman::model::ClassifierId;
use batman::model::labels::LabelMap;
use batman::model::rules::Rules;
use batman::model::snapshot::Snapshot;
use batman::report::charts::{Chart, MAX_POINTS};
use batman::snapshot::timepoint::Timepoint;
use common::{decide_on, draft_of, fixture, freeze_at, snapshot_file};
use jiff::Timestamp;

const EPS: f64 = 1e-9;

/// Position of `minutes` since T0 on an axis with time points at `stages` (minutes): T0 at 0,
/// time point i at (i + ½) / n, linear in between, held after the last.
fn axis(stages: &[f64], minutes: f64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a handful of stages")]
    let n = stages.len() as f64;
    let mut knots = vec![(0.0, 0.0)];
    #[expect(clippy::cast_precision_loss, reason = "a handful of stages")]
    knots.extend(
        stages
            .iter()
            .enumerate()
            .map(|(i, m)| (*m, (i as f64 + 0.5) / n)),
    );
    for w in knots.windows(2) {
        let ((m0, x0), (m1, x1)) = (w[0], w[1]);
        if minutes <= m1 {
            return x0 + (minutes - m0) / (m1 - m0) * (x1 - x0);
        }
    }
    knots.last().unwrap().1
}

fn minutes(t0: Timestamp, t: Timestamp) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "seconds in a run")]
    let s = t.duration_since(t0).as_secs() as f64;
    s / 60.0
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

fn code(id: ClassifierId) -> &'static str {
    match id {
        ClassifierId::Sturgeon => "ST",
        ClassifierId::Nanodx => "ND",
        ClassifierId::Pannanodx => "PN",
        ClassifierId::RandomForest => "RF",
        ClassifierId::Marlin => "ML",
    }
}

fn tier_word(t: Option<Tier>) -> &'static str {
    match t {
        Some(Tier::High) => "High",
        Some(Tier::Medium) => "Med",
        Some(Tier::Low) => "Low",
        None => "—",
    }
}

/// The heading a time point's own decision gives on the overview.
fn call_of(p: &ProposedResult) -> String {
    let i = &p.integrated;
    match i.state {
        IntegratedState::Discordant => "Discordant".into(),
        s if s.is_call() => i.cns5_type.clone().or_else(|| i.family.clone()).unwrap(),
        _ => "No call".into(),
    }
}

/// Text without whitespace or soft hyphens, to find wrapped labels in page text.
fn bare(t: &str) -> String {
    t.chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{ad}')
        .collect()
}

/// Every point of `chart`'s series named `name`, all segments.
fn points<'a>(chart: &'a Chart, name: &str) -> Vec<&'a [f64; 2]> {
    chart
        .series
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.segments.iter().flatten().collect())
        .unwrap_or_default()
}

/// The report's time points and, for each, a snapshot frozen directly at it and its decision.
struct Reference {
    stages: Vec<f64>,
    snapshots: Vec<Snapshot>,
    decisions: Vec<ProposedResult>,
}

fn reference(sample: &Path, rules: &Path, labels: &Path, tps: &[&str]) -> Reference {
    let snapshots: Vec<Snapshot> = tps.iter().map(|tp| freeze_at(sample, rules, tp)).collect();
    Reference {
        stages: tps
            .iter()
            .map(|tp| f64::from(tp.parse::<Timepoint>().unwrap().minutes()))
            .collect(),
        decisions: snapshots
            .iter()
            .map(|s| decide_on(s, rules, labels))
            .collect(),
        snapshots,
    }
}

/// Verifies: SRS-RPT-006, SRS-SNP-005
#[test]
#[expect(clippy::too_many_lines, reason = "one check per chart element")]
fn every_element_of_the_fixture_charts_matches_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let sample = fixture("robin/TEST001");
    let rules_path = fixture("config/rules.toml");
    let labels_path = fixture("config/labels.csv");
    let rules = Rules::load(&rules_path).unwrap().value;
    let labels = LabelMap::load(&labels_path).unwrap().value;
    let tps = ["30m", "1h", "2h", "4h"];
    let r = reference(&sample, &rules_path, &labels_path, &tps);
    let snap = snapshot_file(dir.path(), &sample, &rules_path, "4h");
    let d = draft_of(&snap, &rules_path, &labels_path);
    let current = &r.snapshots[3];
    let t0 = current.t0;
    let x_at = |m: f64| axis(&r.stages, m);
    let mut errors: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        if !ok {
            errors.push(what);
        }
    };

    // The time axis.
    let o = &d.model.charts.overview;
    let ticks: Vec<(&str, f64)> = o
        .x_ticks
        .iter()
        .map(|t| (t.label.as_str(), t.value))
        .collect();
    let want: Vec<(String, f64)> = std::iter::once(("T0".to_owned(), 0.0))
        .chain(
            tps.iter()
                .zip(&r.stages)
                .map(|(tp, m)| (format!("T0+{tp}"), x_at(*m))),
        )
        .collect();
    check(
        ticks.len() == want.len()
            && ticks
                .iter()
                .zip(&want)
                .all(|(a, b)| a.0 == b.0 && close(a.1, b.1)),
        format!("axis ticks {ticks:?}, expected {want:?}"),
    );

    // Overview: one line per classifier, one point per update, at its time and top score.
    for id in ClassifierId::ALL {
        let name = format!("{} {}", code(id), id.display_name());
        let series = &current.classifiers[&id].series;
        let pts = points(o, &name);
        check(
            pts.len() == series.len(),
            format!("{name}: {} points for {} updates", pts.len(), series.len()),
        );
        for (p, u) in pts.iter().zip(series) {
            check(
                close(p[0], x_at(minutes(t0, u.time))) && close(p[1], u.top[0].pct),
                format!(
                    "{name}: point {p:?} is not update {} {}",
                    u.time, u.top[0].pct
                ),
            );
            check(
                u.time <= current.cutoff,
                format!("{name}: update after the cut-off"),
            );
        }
    }
    // Overview markers and headings, from each time point's own decision.
    for (i, (tp, p)) in tps.iter().zip(&r.decisions).enumerate() {
        let x = x_at(r.stages[i]);
        let at: Vec<_> = o.markers.iter().filter(|m| m.stage == i).collect();
        let with_result: Vec<_> = ClassifierId::ALL
            .iter()
            .filter_map(|id| {
                p.classifiers
                    .get(id)
                    .and_then(|c| c.top_pct.map(|s| (*id, c, s)))
            })
            .collect();
        check(
            at.len() == with_result.len(),
            format!(
                "{tp}: {} markers for {} results",
                at.len(),
                with_result.len()
            ),
        );
        for (id, c, score) in with_result {
            let label = format!(
                "{} {score:.0} {}{}{}",
                code(id),
                tier_word(c.tier),
                if c.stable { " ✔" } else { "" },
                if c.gate.passed { "" } else { " · below gate" }
            );
            let m = at
                .iter()
                .find(|m| m.lines[0].starts_with(&format!("{} ", code(id))));
            check(
                m.is_some_and(|m| {
                    close(m.x, x)
                        && close(m.y, score)
                        && m.lines[0] == label
                        && m.strong == p.integrated.supporting.contains(&id)
                }),
                format!("{tp} {id}: marker {m:?}, expected {label} at ({x}, {score})"),
            );
        }
        let ms = &o.milestones[i];
        check(
            ms.call == call_of(p),
            format!("{tp}: heading {:?}, decision {:?}", ms.call, call_of(p)),
        );
        check(
            ms.current == (i == 3),
            format!("{tp}: current {}", ms.current),
        );
        let label = tp.parse::<Timepoint>().unwrap().label();
        check(
            o.alt
                .contains(&format!("{label}: {} ({})", ms.call, ms.detail)),
            format!("{tp}: text alternative lacks the call: {}", o.alt),
        );
    }
    // Each heading equals the headline of the report issued at that time point.
    for (tp, p) in tps.iter().zip(&r.decisions) {
        let s = snapshot_file(dir.path(), &sample, &rules_path, tp);
        let h = &draft_of(&s, &rules_path, &labels_path).model.headline;
        if p.integrated.state.is_call() {
            check(
                h.headline == call_of(p),
                format!(
                    "{tp}: headline {:?} vs heading {:?}",
                    h.headline,
                    call_of(p)
                ),
            );
        } else {
            check(!h.is_call, format!("{tp}: headline names a class"));
        }
    }

    // Each classifier's own timeline.
    for row in &d.model.classifiers {
        let id = ClassifierId::ALL
            .iter()
            .copied()
            .find(|c| c.display_name() == row.name)
            .unwrap();
        let c = &row.trend;
        let cr = rules.for_classifier(id).unwrap();
        let th: Vec<f64> = c.thresholds.iter().map(|t| t.value).collect();
        check(
            th == [cr.tier_high, cr.tier_medium],
            format!("{id}: thresholds {th:?}"),
        );
        let series = &current.classifiers[&id].series;
        let display = |raw: &str| {
            labels.get(id, raw).map_or_else(
                || format!("{raw} (not in label map)"),
                |l| l.display_name.clone(),
            )
        };
        let latest: Vec<&str> = series
            .last()
            .unwrap()
            .top
            .iter()
            .take(3)
            .map(|t| t.label.as_str())
            .collect();
        let names: Vec<String> = c.series.iter().map(|s| s.name.clone()).collect();
        let want_names: Vec<String> = latest.iter().map(|l| display(l)).collect();
        check(
            names == want_names,
            format!("{id}: lines {names:?}, expected {want_names:?}"),
        );
        for (s, raw) in c.series.iter().zip(&latest) {
            // Expected runs: consecutive updates in which the class is among the top classes.
            let mut runs: Vec<Vec<[f64; 2]>> = vec![Vec::new()];
            for u in series {
                match u.top.iter().find(|t| t.label == *raw) {
                    Some(t) => runs
                        .last_mut()
                        .unwrap()
                        .push([x_at(minutes(t0, u.time)), t.pct]),
                    None => {
                        if !runs.last().unwrap().is_empty() {
                            runs.push(Vec::new());
                        }
                    }
                }
            }
            runs.retain(|r| !r.is_empty());
            let same = s.segments.len() == runs.len()
                && s.segments.iter().zip(&runs).all(|(a, b)| {
                    a.len() == b.len()
                        && a.iter()
                            .zip(b)
                            .all(|(p, q)| close(p[0], q[0]) && close(p[1], q[1]))
                });
            check(
                same,
                format!("{id} {raw}: segments {:?}, expected {runs:?}", s.segments),
            );
        }
        for (i, (tp, p)) in tps.iter().zip(&r.decisions).enumerate() {
            let dec = &p.classifiers[&id];
            let ms = &c.milestones[i];
            match (&dec.top_class, dec.top_pct) {
                (Some(top), Some(score)) => {
                    check(
                        ms.call == display(top),
                        format!("{id} {tp}: heading {:?}", ms.call),
                    );
                    let m = c.markers.iter().find(|m| m.stage == i);
                    let reportable = dec.gate.passed && dec.stable && dec.tier == Some(Tier::High);
                    check(
                        m.is_some_and(|m| {
                            close(m.y, score)
                                && close(m.x, x_at(r.stages[i]))
                                && m.strong == reportable
                        }),
                        format!("{id} {tp}: marker {m:?}, expected {score}"),
                    );
                }
                _ => check(
                    ms.call == "No result",
                    format!("{id} {tp}: heading {:?}", ms.call),
                ),
            }
        }
    }

    // CpG sites.
    let depth = &d.model.charts.depth;
    for id in ClassifierId::ALL
        .into_iter()
        .filter(|c| c.has_probe_count())
    {
        let name = format!("{} {}", code(id), id.display_name());
        let series = &current.classifiers[&id].series;
        let pts = points(depth, &name);
        #[expect(clippy::cast_precision_loss, reason = "CpG counts")]
        let ok = pts.len() == series.len()
            && pts.iter().zip(series).all(|(p, u)| {
                close(p[0], x_at(minutes(t0, u.time)))
                    && close(p[1], u.number_probes.unwrap() as f64)
            });
        check(ok, format!("{name}: CpG points differ"));
    }
    #[expect(clippy::cast_precision_loss, reason = "CpG counts")]
    let gate_lines: Vec<f64> = {
        let mut g: Vec<u64> = ClassifierId::ALL
            .iter()
            .map(|id| rules.for_classifier(*id).unwrap().min_probes)
            .filter(|g| *g > 0)
            .collect();
        g.sort_unstable();
        g.dedup();
        g.into_iter().map(|g| g as f64).collect()
    };
    let th: Vec<f64> = depth.thresholds.iter().map(|t| t.value).collect();
    check(
        th == gate_lines,
        format!("gate lines {th:?}, expected {gate_lines:?}"),
    );
    for (i, (tp, p)) in tps.iter().zip(&r.decisions).enumerate() {
        let n = p.classifiers.len();
        let passed = p
            .classifiers
            .values()
            .filter(|c| c.top_class.is_some() && c.gate.passed)
            .count();
        let want = format!("{passed} of {n} past the gate");
        check(
            depth.milestones[i].call == want,
            format!(
                "{tp}: CpG heading {:?}, expected {want}",
                depth.milestones[i].call
            ),
        );
    }
    let top = depth
        .series
        .iter()
        .flat_map(|s| s.segments.iter().flatten())
        .map(|p| p[1])
        .fold(0.0, f64::max);
    check(
        depth.y_max >= top && depth.y_max >= gate_lines[0],
        format!("y axis {} below the data", depth.y_max),
    );

    // The rendered timeline page prints every heading and every overview label.
    let page = bare(&d.rendered.pages[1]);
    for ms in &o.milestones {
        check(
            page.contains(&bare(&ms.call)),
            format!("page 2 lacks heading {:?}", ms.call),
        );
    }
    for m in &o.markers {
        check(
            page.contains(&bare(&m.lines[0])),
            format!("page 2 lacks label {:?}", m.lines[0]),
        );
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// A long synthetic Sturgeon run, one update a minute, with eight classes: the class `C8` leads
/// in the first and last thirds and is outside the top five in the middle third.
fn long_run(dir: &Path) -> std::path::PathBuf {
    let s = dir.join("TEST001");
    fs::create_dir_all(&s).unwrap();
    fs::copy(fixture("robin/TEST001/master.csv"), s.join("master.csv")).unwrap();
    let mut body = String::from("timestamp,C1,C2,C3,C4,C5,C6,C7,C8,number_probes\n");
    for m in 1..=600_u32 {
        let middle = (200..400).contains(&m);
        let mut v = [0.10, 0.09, 0.08, 0.07, 0.06, 0.05, 0.04, 0.51];
        if middle {
            v = [0.40, 0.20, 0.15, 0.10, 0.08, 0.04, 0.02, 0.01];
        }
        let cells: Vec<String> = v.iter().map(|x| format!("{x:.4}")).collect();
        body.push_str(&format!(
            "{},{},{}\n",
            common::ms(f64::from(m)),
            cells.join(","),
            100 * m
        ));
    }
    fs::write(s.join("sturgeon_scores.csv"), body).unwrap();
    s
}

/// Verifies: SRS-RPT-006
#[test]
fn long_lines_are_downsampled_to_real_updates_and_gaps_are_not_bridged() {
    let dir = tempfile::tempdir().unwrap();
    let sample = long_run(dir.path());
    let rules = fixture("config/rules.toml");
    let labels = fixture("config/labels.csv");
    let snap = snapshot_file(dir.path(), &sample, &rules, "8h");
    let current = freeze_at(&sample, &rules, "8h");
    let d = draft_of(&snap, &rules, &labels);
    let stages: Vec<f64> = d
        .model
        .charts
        .overview
        .x_ticks
        .iter()
        .skip(1)
        .map(|t| {
            f64::from(
                t.label
                    .trim_start_matches("T0+")
                    .parse::<Timepoint>()
                    .unwrap()
                    .minutes(),
            )
        })
        .collect();
    assert_eq!(stages, [30.0, 60.0, 120.0, 240.0, 480.0]);
    let series = &current.classifiers[&ClassifierId::Sturgeon].series;
    assert_eq!(series.len(), 480);
    let x_of =
        |u: &batman::model::snapshot::SeriesPoint| axis(&stages, minutes(current.t0, u.time));
    // Overview: at most 200 points, the first and last update kept, every point a real update.
    let pts = points(&d.model.charts.overview, "ST Sturgeon");
    assert_eq!(pts.len(), MAX_POINTS);
    assert!(close(pts[0][0], x_of(&series[0])) && close(pts[0][1], series[0].top[0].pct));
    let last = series.last().unwrap();
    assert!(close(pts.last().unwrap()[0], x_of(last)));
    for p in &pts {
        assert!(
            series
                .iter()
                .any(|u| close(p[0], x_of(u)) && close(p[1], u.top[0].pct)),
            "{p:?} is not an update"
        );
    }
    // Sturgeon's own timeline: C8 is drawn in two runs, nothing in the middle third.
    let trend = &d
        .model
        .classifiers
        .iter()
        .find(|r| r.name == "Sturgeon")
        .unwrap()
        .trend;
    let c8 = trend
        .series
        .iter()
        .find(|s| s.name.starts_with("C8"))
        .unwrap();
    assert_eq!(
        c8.segments.len(),
        2,
        "{:?}",
        c8.segments.iter().map(Vec::len).collect::<Vec<_>>()
    );
    let (gap_from, gap_to) = (x_of(&series[198]), x_of(&series[399]));
    for p in c8.segments.iter().flatten() {
        assert!(
            p[0] <= gap_from + EPS || p[0] >= gap_to - EPS,
            "C8 drawn in the gap at {p:?}"
        );
    }
    assert!(c8.segments[0].last().unwrap()[0] <= gap_from + EPS);
    assert!(c8.segments[1][0][0] >= gap_to - EPS);
}

/// Verifies: SRS-RPT-006
#[test]
fn each_data_gate_has_its_own_line() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules.toml");
    let text = fs::read_to_string(fixture("config/rules.toml")).unwrap();
    // NanoDX gets its own gate of 6,000.
    let i = text.find("[classifier.nanodx]").unwrap();
    let j = i + text[i..].find("min_probes = 5000").unwrap();
    let text = format!(
        "{}min_probes = 6000{}",
        &text[..j],
        &text[j + "min_probes = 5000".len()..]
    );
    fs::write(&rules, text).unwrap();
    let sample = fixture("robin/TEST001");
    let snap = snapshot_file(dir.path(), &sample, &rules, "2h");
    let d = draft_of(&snap, &rules, &fixture("config/labels.csv"));
    let lines: Vec<(f64, &str)> = d
        .model
        .charts
        .depth
        .thresholds
        .iter()
        .map(|t| (t.value, t.label.as_str()))
        .collect();
    assert_eq!(
        lines,
        [(5000.0, "gate 5,000 ST PN"), (6000.0, "gate 6,000 ND")]
    );
}

/// Verifies: SRS-RPT-013
#[test]
fn lineage_bars_are_the_sums_of_the_class_scores() {
    let dir = tempfile::tempdir().unwrap();
    let rules = fixture("config/rules_leukaemia.toml");
    let labels_path = fixture("config/labels_leukaemia.csv");
    let sample = fixture("robin/LEUK001");
    let r = Rules::load(&rules).unwrap();
    let snapshot = {
        let s = batman::ingest::robin::RobinSample::load(&sample).unwrap();
        let check = batman::ingest::robin::panel::check(
            &s.run,
            &r.value,
            &fixture("robin/resources/AML_panel_name_uniq.bed"),
        )
        .unwrap();
        batman::snapshot::freeze::build(&batman::snapshot::freeze::Request {
            sample: &s,
            rules: &r,
            panel: &check,
            timepoint: "2h".parse().unwrap(),
            t0: None,
            now: "2026-11-19T00:00:00Z".parse().unwrap(),
        })
        .unwrap()
    };
    let path = dir.path().join("snap.json");
    batman::snapshot::freeze::write(&snapshot, &path).unwrap();
    let d = batman::render::draft(&batman::render::DraftRequest {
        snapshot: &path,
        request: &fixture("config/request_leukaemia.json"),
        lab: &fixture("config/lab.toml"),
        rules: &rules,
        labels: &labels_path,
        history: &[],
        kind: batman::report::status::ReportKind::Provisional,
        review: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap();
    let labels = LabelMap::load(&labels_path).unwrap().value;
    let mut want: BTreeMap<String, f64> = BTreeMap::new();
    for (raw, pct) in &snapshot.classifiers[&ClassifierId::Marlin].scores_pct {
        let lineage = labels
            .get(ClassifierId::Marlin, raw)
            .unwrap()
            .lineage
            .clone();
        *want.entry(lineage).or_default() += pct;
    }
    let bars = &d.model.classifiers[0].lineages.as_ref().unwrap().bars;
    assert_eq!(bars.len(), want.len());
    for w in bars.windows(2) {
        assert!(w[0].pct >= w[1].pct, "not largest first");
    }
    for b in bars {
        assert!(
            close(b.pct, want[&b.lineage]),
            "{}: {} vs {}",
            b.lineage,
            b.pct,
            want[&b.lineage]
        );
        assert!(close(b.value, b.pct / 100.0));
        assert_eq!(b.score, format!("{:.1}", want[&b.lineage]));
    }
    let alt = &d.model.classifiers[0].lineages.as_ref().unwrap().alt;
    for b in bars {
        assert!(alt.contains(&format!("{} {}", b.lineage, b.score)), "{alt}");
    }
}
