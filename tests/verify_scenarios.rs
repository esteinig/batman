// SPDX-License-Identifier: AGPL-3.0-or-later
//! Clinical scenarios: synthetic runs written as ROBIN score files, each with the result a
//! reviewer expects at 30 min, 1 h, 2 h and 4 h, written by hand from the decision rules. Each
//! scenario is frozen and decided at every time point, and a 4 h report is rendered: its
//! headline, its time-point history and the headings of its timeline must all give the
//! expected result at each time point.
//!
//! The fixture rules apply: Sturgeon high at 95, medium at 80; NanoDX and PanNanoDX high at 50,
//! medium at 25; the random forest high at 85, medium at 65; data gate 5,000 CpG sites (none for
//! the random forest); stable after 3 updates over 15 min (random forest 2 over 30 min); two
//! high, stable classifiers needed for a concordant call; compared at the CNS5 family.
//!
//! Sturgeon, NanoDX and PanNanoDX update every 10 min from T0 + 10 min, the random forest every
//! 20 min from T0 + 20 min; CpG sites grow by 1,000 per 10 min, so the gate is passed from
//! T0 + 50 min. The scenario table is repeated in the verification protocol
//! (docs/src/developer-guide/verification.md).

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

use batman::decide::integrate::IntegratedState;
use batman::model::ClassifierId::{self, Nanodx, Pannanodx, RandomForest, Sturgeon};
use common::{
    GBM, Update, decide_on, draft_of, fixture, freeze_at, labels_file, snapshot_file, write_run,
};

const TIMEPOINTS: [&str; 4] = ["30m", "1h", "2h", "4h"];
const GLIOMA: &str = "Adult-type diffuse glioma";
const EMBRYONAL: &str = "Embryonal tumour";

/// Updates from `from` to 240 min every `step` min; `lead(minute)` gives the leading label and
/// its score.
fn run(
    from: u32,
    step: u32,
    probes: impl Fn(f64) -> u64,
    lead: impl Fn(f64) -> (&'static str, f64),
) -> Vec<Update> {
    (from..=240)
        .step_by(step as usize)
        .map(|m| {
            let minute = f64::from(m);
            let (lead, score) = lead(minute);
            Update {
                minute,
                lead,
                score,
                probes: probes(minute),
            }
        })
        .collect()
}

/// CpG sites growing by 1,000 per 10 min.
fn growing(m: f64) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "test values"
    )]
    let n = (m * 100.0) as u64;
    n
}

fn nanopore(lead: impl Fn(f64) -> (&'static str, f64)) -> Vec<Update> {
    run(10, 10, growing, lead)
}

fn forest(lead: impl Fn(f64) -> (&'static str, f64)) -> Vec<Update> {
    run(20, 20, |_| 0, lead)
}

/// The expected result at one time point: the state and the class named (CNS5 type when every
/// supporting classifier agrees on it, otherwise the family).
type Expect = (IntegratedState, Option<&'static str>);

struct Scenario {
    name: &'static str,
    runs: Vec<(ClassifierId, Vec<Update>)>,
    expect: [Expect; 4],
    /// Extra checks on the 4 h proposal.
    extra: fn(&batman::decide::ProposedResult),
}

use IntegratedState::{Concordant, Discordant, Indeterminate, InsufficientData, SingleClassifier};

const GBM_TYPE: Option<&str> = Some(GBM.2);

#[expect(clippy::too_many_lines, reason = "the scenario table")]
fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario {
            name: "S1 early concordant call",
            runs: vec![
                (Sturgeon, nanopore(|_| ("GBM", 0.97))),
                (Nanodx, nanopore(|_| ("GBM", 0.80))),
                (Pannanodx, nanopore(|_| ("GBM", 0.80))),
                (RandomForest, forest(|_| ("GBM", 0.95))),
            ],
            // 30 min: only the random forest is past a gate (it has none), with one update.
            expect: [
                (Indeterminate, None),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
            ],
            extra: |p| assert_eq!(p.integrated.supporting.len(), 4),
        },
        Scenario {
            name: "S2 late convergence",
            runs: vec![
                // The same class throughout: the streak runs from the start, the tier rises.
                (
                    Sturgeon,
                    nanopore(|m| ("GBM", if m < 100.0 { 0.50 } else { 0.97 })),
                ),
                (
                    Nanodx,
                    nanopore(|m| {
                        if m < 110.0 {
                            ("MB", 0.30)
                        } else {
                            ("GBM", 0.80)
                        }
                    }),
                ),
                (
                    Pannanodx,
                    nanopore(|m| {
                        if m < 150.0 {
                            ("MB", 0.30)
                        } else {
                            ("GBM", 0.80)
                        }
                    }),
                ),
                (RandomForest, forest(|_| ("GBM", 0.50))),
            ],
            // 2 h: Sturgeon high and stable; NanoDX moved to GBM at 110 min (2 updates).
            expect: [
                (Indeterminate, None),
                (Indeterminate, None),
                (SingleClassifier, GBM_TYPE),
                (Concordant, GBM_TYPE),
            ],
            extra: |p| assert_eq!(p.integrated.supporting, [Sturgeon, Nanodx, Pannanodx]),
        },
        Scenario {
            name: "S3 discordant families",
            runs: vec![
                (Sturgeon, nanopore(|_| ("GBM", 0.97))),
                (Nanodx, nanopore(|_| ("MB", 0.80))),
                (Pannanodx, nanopore(|_| ("GBM", 0.30))),
                (RandomForest, forest(|_| ("GBM", 0.50))),
            ],
            expect: [
                (Indeterminate, None),
                (Discordant, None),
                (Discordant, None),
                (Discordant, None),
            ],
            extra: |p| assert_eq!(p.integrated.candidates, [GLIOMA, EMBRYONAL]),
        },
        Scenario {
            name: "S4 one family, different types",
            runs: vec![
                (Sturgeon, nanopore(|_| ("GBM", 0.97))),
                (Nanodx, nanopore(|_| ("AST", 0.80))),
                (Pannanodx, nanopore(|_| ("AST", 0.80))),
                (RandomForest, forest(|_| ("AST", 0.90))),
            ],
            // Compared at the family: concordant, but only the family is named.
            expect: [
                (Indeterminate, None),
                (Concordant, Some(GLIOMA)),
                (Concordant, Some(GLIOMA)),
                (Concordant, Some(GLIOMA)),
            ],
            extra: |p| assert!(p.integrated.cns5_type.is_none()),
        },
        Scenario {
            name: "S5 top class flips every update",
            runs: vec![
                (
                    Sturgeon,
                    nanopore(|m| {
                        if (m / 10.0).rem_euclid(2.0) < 1.0 {
                            ("AST", 0.97)
                        } else {
                            ("GBM", 0.97)
                        }
                    }),
                ),
                (Nanodx, nanopore(|_| ("GBM", 0.30))),
                (Pannanodx, nanopore(|_| ("GBM", 0.30))),
                (RandomForest, forest(|_| ("GBM", 0.50))),
            ],
            // High every update but never stable: no call.
            expect: [
                (Indeterminate, None),
                (Indeterminate, None),
                (Indeterminate, None),
                (Indeterminate, None),
            ],
            extra: |p| {
                let st = &p.classifiers[&Sturgeon];
                assert_eq!(st.stable_updates, 1);
                assert!(!st.stable);
            },
        },
        Scenario {
            name: "S6 unmapped label",
            runs: vec![
                (Sturgeon, nanopore(|_| ("XYZ", 0.97))),
                (Nanodx, nanopore(|_| ("GBM", 0.30))),
                (Pannanodx, nanopore(|_| ("GBM", 0.30))),
                (RandomForest, forest(|_| ("GBM", 0.50))),
            ],
            // Sturgeon is high and stable in a label the map lacks: it does not contribute.
            expect: [
                (Indeterminate, None),
                (Indeterminate, None),
                (Indeterminate, None),
                (Indeterminate, None),
            ],
            extra: |p| {
                assert!(!p.classifiers[&Sturgeon].contributes);
                assert!(
                    p.warnings.iter().any(|w| w.contains("\"XYZ\"")),
                    "{:?}",
                    p.warnings
                );
            },
        },
        Scenario {
            name: "S7 never enough CpG sites",
            runs: vec![
                (Sturgeon, run(10, 10, |_| 4000, |_| ("GBM", 0.97))),
                (Nanodx, run(10, 10, |_| 4000, |_| ("GBM", 0.80))),
                (Pannanodx, run(10, 10, |_| 4000, |_| ("GBM", 0.80))),
            ],
            expect: [
                (InsufficientData, None),
                (InsufficientData, None),
                (InsufficientData, None),
                (InsufficientData, None),
            ],
            extra: |p| assert!(p.integrated.contributing.is_empty()),
        },
        Scenario {
            name: "S8 call reverses after 2 h",
            runs: vec![
                (Sturgeon, nanopore(|_| ("GBM", 0.97))),
                (
                    Nanodx,
                    nanopore(|m| {
                        if m <= 120.0 {
                            ("GBM", 0.80)
                        } else {
                            ("MB", 0.80)
                        }
                    }),
                ),
                (
                    Pannanodx,
                    nanopore(|m| {
                        if m <= 120.0 {
                            ("GBM", 0.80)
                        } else {
                            ("MB", 0.80)
                        }
                    }),
                ),
                (RandomForest, forest(|_| ("GBM", 0.95))),
            ],
            expect: [
                (Indeterminate, None),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
                (Discordant, None),
            ],
            extra: |p| assert_eq!(p.integrated.candidates, [GLIOMA, EMBRYONAL]),
        },
        Scenario {
            name: "S9 one classifier missing",
            runs: vec![
                (Sturgeon, nanopore(|_| ("GBM", 0.97))),
                (Nanodx, nanopore(|_| ("GBM", 0.80))),
                (RandomForest, forest(|_| ("GBM", 0.95))),
            ],
            expect: [
                (Indeterminate, None),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
            ],
            extra: |p| {
                assert_eq!(p.integrated.contributing, [Sturgeon, Nanodx, RandomForest]);
                assert!(p.classifiers[&Pannanodx].top_class.is_none());
            },
        },
        Scenario {
            name: "S10 equal top scores",
            runs: vec![
                (Sturgeon, nanopore(|_| ("AST=GBM", 0.45))),
                (Nanodx, nanopore(|_| ("GBM", 0.80))),
                (Pannanodx, nanopore(|_| ("GBM", 0.80))),
                (RandomForest, forest(|_| ("GBM", 0.95))),
            ],
            // Sturgeon's tie goes to the label that sorts first (AST), at a low tier.
            expect: [
                (Indeterminate, None),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
                (Concordant, GBM_TYPE),
            ],
            extra: |p| {
                assert_eq!(p.classifiers[&Sturgeon].top_class.as_deref(), Some("AST"));
                assert_eq!(p.integrated.supporting, [Nanodx, Pannanodx, RandomForest]);
            },
        },
    ]
}

/// What a timeline heading or the headline names for an expected result.
fn heading(e: Expect) -> String {
    match e {
        (Discordant, _) => "Discordant".into(),
        (s, Some(class)) if s.is_call() => class.into(),
        _ => "No call".into(),
    }
}

/// Verifies: SRS-DEC-001, SRS-DEC-002, SRS-DEC-003, SRS-DEC-004, SRS-DEC-005, SRS-SNP-002
/// Verifies: SRS-SNP-005, SRS-RPT-003, SRS-RPT-006
#[test]
fn every_scenario_gives_the_expected_result_at_every_time_point() {
    let rules = fixture("config/rules.toml");
    let mut failures = Vec::new();
    for s in scenarios() {
        let dir = tempfile::tempdir().unwrap();
        let labels = labels_file(dir.path());
        let sample = write_run(dir.path(), &s.runs);
        for (tp, want) in TIMEPOINTS.iter().zip(s.expect) {
            let p = decide_on(&freeze_at(&sample, &rules, tp), &rules, &labels);
            let i = &p.integrated;
            let class = i.cns5_type.as_deref().or(i.family.as_deref());
            if (i.state, class) != want {
                failures.push(format!(
                    "{} at {tp}: expected {want:?}, got {:?} {class:?}",
                    s.name, i.state
                ));
            }
            if *tp == "4h" {
                (s.extra)(&p);
            }
        }
        // The 4 h report: headline, history and timeline headings agree with the table.
        let snap = snapshot_file(dir.path(), &sample, &rules, "4h");
        let d = draft_of(&snap, &rules, &labels);
        let m = &d.model;
        let h = &m.headline;
        let shown = if h.is_call {
            h.headline.clone()
        } else if h.state == Discordant {
            "Discordant".into()
        } else {
            "No call".into()
        };
        if shown != heading(s.expect[3]) {
            failures.push(format!("{}: 4 h headline {shown:?}", s.name));
        }
        let calls: Vec<&str> = m
            .charts
            .overview
            .milestones
            .iter()
            .map(|x| x.call.as_str())
            .collect();
        let want: Vec<String> = s.expect.iter().map(|e| heading(*e)).collect();
        if calls != want {
            failures.push(format!(
                "{}: timeline headings {calls:?}, expected {want:?}",
                s.name
            ));
        }
        if m.ladder.last().map(|l| l.state) != Some(s.expect[3].0) {
            failures.push(format!("{}: history {:?}", s.name, m.ladder.last()));
        }
        // The rendered page 2 prints every heading.
        // Compared without whitespace: a heading may wrap inside a class name.
        let bare = |t: &str| {
            t.chars()
                .filter(|c| !c.is_whitespace() && *c != '\u{ad}')
                .collect::<String>()
        };
        let page2 = bare(&d.rendered.pages[1]);
        for c in &want {
            if !page2.contains(&bare(c)) {
                failures.push(format!("{}: page 2 does not print {c:?}", s.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
