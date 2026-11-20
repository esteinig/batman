// SPDX-License-Identifier: AGPL-3.0-or-later
//! Render tests: build drafts from the synthetic fixtures through the library and check the
//! report model, the typeset pages and the PDF bytes.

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

/// Writes snapshots of TEST001 at `times` into `dir`.
fn snapshots(dir: &Path, times: &[&str]) -> Vec<PathBuf> {
    let rules = Rules::load(&fixture("config/rules.toml")).unwrap();
    let sample = RobinSample::load(&fixture("robin/TEST001")).unwrap();
    let check = panel::check(
        &sample.run,
        &rules.value,
        &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
    )
    .unwrap();
    times
        .iter()
        .map(|t| {
            let snap = freeze::build(&freeze::Request {
                sample: &sample,
                rules: &rules,
                panel: &check,
                timepoint: t.parse().unwrap(),
                t0: None,
                now: "2026-11-19T00:00:00Z".parse().unwrap(),
            })
            .unwrap();
            let path = dir.join(format!("snap_{t}.json"));
            freeze::write(&snap, &path).unwrap();
            path
        })
        .collect()
}

fn render(snapshot: &Path, history: &[PathBuf], labels: &Path, lab: &Path) -> Draft {
    draft(&DraftRequest {
        snapshot,
        request: &fixture("config/request.json"),
        lab,
        rules: &fixture("config/rules.toml"),
        labels,
        history,
        kind: ReportKind::Provisional,
        review: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Verifies: SRS-RPT-002, SRS-RPT-003, SRS-RPT-005, SRS-RPT-007, SRS-RND-003
#[test]
fn draft_model_matches_the_golden_file() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["1h", "2h"]);
    let d = render(
        &snaps[1],
        &snaps[..1],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    let model: serde_json::Value = serde_json::from_slice(&d.rendered.model_json).unwrap();
    assert_eq!(model["schema"], "batman.report/1");
    // The parts that do not depend on where the repository is checked out.
    let mut portable = serde_json::Map::new();
    for key in [
        "report",
        "style",
        "lab",
        "patient",
        "specimen",
        "headline",
        "timing",
        "ladder",
        "sections",
        "method",
        "signatures",
        "comment",
        "amendment",
        "versions",
    ] {
        portable.insert(key.into(), model[key].clone());
    }
    let rows: Vec<serde_json::Value> = model["classifiers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r.as_object_mut().unwrap().remove("trend");
            r
        })
        .collect();
    portable.insert("classifiers".into(), rows.into());
    // Snapshot and draft IDs hash the input paths, which depend on the checkout.
    let id = portable["report"]["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("TST-DRAFT-") && id.len() == 18, "{id}");
    portable["report"]["id"] = "<draft id>".into();
    for step in portable["ladder"].as_array_mut().unwrap() {
        assert!(step["snapshot_id"].as_str().unwrap().starts_with("SNP-"));
        step["snapshot_id"] = "<snapshot id>".into();
    }
    let actual = serde_json::to_string_pretty(&portable).unwrap() + "\n";
    let golden = fixture("golden/draft_2h.json");
    if std::env::var_os("BATMAN_UPDATE_GOLDEN").is_some() {
        fs::create_dir_all(golden.parent().unwrap()).unwrap();
        fs::write(&golden, &actual).unwrap();
    }
    let expected = fs::read_to_string(&golden).unwrap();
    assert_eq!(
        actual,
        expected,
        "report model differs from {}; rerun with BATMAN_UPDATE_GOLDEN=1 after review",
        golden.display()
    );
}

/// Verifies: SRS-RPT-004, SRS-RPT-005, SRS-RND-003
#[test]
fn every_page_carries_the_frame_and_the_watermark() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["2h"]);
    let d = render(
        &snaps[0],
        &[],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    let pages = &d.rendered.pages;
    assert!(pages.len() >= 4, "{} pages", pages.len());
    let n = pages.len();
    for (i, page) in pages.iter().enumerate() {
        let text = squash(page);
        for needle in [
            d.model.report.id.as_str(),
            "TESTPATIENT, Alex",
            "MRN TST0000001",
            "DOB 09-Jan-1970",
            "S26-00001-A",
            "DRAFT",
            "Test Neuropathology Laboratory",
            "NATA accreditation 0000",
            "Confidential",
        ] {
            assert!(text.contains(needle), "page {} lacks {needle:?}", i + 1);
        }
        assert!(
            text.contains(&format!("Page {} of {n}", i + 1)),
            "page {} lacks its page number",
            i + 1
        );
    }
    let first = squash(&pages[0]);
    assert!(first.contains("Glioblastoma, IDH-wildtype"));
    assert!(first.contains("CONCORDANT · HIGH CONFIDENCE"));
    assert!(first.contains("T0 + 2 h 00 min · data to 04-Nov-2026 01:31 AEDT"));
    assert!(first.contains("Not authorised"));
}

/// Verifies: SRS-RPT-009
#[test]
fn each_section_and_each_classifier_starts_its_own_page() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["2h"]);
    let d = render(
        &snaps[0],
        &[],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    let pages: Vec<String> = d.rendered.pages.iter().map(|p| squash(p)).collect();
    let on = |needle: &str| {
        pages
            .iter()
            .position(|p| p.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} on no page"))
    };
    // Page 1: the result and its sign-off; page 2: both timelines.
    for want in [
        "1 Result summary",
        "Clinical details",
        "Authorised by",
        "Not authorised",
    ] {
        assert_eq!(on(want), 0, "{want:?} not on page 1");
    }
    assert!(!pages[0].contains("Timeline of the methylation call"));
    for want in [
        "2 Classifier timelines",
        "Timeline of the methylation call",
        "Timeline of CpG sites used",
    ] {
        assert_eq!(on(want), 1, "{want:?} not on page 2");
    }
    // One page per classifier, in order, each under its numbered heading.
    let parts = [
        "3.1 Sturgeon",
        "3.2 NanoDX",
        "3.3 PanNanoDX",
        "3.4 Random forest",
    ];
    assert_eq!(on("3 Evidence by classifier"), on(parts[0]));
    for (i, part) in parts.iter().enumerate() {
        assert_eq!(on(part), 2 + i, "{part:?}");
    }
    // The gated molecular statement shares its page with sample and sequencing; every later
    // section starts a new page.
    let gated = on("4 Supplementary genomic and molecular analysis");
    assert_eq!(gated, 2 + parts.len());
    assert_eq!(on("5 Sample and sequencing"), gated);
    let mut last = gated;
    for heading in [
        "6 Method, decision values and limitations",
        "7 Report history",
        "8 Data and provenance",
        "9 Notes and glossary",
    ] {
        let page = on(heading);
        assert!(page > last, "{heading:?} does not start a new page");
        last = page;
    }
}

/// Verifies: SRS-RND-002
#[test]
fn the_same_inputs_give_the_same_pdf_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["1h", "2h"]);
    let a = render(
        &snaps[1],
        &snaps[..1],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    let b = render(
        &snaps[1],
        &snaps[..1],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    assert!(a.rendered.pdf.starts_with(b"%PDF-"));
    assert_eq!(a.rendered.pdf, b.rendered.pdf);
    let pdf = String::from_utf8_lossy(&a.rendered.pdf);
    assert!(pdf.contains("pdfaid:part"), "no PDF/A identification");
    assert!(pdf.contains("pdfuaid:part"), "no PDF/UA identification");
}

/// Verifies: SRS-RPT-003
#[test]
fn long_class_names_wrap_and_are_never_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["2h"]);
    let long = "Glioblastoma, IDH-wildtype, with an exceptionally long subtype name used to test that the headline wraps instead of truncating";
    let labels = fs::read_to_string(fixture("config/labels.csv"))
        .unwrap()
        .replace("Glioblastoma, IDH-wildtype", long);
    let path = dir.path().join("labels.csv");
    fs::write(&path, labels).unwrap();
    let d = render(&snaps[0], &[], &path, &fixture("config/lab.toml"));
    assert_eq!(d.model.headline.headline, long);
    assert!(squash(&d.rendered.pages[0]).contains(long));
}

/// Verifies: SRS-RPT-001, SRS-RPT-008, SRS-RND-001
#[test]
fn laboratory_fonts_and_logo_are_used_and_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["2h"]);
    fs::write(
        dir.path().join("logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#0072B2"/></svg>"##,
    )
    .unwrap();
    let lab = fs::read_to_string(fixture("config/lab.toml")).unwrap()
        + &format!(
            "\n[report]\nfonts_dir = {:?}\nlogo = \"logo.svg\"\n",
            fixture("fonts").display().to_string()
        );
    let lab_path = dir.path().join("lab.toml");
    fs::write(&lab_path, lab).unwrap();
    let d = render(&snaps[0], &[], &fixture("config/labels.csv"), &lab_path);
    assert_eq!(
        d.model.style.fonts.mono,
        ["JetBrains Mono", "DejaVu Sans Mono"]
    );
    assert_eq!(d.model.lab.logo.as_deref(), Some("/assets/logo.svg"));
    let roles: Vec<&str> = d
        .model
        .provenance
        .fonts
        .iter()
        .map(|f| f.role.as_str())
        .collect();
    assert!(roles.iter().any(|r| r.starts_with("JetBrains Mono")));
    assert!(roles.contains(&"logo"));
    assert!(!d.model.notes.iter().any(|n| n.contains("JetBrains")));
    let p = &d.model.provenance;
    assert_eq!(
        p.config.iter().map(|f| f.role.as_str()).collect::<Vec<_>>(),
        [
            "rules.toml",
            "labels.csv",
            "lab.toml",
            "request.json",
            "rules at snapshot"
        ]
    );
    assert!(
        p.config
            .iter()
            .chain(&p.inputs)
            .all(|f| f.sha256.len() == 64)
    );
    assert!(p.inputs.iter().any(|f| f.path.ends_with("master.csv")));
    assert!(
        p.snapshot
            .iter()
            .any(|r| r[0] == "snapshot ID" && r[1].starts_with("SNP-"))
    );
    let pages = d.rendered.pages.join(" ");
    assert!(pages.contains(&d.rendered.model_sha256));
}

/// Verifies: SRS-RPT-006, SRS-SNP-005
#[test]
fn timelines_name_the_call_at_every_time_point() {
    let dir = tempfile::tempdir().unwrap();
    let snaps = snapshots(dir.path(), &["2h"]);
    let d = render(
        &snaps[0],
        &[],
        &fixture("config/labels.csv"),
        &fixture("config/lab.toml"),
    );
    let overview = &d.model.charts.overview;
    // The laboratory's report and replay time points up to the report's own (30m, 1h, 2h).
    let times: Vec<&str> = overview
        .milestones
        .iter()
        .map(|m| m.time.as_str())
        .collect();
    assert_eq!(times, ["30m", "1h", "2h"]);
    assert_eq!(
        overview
            .x_ticks
            .iter()
            .map(|t| t.label.as_str())
            .collect::<Vec<_>>(),
        ["T0", "T0+30m", "T0+1h", "T0+2h"]
    );
    let (earlier, current) = overview.milestones.split_at(2);
    assert!(earlier.iter().all(|m| m.call == "No call" && !m.current));
    assert_eq!(current[0].call, "Glioblastoma, IDH-wildtype");
    assert!(current[0].current);
    assert!(current[0].detail.starts_with("concordant"));
    // Every time point has labelled markers; the current one rings the supporting classifiers.
    for stage in 0..3 {
        assert!(overview.markers.iter().any(|m| m.stage == stage));
    }
    let st = overview
        .markers
        .iter()
        .find(|m| m.stage == 2 && m.lines[0].starts_with("ST "))
        .unwrap();
    assert_eq!(st.lines, ["ST 97 High ✔"]);
    assert!(st.strong);
    // Per classifier: the top-ranking class at each time point, with its statistics.
    let sturgeon = &d.model.classifiers[0].trend;
    assert_eq!(
        sturgeon
            .milestones
            .iter()
            .map(|m| m.call.as_str())
            .collect::<Vec<_>>(),
        [
            "Astrocytoma, IDH-mutant",
            "Glioblastoma, IDH-wildtype",
            "Glioblastoma, IDH-wildtype"
        ]
    );
    let last = sturgeon.markers.last().unwrap();
    assert_eq!(last.lines, ["97.0 High", "7,200 CpG", "7 updates ✔"]);
    assert!(last.strong);
    // Page 2, the timelines page, carries the calls as text.
    let second = squash(&d.rendered.pages[1]);
    assert!(second.contains("T0+2h · this report"), "{second}");
    assert!(second.contains("No call"));
}
