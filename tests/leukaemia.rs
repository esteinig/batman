// SPDX-License-Identifier: AGPL-3.0-or-later
//! The acute leukaemia profile: MARLIN as the one counted classifier, WHO-HAEM5 with the ICC
//! term and the lineage, the blast-percentage caution and the specimen check, from the
//! synthetic run LEUK001 (MARLIN's score format is assumed). Also MARLIN shown for information
//! only on a CNS report.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};

use batman::ingest::robin::{RobinSample, panel};
use batman::model::rules::Rules;
use batman::render::{Draft, DraftRequest, draft};
use batman::report::status::ReportKind;
use batman::snapshot::freeze;

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Writes a snapshot of `sample` at `at` under `rules` into `dir`.
fn snapshot(dir: &Path, sample: &Path, rules: &Path, bed: &Path, at: &str) -> PathBuf {
    let rules = Rules::load(rules).unwrap();
    let sample = RobinSample::load(sample).unwrap();
    let check = panel::check(&sample.run, &rules.value, bed).unwrap();
    let snap = freeze::build(&freeze::Request {
        sample: &sample,
        rules: &rules,
        panel: &check,
        timepoint: at.parse().unwrap(),
        t0: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap();
    let path = dir.join(format!("snap_{at}.json"));
    freeze::write(&snap, &path).unwrap();
    path
}

fn leukaemia_snapshot(dir: &Path, at: &str) -> PathBuf {
    snapshot(
        dir,
        &fixture("robin/LEUK001"),
        &fixture("config/rules_leukaemia.toml"),
        &fixture("robin/resources/AML_panel_name_uniq.bed"),
        at,
    )
}

fn render(snapshot: &Path, request: &Path, kind: ReportKind) -> batman::error::Result<Draft> {
    draft(&DraftRequest {
        snapshot,
        request,
        lab: &fixture("config/lab.toml"),
        rules: &fixture("config/rules_leukaemia.toml"),
        labels: &fixture("config/labels_leukaemia.csv"),
        history: &[],
        kind,
        review: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
}

/// The leukaemia request with `edit` applied to its JSON.
fn request(dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) -> PathBuf {
    let mut v: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture("config/request_leukaemia.json")).unwrap())
            .unwrap();
    edit(&mut v);
    let path = dir.join("request.json");
    fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    path
}

/// Verifies: SRS-PRF-001, SRS-ING-009, SRS-RPT-013, SRS-RPT-014
#[test]
fn a_leukaemia_report_names_the_who_haem5_class_the_icc_term_and_the_lineage() {
    let dir = tempfile::tempdir().unwrap();
    let snap = leukaemia_snapshot(dir.path(), "2h");
    let d = render(
        &snap,
        &fixture("config/request_leukaemia.json"),
        ReportKind::Provisional,
    )
    .unwrap();
    let m = &d.model;
    assert_eq!(m.assay.id, "acute-leukaemia-methylation");
    assert_eq!(m.assay.classification, "WHO-HAEM5");
    assert_eq!(m.report.badge, "DRAFT · PROVISIONAL");
    assert_eq!(
        m.headline.headline,
        "Acute myeloid leukaemia with NPM1 mutation"
    );
    assert_eq!(m.headline.icc.as_deref(), Some("AML with mutated NPM1"));
    assert_eq!(m.headline.lineage.as_deref(), Some("Myeloid"));
    assert_eq!(
        m.headline.state_text,
        "HIGH CONFIDENCE · MARLIN high and stable"
    );
    assert!(m.headline.agreement.starts_with("Single-classifier assay"));
    assert!(m.specimen.blast_caution.is_none());
    assert_eq!(m.specimen.blast_pct.as_deref(), Some("64 %"));
    assert!(m.sections.iter().all(|s| s.id != "molecular"));
    assert_eq!(m.classifiers.len(), 1);
    let marlin = &m.classifiers[0];
    assert_eq!(marlin.name, "MARLIN");
    assert!(marlin.counted && marlin.contributes);
    let bars = &marlin.lineages.as_ref().unwrap().bars;
    assert_eq!(bars[0].lineage, "Myeloid");
    assert!(bars[0].pct > 90.0, "{bars:?}");
    let total: f64 = bars.iter().map(|b| b.pct).sum();
    assert!((total - 100.0).abs() < 0.1, "{total}");

    let pages: Vec<String> = d.rendered.pages.iter().map(|p| squash(p)).collect();
    let first = &pages[0];
    assert!(
        first.contains("classification of acute leukaemia"),
        "{first}"
    );
    assert!(first.contains("ICC: AML with mutated NPM1"), "{first}");
    assert!(first.contains("Lineage: Myeloid"), "{first}");
    assert!(first.contains("Call (WHO-HAEM5 family)"), "{first}");
    assert!(first.contains("morphology, immunophenotype"), "{first}");
    assert!(!first.contains("CONCORDANT"), "{first}");
    assert!(!first.contains("histology"), "{first}");
    let evidence = pages
        .iter()
        .find(|p| p.contains("3.1 MARLIN"))
        .expect("a MARLIN evidence page");
    assert!(evidence.contains("Scores by lineage"), "{evidence}");
    assert!(evidence.contains("Top class (MARLIN label)"), "{evidence}");
    assert!(
        evidence.contains("MARLIN: timeline of the top classes"),
        "the MARLIN timeline is on the evidence page: {evidence}"
    );
    let all = pages.join(" ");
    assert!(
        all.contains("4 Method, decision values and limitations"),
        "renumbered sections"
    );
    assert!(first.contains("Sample and sequencing quality"), "{first}");
    assert!(all.contains("WHO Classification of Haematolymphoid Tumours"));
    assert!(!all.contains("MGMT"));
}

/// Verifies: SRS-RPT-014
#[test]
fn a_low_or_missing_blast_percentage_gives_a_caution_on_page_one() {
    let dir = tempfile::tempdir().unwrap();
    let snap = leukaemia_snapshot(dir.path(), "2h");
    let low = request(dir.path(), |v| v["specimen"]["blast_pct"] = 12.into());
    let d = render(&snap, &low, ReportKind::Provisional).unwrap();
    let caution = d.model.specimen.blast_caution.clone().unwrap();
    assert!(
        caution.contains("LOW BLAST PERCENTAGE (12 %, below 20 %)"),
        "{caution}"
    );
    assert!(squash(&d.rendered.pages[0]).contains("LOW BLAST PERCENTAGE"));

    let none = request(dir.path(), |v| {
        v["specimen"].as_object_mut().unwrap().remove("blast_pct");
    });
    let d = render(&snap, &none, ReportKind::Provisional).unwrap();
    assert!(
        d.model
            .specimen
            .blast_caution
            .unwrap()
            .starts_with("Blast percentage not recorded")
    );
    assert_eq!(d.model.specimen.blast_pct.as_deref(), Some("not recorded"));
}

/// Verifies: SRS-RPT-014
#[test]
fn other_specimens_and_final_reports_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let snap = leukaemia_snapshot(dir.path(), "2h");
    let tissue = request(dir.path(), |v| {
        v["specimen"]["kind"] = "Fresh tissue".into();
    });
    let err = render(&snap, &tissue, ReportKind::Provisional).unwrap_err();
    assert!(err.to_string().contains("is not accepted"), "{err}");
    let blood = request(dir.path(), |v| {
        v["specimen"]["kind"] = "Peripheral blood (EDTA)".into();
    });
    render(&snap, &blood, ReportKind::Provisional).unwrap();
    let err = render(
        &snap,
        &fixture("config/request_leukaemia.json"),
        ReportKind::Final,
    )
    .unwrap_err();
    assert!(err.to_string().contains("has no final report"), "{err}");
}

/// Verifies: SRS-PRF-001, SRS-RPT-013
#[test]
fn early_time_points_are_no_calls_worded_for_one_classifier() {
    let dir = tempfile::tempdir().unwrap();
    for (at, text) in [
        ("30m", "NO CALL · MARLIN did not pass its data gate"),
        ("1h", "NO CALL · MARLIN is not high and stable"),
    ] {
        let snap = leukaemia_snapshot(dir.path(), at);
        let d = render(
            &snap,
            &fixture("config/request_leukaemia.json"),
            ReportKind::Provisional,
        )
        .unwrap();
        assert_eq!(d.model.headline.state_text, text, "{at}");
        assert!(d.model.headline.icc.is_none() && d.model.headline.lineage.is_none());
    }
}

/// Verifies: SRS-PRF-001, SRS-RPT-013
#[test]
fn marlin_on_a_cns_report_is_shown_for_information_only() {
    let dir = tempfile::tempdir().unwrap();
    let sample = dir.path().join("TEST001");
    fs::create_dir(&sample).unwrap();
    for entry in fs::read_dir(fixture("robin/TEST001")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), sample.join(entry.file_name())).unwrap();
    }
    fs::copy(
        fixture("robin/LEUK001/marlin_scores.csv"),
        sample.join("marlin_scores.csv"),
    )
    .unwrap();
    let rules = dir.path().join("rules.toml");
    let text = fs::read_to_string(fixture("config/rules.toml")).unwrap().replace(
        "[integrate]",
        "[classifier.marlin]\ntier_high = 80.0\ntier_medium = 50.0\nmin_probes = 2000\nmin_stable_updates = 3\nmin_stable_minutes = 15\n\n[integrate]",
    );
    fs::write(&rules, text).unwrap();
    let labels = dir.path().join("labels.csv");
    let mut csv = fs::read_to_string(fixture("config/labels.csv")).unwrap();
    for line in fs::read_to_string(fixture("config/labels_leukaemia.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .filter(|l| l.contains("SYN_AML_"))
    {
        // The CNS map has five columns: the MARLIN rows keep the first five.
        let five: Vec<&str> = line.splitn(6, ',').take(5).collect();
        csv.push_str(&five.join(","));
        csv.push('\n');
    }
    fs::write(&labels, csv).unwrap();
    let snap = snapshot(
        dir.path(),
        &sample,
        &rules,
        &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
        "2h",
    );
    let with = draft(&DraftRequest {
        snapshot: &snap,
        request: &fixture("config/request.json"),
        lab: &fixture("config/lab.toml"),
        rules: &rules,
        labels: &labels,
        history: &[],
        kind: ReportKind::Provisional,
        review: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap();
    let m = &with.model;
    assert_eq!(m.assay.id, "cns-methylation");
    assert_eq!(m.classifiers.len(), 5);
    let marlin = m.classifiers.iter().find(|c| c.name == "MARLIN").unwrap();
    assert!(!marlin.counted && !marlin.contributes);
    assert_eq!(m.headline.headline, "Glioblastoma, IDH-wildtype");
    assert_eq!(m.headline.state_text, "CONCORDANT · HIGH CONFIDENCE");
    assert!(
        m.charts
            .overview
            .series
            .iter()
            .all(|s| !s.name.contains("MARLIN"))
    );
    let pages: Vec<String> = with.rendered.pages.iter().map(|p| squash(p)).collect();
    assert!(
        pages[0].contains("Shown for information only and not counted towards the call: MARLIN")
    );
    let info = pages
        .iter()
        .find(|p| p.contains("4.5 MARLIN (for information only)"))
        .expect("an information-only MARLIN page");
    assert!(
        info.contains("is not counted towards the CNS5 call"),
        "{info}"
    );
    assert!(
        m.method
            .thresholds
            .iter()
            .any(|t| t.name == "MARLIN (information only)")
    );
}
