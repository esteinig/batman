// SPDX-License-Identifier: AGPL-3.0-or-later
//! Verification of the result-picking algorithm.
//!
//! 1. An independent reference implementation of the decision rules, written from the
//!    requirement text (SRS-DEC-001 to SRS-DEC-005, SRS-DEC-007, SRS-SNP-002, SRS-SNP-003) and
//!    not from batman's code, is compared with batman on every combination of classifier states
//!    (missing, no result, below the data gate, low, medium, high but not stable, high and
//!    stable, in two classes of one family, a class of another family and an unmapped label) under
//!    several integration rules. Every score sits exactly on its threshold, every stability
//!    streak exactly on its minimum and every CpG count exactly on its gate, and an update after
//!    the cut-off that would change the result is always present.
//! 2. Properties that must hold whatever the inputs: a stricter `concordant_min_high` never makes
//!    a call where a looser one makes none, and a no-call never names a class.
//! 3. Boundary values through the whole pipeline, from score files on disk to the decision:
//!    tier thresholds, the 0–1 to 0–100 scaling, the data gate, stability, the cut-off, ties and
//!    the order of rows and columns.
//!
//! See the verification protocol (docs/src/developer-guide/verification.md).

#![allow(clippy::unwrap_used, reason = "tests")]
#![allow(
    clippy::format_push_string,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::struct_excessive_bools,
    clippy::trivially_copy_pass_by_ref,
    reason = "verification test code: short names follow the requirement text"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use batman::decide::integrate::IntegratedState;
use batman::decide::tiers::Tier as BTier;
use batman::decide::{ProposedResult, decide};
use batman::ingest::robin::scores::{ScoreRow, ScoreSeries};
use batman::ingest::robin::{RobinSample, panel};
use batman::model::ClassifierId;
use batman::model::labels::LabelMap;
use batman::model::rules::{CompareLevel, Loaded, Rules};
use batman::model::snapshot::{ClassifierSnapshot, ClassifierStatus, Snapshot};
use batman::snapshot::asof::as_of;
use batman::snapshot::freeze;
use jiff::{SignedDuration, Timestamp};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

// ---------------------------------------------------------------------------------------------
// The reference implementation (the test oracle), from the requirement text only.
// ---------------------------------------------------------------------------------------------

mod reference {
    //! SRS-DEC-001: a result passes the data gate when its CpG count is at least `min_probes`.
    //! SRS-DEC-002: high at or above `tier_high`, medium at or above `tier_medium`, else low.
    //! SRS-DEC-003: stable when the streak has at least `min_stable_updates` updates and lasts at
    //! least `min_stable_minutes`.
    //! SRS-DEC-004: an unmapped label does not contribute.
    //! SRS-DEC-005: concordant if at least `concordant_min_high` contributing classifiers are
    //! high and stable in one class and none in another; single classifier if fewer but at
    //! least one are; discordant if high, stable classifiers disagree (with
    //! `discordant_if_high_in_other_family`; otherwise the class with most such classifiers is
    //! called, never as concordant, and a tie is discordant); indeterminate if none is high and
    //! stable; insufficient data if no classifier passed its data gate.

    use super::{Class, Level, Spec, Tier};

    /// The expected decision of one classifier.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct One {
        pub(crate) has_result: bool,
        pub(crate) gate: bool,
        pub(crate) tier: Option<Tier>,
        pub(crate) stable: bool,
        pub(crate) mapped: bool,
        pub(crate) contributes: bool,
        pub(crate) class: Option<Class>,
    }

    /// The expected integrated result.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Integrated {
        pub(crate) state: &'static str,
        pub(crate) family: Option<&'static str>,
        pub(crate) cns5_type: Option<&'static str>,
        pub(crate) supporting: Vec<usize>,
        pub(crate) agreeing: Vec<usize>,
        pub(crate) contributing: Vec<usize>,
        pub(crate) candidates: Vec<&'static str>,
    }

    pub(crate) fn one(spec: &Spec) -> One {
        match *spec {
            Spec::Missing | Spec::NoResult => One {
                has_result: false,
                gate: false,
                tier: None,
                stable: false,
                mapped: false,
                contributes: false,
                class: None,
            },
            Spec::Result {
                class,
                tier,
                stable,
                gate,
            } => One {
                has_result: true,
                gate,
                tier: Some(tier),
                stable,
                mapped: class != Class::Unmapped,
                contributes: gate && class != Class::Unmapped,
                class: Some(class),
            },
        }
    }

    fn key(class: Class, level: Level) -> &'static str {
        match level {
            Level::Family => class.family(),
            Level::Type => class.cns5_type(),
        }
    }

    pub(crate) fn integrate(
        specs: &[Spec],
        level: Level,
        min_high: usize,
        discordant: bool,
    ) -> Integrated {
        let ones: Vec<One> = specs.iter().map(one).collect();
        let contributing: Vec<usize> = (0..ones.len()).filter(|i| ones[*i].contributes).collect();
        let mut out = Integrated {
            state: "indeterminate",
            family: None,
            cns5_type: None,
            supporting: Vec::new(),
            agreeing: Vec::new(),
            contributing: contributing.clone(),
            candidates: Vec::new(),
        };
        if !ones.iter().any(|o| o.has_result && o.gate) {
            out.state = "insufficient_data";
            return out;
        }
        // Classes with high, stable contributing classifiers, in name order.
        let mut high: Vec<(&'static str, Vec<usize>)> = Vec::new();
        for &i in &contributing {
            let o = &ones[i];
            if o.tier == Some(Tier::High) && o.stable {
                let k = key(o.class.unwrap(), level);
                match high.iter_mut().find(|(c, _)| *c == k) {
                    Some((_, v)) => v.push(i),
                    None => high.push((k, vec![i])),
                }
            }
        }
        high.sort_by(|a, b| a.0.cmp(b.0));
        if high.is_empty() {
            return out;
        }
        let names: Vec<&'static str> = high.iter().map(|(c, _)| *c).collect();
        let (winner, supporters, majority) = if high.len() == 1 {
            (high[0].0, high[0].1.clone(), false)
        } else if discordant {
            out.state = "discordant";
            out.candidates = names;
            return out;
        } else {
            let best = high.iter().map(|(_, v)| v.len()).max().unwrap();
            let top: Vec<_> = high.iter().filter(|(_, v)| v.len() == best).collect();
            if top.len() > 1 {
                out.state = "discordant";
                out.candidates = names;
                return out;
            }
            out.candidates = names;
            (top[0].0, top[0].1.clone(), true)
        };
        out.state = if supporters.len() >= min_high && !majority {
            "concordant"
        } else {
            "single_classifier"
        };
        let classes: Vec<Class> = supporters.iter().map(|i| ones[*i].class.unwrap()).collect();
        out.family = Some(classes[0].family());
        if classes
            .iter()
            .all(|c| c.cns5_type() == classes[0].cns5_type())
        {
            out.cns5_type = Some(classes[0].cns5_type());
        }
        out.agreeing = contributing
            .iter()
            .copied()
            .filter(|i| key(ones[*i].class.unwrap(), level) == winner)
            .collect();
        out.supporting = supporters;
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Classifier states and how they are written as score series.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tier {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Family,
    Type,
}

/// Classes of the test label map: two types of one family, one of another, and one unmapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Gbm,
    Astro,
    Mb,
    Unmapped,
}

const GLIOMA: &str = "Adult-type diffuse glioma";
const EMBRYONAL: &str = "Embryonal tumour";

impl Class {
    fn raw(self) -> &'static str {
        match self {
            Self::Gbm => "GBM",
            Self::Astro => "AST",
            Self::Mb => "MB",
            Self::Unmapped => "XYZ",
        }
    }
    fn family(self) -> &'static str {
        match self {
            Self::Gbm | Self::Astro => GLIOMA,
            Self::Mb => EMBRYONAL,
            Self::Unmapped => "",
        }
    }
    fn cns5_type(self) -> &'static str {
        match self {
            Self::Gbm => "Glioblastoma, IDH-wildtype",
            Self::Astro => "Astrocytoma, IDH-mutant",
            Self::Mb => "Medulloblastoma",
            Self::Unmapped => "",
        }
    }
}

const CLASSES: [Class; 4] = [Class::Gbm, Class::Astro, Class::Mb, Class::Unmapped];

/// One classifier's state at the cut-off.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spec {
    Missing,
    NoResult,
    Result {
        class: Class,
        tier: Tier,
        stable: bool,
        gate: bool,
    },
}

/// Every state a classifier can be in, as equivalence classes. A classifier without a CpG
/// count (the random forest, `min_probes = 0`) cannot fail its gate.
fn states(has_probe_count: bool) -> Vec<Spec> {
    let mut out = vec![Spec::Missing, Spec::NoResult];
    for class in CLASSES {
        for (tier, stable, gate) in [
            (Tier::Low, true, true),
            (Tier::Medium, true, true),
            (Tier::High, false, true),
            (Tier::High, true, true),
            (Tier::High, true, false),
        ] {
            if !gate && !has_probe_count {
                continue;
            }
            out.push(Spec::Result {
                class,
                tier,
                stable,
                gate,
            });
        }
    }
    out
}

/// The test label map: the same raw labels for every classifier, `XYZ` left unmapped.
fn labels(dir: &Path) -> Loaded<LabelMap> {
    let mut csv = String::from("classifier,raw_label,cns5_family,cns5_type,display_name\n");
    for id in ClassifierId::ALL {
        for c in [Class::Gbm, Class::Astro, Class::Mb] {
            csv.push_str(&format!(
                "{},{},{},\"{}\",\"{}\"\n",
                id.key(),
                c.raw(),
                c.family(),
                c.cns5_type(),
                c.cns5_type()
            ));
        }
    }
    let path = dir.join("labels.csv");
    fs::write(&path, csv).unwrap();
    LabelMap::load(&path).unwrap()
}

/// The fixture rules and a snapshot of TEST001 at 2 h to carry the classifier states.
fn base() -> (Loaded<Rules>, Snapshot) {
    let rules = Rules::load(&fixture("config/rules.toml")).unwrap();
    let sample = RobinSample::load(&fixture("robin/TEST001")).unwrap();
    let check = panel::check(
        &sample.run,
        &rules.value,
        &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
    )
    .unwrap();
    let snap = freeze::build(&freeze::Request {
        sample: &sample,
        rules: &rules,
        panel: &check,
        timepoint: "2h".parse().unwrap(),
        t0: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap();
    (rules, snap)
}

/// The score series that puts classifier `id` in state `spec` at `cutoff` under `rules`.
///
/// A different class leads first, then `spec`'s class leads for exactly the minimum number of
/// updates over exactly the minimum time (stable) or for one update (not stable), with its
/// score exactly on the threshold of its tier and its CpG count exactly on the gate or one
/// below. One minute after the cut-off another class leads with 100: that update must never be
/// used.
fn series(id: ClassifierId, spec: Spec, rules: &Rules, cutoff: Timestamp) -> ScoreSeries {
    let Spec::Result {
        class,
        tier,
        stable,
        gate,
    } = spec
    else {
        unreachable!()
    };
    let r = rules.for_classifier(id).unwrap();
    let pct = match tier {
        Tier::High => r.tier_high,
        Tier::Medium => r.tier_medium,
        Tier::Low => r.tier_medium - 0.01,
    };
    let other = if class == Class::Mb {
        Class::Gbm
    } else {
        Class::Mb
    };
    let probes = id
        .has_probe_count()
        .then(|| if gate { r.min_probes } else { r.min_probes - 1 });
    let n = i64::from(r.min_stable_updates.max(1));
    let span = i64::from(r.min_stable_minutes) * 60;
    let step = if n > 1 { span / (n - 1) } else { 600 };
    let streak = if stable { n } else { 1 };
    let classes: Vec<String> = CLASSES.iter().map(|c| c.raw().to_owned()).collect();
    let row = |at: Timestamp, lead: Class, score: f64| ScoreRow {
        time: at,
        number_probes: probes,
        scores_pct: CLASSES
            .iter()
            .map(|c| if *c == lead { score } else { score / 4.0 })
            .collect(),
    };
    let mut rows = Vec::new();
    let first = cutoff - SignedDuration::from_secs(step * streak);
    rows.push(row(first, other, 99.0));
    for k in (0..streak).rev() {
        rows.push(row(
            cutoff - SignedDuration::from_secs(step * k),
            class,
            pct,
        ));
    }
    rows.push(row(cutoff + SignedDuration::from_secs(60), other, 100.0));
    ScoreSeries {
        classifier: id,
        classes,
        rows,
        source: base_source(),
    }
}

fn base_source() -> batman::model::provenance::InputFile {
    batman::model::provenance::InputFile {
        path: "synthetic".into(),
        size: 0,
        modified: Timestamp::UNIX_EPOCH,
        sha256: "0".repeat(64),
    }
}

fn snapshot_of(
    id: ClassifierId,
    spec: Spec,
    rules: &Rules,
    cutoff: Timestamp,
) -> ClassifierSnapshot {
    match spec {
        Spec::Missing => ClassifierSnapshot::empty(ClassifierStatus::Missing),
        Spec::NoResult => ClassifierSnapshot::empty(ClassifierStatus::NoResult),
        Spec::Result { .. } => as_of(&series(id, spec, rules, cutoff), cutoff),
    }
}

fn state_name(s: IntegratedState) -> &'static str {
    match s {
        IntegratedState::Concordant => "concordant",
        IntegratedState::SingleClassifier => "single_classifier",
        IntegratedState::Discordant => "discordant",
        IntegratedState::Indeterminate => "indeterminate",
        IntegratedState::InsufficientData => "insufficient_data",
    }
}

fn tier_of(t: BTier) -> Tier {
    match t {
        BTier::Low => Tier::Low,
        BTier::Medium => Tier::Medium,
        BTier::High => Tier::High,
    }
}

fn index(id: ClassifierId) -> usize {
    ClassifierId::ALL.iter().position(|c| *c == id).unwrap()
}

/// Checks batman's proposal against the reference for one combination; returns a description
/// of the first difference.
fn compare(
    specs: &[Spec],
    p: &ProposedResult,
    level: Level,
    min_high: usize,
    discordant: bool,
    cutoff: Timestamp,
) -> Result<(), String> {
    for (i, id) in ClassifierId::ALL.iter().enumerate() {
        let want = reference::one(&specs[i]);
        let got = p.classifiers.get(id);
        if matches!(specs[i], Spec::Missing | Spec::NoResult) {
            let ok = got.is_none_or(|d| d.top_class.is_none() && !d.contributes);
            if !ok {
                return Err(format!("{id}: no result expected, got {got:?}"));
            }
            continue;
        }
        let d = got.ok_or(format!("{id}: no decision"))?;
        let class = want.class.unwrap();
        let checks = [
            ("top class", d.top_class.as_deref() == Some(class.raw())),
            ("gate", d.gate.passed == want.gate),
            ("tier", d.tier.map(tier_of) == want.tier),
            ("stable", d.stable == want.stable),
            ("mapped", d.label.is_some() == want.mapped),
            ("contributes", d.contributes == want.contributes),
            (
                "first reportable",
                d.first_reportable
                    == (want.gate && want.stable && want.tier == Some(Tier::High))
                        .then_some(cutoff),
            ),
        ];
        if let Some((what, _)) = checks.iter().find(|(_, ok)| !ok) {
            return Err(format!(
                "{id}: {what} differs: expected {want:?}, got {d:?}"
            ));
        }
    }
    let want = reference::integrate(specs, level, min_high, discordant);
    let i = &p.integrated;
    let ids = |v: &[ClassifierId]| {
        let mut x: Vec<usize> = v.iter().map(|c| index(*c)).collect();
        x.sort_unstable();
        x
    };
    let got = reference::Integrated {
        state: state_name(i.state),
        family: i.family.as_deref().map(|f| leak(f)),
        cns5_type: i.cns5_type.as_deref().map(|t| leak(t)),
        supporting: ids(&i.supporting),
        agreeing: ids(&i.agreeing),
        contributing: ids(&i.contributing),
        candidates: i.candidates.iter().map(|c| leak(c)).collect(),
    };
    if got != want {
        return Err(format!(
            "integrated differs:\n expected {want:?}\n got      {got:?}"
        ));
    }
    if !i.state.is_call() && (i.family.is_some() || i.cns5_type.is_some()) {
        return Err("a no-call names a class".into());
    }
    Ok(())
}

/// Interns a label text (the reference uses `&'static str`); the set of texts is small.
fn leak(s: &str) -> &'static str {
    for t in [
        GLIOMA,
        EMBRYONAL,
        Class::Gbm.cns5_type(),
        Class::Astro.cns5_type(),
        Class::Mb.cns5_type(),
    ] {
        if s == t {
            return t;
        }
    }
    "<unexpected>"
}

/// Runs every combination of classifier states under `variants` of the integration rules and
/// calls `check` on the proposals of one combination (one per variant).
fn every_combination(
    variants: &[(Level, u32, bool)],
    mut check: impl FnMut(&[Spec], &[ProposedResult]),
) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let labels = labels(dir.path());
    let (rules, mut snap) = base();
    let cutoff = snap.cutoff;
    let per: Vec<Vec<(Spec, ClassifierSnapshot)>> = ClassifierId::ALL
        .iter()
        .map(|id| {
            states(id.has_probe_count() || rules.value.for_classifier(*id).unwrap().min_probes > 0)
                .into_iter()
                .map(|s| (s, snapshot_of(*id, s, &rules.value, cutoff)))
                .collect()
        })
        .collect();
    let ruled: Vec<Loaded<Rules>> = variants
        .iter()
        .map(|(level, min_high, discordant)| {
            let mut r = rules.clone();
            r.value.integrate.level = match level {
                Level::Family => CompareLevel::Family,
                Level::Type => CompareLevel::Type,
            };
            r.value.integrate.concordant_min_high = *min_high;
            r.value.integrate.discordant_if_high_in_other_family = *discordant;
            r
        })
        .collect();
    let mut count = 0;
    let mut idx = [0_usize; 4];
    loop {
        let specs: Vec<Spec> = (0..4).map(|k| per[k][idx[k]].0).collect();
        for (k, id) in ClassifierId::ALL.iter().enumerate() {
            snap.classifiers.insert(*id, per[k][idx[k]].1.clone());
        }
        let proposals: Vec<ProposedResult> = ruled
            .iter()
            .map(|r| decide(&snap, r, &labels).unwrap())
            .collect();
        check(&specs, &proposals);
        count += 1;
        // Next combination.
        let mut k = 0;
        loop {
            idx[k] += 1;
            if idx[k] < per[k].len() {
                break;
            }
            idx[k] = 0;
            k += 1;
            if k == 4 {
                return count;
            }
        }
    }
}

/// Verifies: SRS-DEC-001, SRS-DEC-002, SRS-DEC-003, SRS-DEC-004, SRS-DEC-005, SRS-DEC-007
/// Verifies: SRS-SNP-002, SRS-SNP-003
#[test]
fn every_combination_of_classifier_states_matches_the_reference() {
    let variants = [
        (Level::Family, 2, true),  // the fixture and example rules
        (Level::Type, 2, true),    // type-level comparison
        (Level::Family, 2, false), // majority allowed
    ];
    let mut failures = Vec::new();
    let mut by_state: BTreeMap<&'static str, usize> = BTreeMap::new();
    let n = every_combination(&variants, |specs, proposals| {
        for ((level, min_high, discordant), p) in variants.iter().zip(proposals) {
            *by_state.entry(state_name(p.integrated.state)).or_default() += 1;
            if let Err(e) = compare(
                specs,
                p,
                *level,
                usize::try_from(*min_high).unwrap(),
                *discordant,
                p.cutoff,
            ) && failures.len() < 5
            {
                failures.push(format!(
                    "{specs:?} under {level:?}/{min_high}/{discordant}: {e}"
                ));
            }
        }
    });
    // 22 states for each of Sturgeon, NanoDX and PanNanoDX, 18 for the random forest.
    assert_eq!(n, 22 * 22 * 22 * 18);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Every outcome is reached.
    for s in [
        "concordant",
        "single_classifier",
        "discordant",
        "indeterminate",
        "insufficient_data",
    ] {
        assert!(
            by_state.get(s).copied().unwrap_or(0) > 0,
            "{s} never reached: {by_state:?}"
        );
    }
}

/// Verifies: SRS-DEC-005
#[test]
fn a_stricter_agreement_rule_never_adds_a_call() {
    let variants = [
        (Level::Family, 1, true),
        (Level::Family, 2, true),
        (Level::Family, 3, true),
        (Level::Family, 4, true),
    ];
    let mut bad = Vec::new();
    every_combination(&variants, |specs, p| {
        for w in p.windows(2) {
            let (loose, strict) = (&w[0].integrated, &w[1].integrated);
            let ok = (!strict.state.is_call() || loose.state.is_call())
                && (strict.state != IntegratedState::Concordant
                    || loose.state == IntegratedState::Concordant)
                && (!strict.state.is_call() || strict.family == loose.family);
            if !ok && bad.len() < 3 {
                bad.push(format!(
                    "{specs:?}: {:?} then {:?}",
                    loose.state, strict.state
                ));
            }
        }
    });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ---------------------------------------------------------------------------------------------
// Boundary values through the whole pipeline: score files on disk → snapshot → decision.
// ---------------------------------------------------------------------------------------------

/// A sample directory TEST001 with the fixture's master.csv and the given score files.
fn sample(dir: &Path, files: &[(&str, String)]) -> PathBuf {
    let s = dir.join("TEST001");
    fs::create_dir_all(&s).unwrap();
    fs::copy(fixture("robin/TEST001/master.csv"), s.join("master.csv")).unwrap();
    for (name, body) in files {
        fs::write(s.join(name), body).unwrap();
    }
    s
}

/// T0 of the fixture run (master.csv) plus `minutes`, in epoch milliseconds.
fn ms(minutes: f64) -> i64 {
    let t0: Timestamp = "2026-11-03T12:31:02Z".parse().unwrap();
    #[expect(clippy::cast_possible_truncation, reason = "test times")]
    let off = (minutes * 60_000.0).round() as i64;
    t0.as_millisecond() + off
}

/// A Sturgeon score file: `(minute, GBM score, AST score, probes)` per row, 0–1 scale.
fn sturgeon(rows: &[(f64, &str, &str, u64)]) -> String {
    let mut s = String::from("timestamp,GBM,AST,number_probes\n");
    for (m, gbm, ast, probes) in rows {
        s.push_str(&format!("{},{gbm},{ast},{probes}\n", ms(*m)));
    }
    s
}

fn decide_at(dir: &Path, files: &[(&str, String)], rules_text: &str, at: &str) -> ProposedResult {
    let s = sample(dir, files);
    let rules_path = dir.join("rules.toml");
    fs::write(&rules_path, rules_text).unwrap();
    let rules = Rules::load(&rules_path).unwrap();
    let labels = labels(dir);
    let sample = RobinSample::load(&s).unwrap();
    let check = panel::check(
        &sample.run,
        &rules.value,
        &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
    )
    .unwrap();
    let snap = freeze::build(&freeze::Request {
        sample: &sample,
        rules: &rules,
        panel: &check,
        timepoint: at.parse().unwrap(),
        t0: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap();
    decide(&snap, &rules, &labels).unwrap()
}

fn rules_text() -> String {
    fs::read_to_string(fixture("config/rules.toml")).unwrap()
}

/// Sturgeon's decision at 1 h for one score file.
fn sturgeon_at_1h(
    rows: &[(f64, &str, &str, u64)],
    rules: &str,
) -> batman::decide::ClassifierDecision {
    let dir = tempfile::tempdir().unwrap();
    let p = decide_at(
        dir.path(),
        &[("sturgeon_scores.csv", sturgeon(rows))],
        rules,
        "1h",
    );
    p.classifiers[&ClassifierId::Sturgeon].clone()
}

/// Verifies: SRS-DEC-002, SRS-ING-002
#[test]
fn tier_thresholds_are_inclusive_after_scaling() {
    let r = rules_text(); // Sturgeon: high 95, medium 80
    let stable = |gbm: &'static str| {
        vec![
            (30.0, gbm, "0.01", 6000),
            (40.0, gbm, "0.01", 6000),
            (50.0, gbm, "0.01", 6000),
            (60.0, gbm, "0.01", 6000),
        ]
    };
    for (score, tier) in [
        ("0.95", BTier::High),
        ("0.9499", BTier::Medium),
        ("0.80", BTier::Medium),
        ("0.7999", BTier::Low),
        ("1", BTier::High),
        ("0", BTier::Low),
    ] {
        let d = sturgeon_at_1h(&stable(score), &r);
        assert_eq!(d.tier, Some(tier), "score {score}");
    }
    // Scores whose product with 100 is not exact in binary (0.29 × 100 = 28.999999999999996,
    // 0.57 × 100 = 56.99999999999999) still sit on a threshold of 29 or 57.
    let r = r
        .replacen("tier_high = 95.0", "tier_high = 57.0", 1)
        .replacen("tier_medium = 80.0", "tier_medium = 29.0", 1);
    for (score, tier, pct) in [("0.57", BTier::High, 57.0), ("0.29", BTier::Medium, 29.0)] {
        let d = sturgeon_at_1h(&stable(score), &r);
        assert_eq!(d.tier, Some(tier), "score {score}");
        assert!(
            (d.top_pct.unwrap() - pct).abs() < f64::EPSILON,
            "{:?}",
            d.top_pct
        );
    }
}

/// Verifies: SRS-DEC-001
#[test]
fn the_data_gate_passes_at_the_minimum_and_fails_one_below() {
    let r = rules_text(); // Sturgeon min_probes 5000
    for (probes, passed) in [(5000, true), (4999, false), (0, false)] {
        let d = sturgeon_at_1h(&[(60.0, "0.97", "0.01", probes)], &r);
        assert_eq!(d.gate.passed, passed, "{probes}");
        assert_eq!(d.contributes, passed, "{probes}");
    }
}

/// Verifies: SRS-DEC-003, SRS-SNP-003
#[test]
fn stability_needs_the_minimum_updates_and_minutes_exactly() {
    let r = rules_text(); // Sturgeon: 3 updates over 15 minutes
    let cases: [(&[f64], bool); 5] = [
        (&[45.0, 52.5, 60.0], true),               // 3 updates, exactly 15 min
        (&[45.0 + 1.0 / 60.0, 52.5, 60.0], false), // 3 updates, 14 min 59 s
        (&[40.0, 60.0], false),                    // 2 updates, 20 min
        (&[20.0, 30.0, 40.0, 50.0, 60.0], true),
        (&[60.0], false),
    ];
    for (minutes, stable) in cases {
        let rows: Vec<(f64, &str, &str, u64)> =
            minutes.iter().map(|m| (*m, "0.97", "0.01", 6000)).collect();
        let d = sturgeon_at_1h(&rows, &r);
        assert_eq!(d.stable, stable, "{minutes:?}");
    }
    // A different top class in between restarts the streak.
    let d = sturgeon_at_1h(
        &[
            (30.0, "0.97", "0.01", 6000),
            (40.0, "0.97", "0.01", 6000),
            (45.0, "0.01", "0.97", 6000),
            (50.0, "0.97", "0.01", 6000),
            (60.0, "0.97", "0.01", 6000),
        ],
        &r,
    );
    assert!(!d.stable);
    assert_eq!(d.stable_updates, 2);
}

/// Verifies: SRS-SNP-002
#[test]
fn an_update_at_the_cutoff_is_used_and_one_a_millisecond_later_is_not() {
    let r = rules_text();
    let base = [
        (30.0, "0.97", "0.01", 6000),
        (40.0, "0.97", "0.01", 6000),
        (50.0, "0.97", "0.01", 6000),
    ];
    let mut at = base.to_vec();
    at.push((60.0, "0.01", "0.99", 7000)); // exactly at T0 + 1 h
    let d = sturgeon_at_1h(&at, &r);
    assert_eq!(d.top_class.as_deref(), Some("AST"));
    assert_eq!(d.gate.number_probes, Some(7000));
    let mut after = base.to_vec();
    after.push((60.0 + 1.0 / 60_000.0, "0.01", "0.99", 7000)); // 1 ms later
    let d = sturgeon_at_1h(&after, &r);
    assert_eq!(d.top_class.as_deref(), Some("GBM"));
    assert_eq!(d.gate.number_probes, Some(6000));
}

/// Verifies: SRS-SNP-003
#[test]
fn equal_top_scores_go_to_the_label_that_sorts_first() {
    let r = rules_text();
    let d = sturgeon_at_1h(&[(60.0, "0.5", "0.5", 6000)], &r);
    assert_eq!(d.top_class.as_deref(), Some("AST"));
}

/// Verifies: SRS-ING-001, SRS-SNP-002
#[test]
fn the_order_of_rows_and_columns_does_not_change_the_decision() {
    let r = rules_text();
    let rows = [
        (20.0, "0.60", "0.30", 3000),
        (30.0, "0.97", "0.01", 6000),
        (40.0, "0.97", "0.01", 6000),
        (50.0, "0.97", "0.01", 6000),
        (60.0, "0.98", "0.01", 6500),
    ];
    let dir = tempfile::tempdir().unwrap();
    let forward = decide_at(
        dir.path(),
        &[("sturgeon_scores.csv", sturgeon(&rows))],
        &r,
        "1h",
    );
    // Rows reversed and the class columns swapped.
    let mut body = String::from("number_probes,AST,timestamp,GBM\n");
    for (m, gbm, ast, probes) in rows.iter().rev() {
        body.push_str(&format!("{probes},{ast},{},{gbm}\n", ms(*m)));
    }
    let dir2 = tempfile::tempdir().unwrap();
    let shuffled = decide_at(dir2.path(), &[("sturgeon_scores.csv", body)], &r, "1h");
    let (a, b) = (
        &forward.classifiers[&ClassifierId::Sturgeon],
        &shuffled.classifiers[&ClassifierId::Sturgeon],
    );
    assert_eq!(
        (
            &a.top_class,
            a.top_pct,
            a.tier,
            a.stable,
            a.stable_updates,
            a.gate
        ),
        (
            &b.top_class,
            b.top_pct,
            b.tier,
            b.stable,
            b.stable_updates,
            b.gate
        )
    );
    assert_eq!(forward.integrated, shuffled.integrated);
}
