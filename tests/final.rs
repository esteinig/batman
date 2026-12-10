// SPDX-License-Identifier: AGPL-3.0-or-later
//! Final report tests: molecular results frozen at the cut-off, the final draft, agreement with
//! the provisional report in the store and authorisation by a consultant.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use batman::audit::lifecycle::{IssueRequest, authorise};
use batman::audit::manifest::names;
use batman::audit::store::Store;
use batman::error::Error;
use batman::ingest::robin::{RobinSample, panel};
use batman::model::rules::Rules;
use batman::render::{DraftRequest, draft};
use batman::report::status::ReportKind;
use batman::snapshot::freeze;
use jiff::{SignedDuration, Timestamp};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

const STAFF: &str = r#"
[report]
fonts = "embedded"

[store]
path = "store"

[[staff]]
account = "path1"
name = "Dr P One"
role = "Neuropathologist"
registration = "MED0000000001"
report = true
authorise = true

[[staff]]
account = "cons1"
name = "Dr C One"
role = "Consultant neuropathologist"
registration = "MED0000000002"
report = true
authorise = true
authorise_final = true
"#;

/// T0 of the fixture run.
const T0: u64 = 1_793_710_262;

fn set_mtime(path: &Path, secs: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

/// A copy of TEST001 whose MGMT and coverage files were written `mgmt_after` seconds after T0.
fn sample(dir: &Path, mgmt_after: u64) -> PathBuf {
    let out = dir.join("TEST001");
    fs::create_dir_all(&out).unwrap();
    for entry in fs::read_dir(fixture("robin/TEST001")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), out.join(entry.file_name())).unwrap();
    }
    for name in [
        "1_mgmt.csv",
        "2_mgmt.csv",
        "2_mgmt.bed",
        "target_coverage.csv",
        "coverage_main.csv",
    ] {
        set_mtime(&out.join(name), T0 + mgmt_after);
    }
    set_mtime(&out.join("1_mgmt.csv"), T0 + 3600);
    set_mtime(&out.join("1_mgmt.bed"), T0 + 3600);
    out
}

struct Setup {
    dir: tempfile::TempDir,
    rules: PathBuf,
    lab: PathBuf,
    labels: PathBuf,
    request: PathBuf,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let rules = fs::read_to_string(fixture("config/rules.toml"))
            .unwrap()
            .replace("version = \"2026.1-draft\"", "version = \"2026.1\"")
            .replace(
                "approved_by = \"\"",
                "approved_by = \"Test validation lead\"",
            );
        let rules_path = dir.path().join("rules.toml");
        fs::write(&rules_path, rules).unwrap();
        let lab = fs::read_to_string(fixture("config/lab.toml")).unwrap() + STAFF;
        let lab_path = dir.path().join("lab.toml");
        fs::write(&lab_path, lab).unwrap();
        Store::init(
            &dir.path().join("store"),
            "Test Neuropathology Laboratory",
            "TST",
            "2026-11-01T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
        Self {
            rules: rules_path,
            lab: lab_path,
            labels: fixture("config/labels.csv"),
            request: fixture("config/request.json"),
            dir,
        }
    }

    fn snapshot(
        &self,
        sample_dir: &Path,
        at: &str,
    ) -> (PathBuf, batman::model::snapshot::Snapshot) {
        let rules = Rules::load(&self.rules).unwrap();
        let sample = RobinSample::load(sample_dir).unwrap();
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
        let path = self.dir.path().join(format!("snap_{at}.json"));
        if !path.exists() {
            freeze::write(&snap, &path).unwrap();
        }
        (path, snap)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn inputs<'a>(
        &'a self,
        snapshot: &'a Path,
        kind: ReportKind,
        review: Option<&'a Path>,
        now: Timestamp,
    ) -> DraftRequest<'a> {
        DraftRequest {
            snapshot,
            request: &self.request,
            lab: &self.lab,
            rules: &self.rules,
            labels: &self.labels,
            history: &[],
            kind,
            review,
            now,
        }
    }
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Verifies: SRS-SNP-006, SRS-ING-006, SRS-ING-007, SRS-ING-008, SRS-EXP-001
#[test]
fn molecular_results_are_taken_as_at_the_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let setup = Setup::new();
    // Written 4 h 30 min after T0: inside the 24 h window, outside the 2 h one (2 h + 120 min).
    let s = sample(dir.path(), 4 * 3600 + 1800);
    let (_, at24) = setup.snapshot(&s, "24h");
    let m = at24.molecular.as_ref().unwrap();
    assert_eq!(m.settle_minutes, 120);
    assert_eq!(m.mgmt.as_ref().unwrap().name, "2_mgmt.csv");
    assert_eq!(m.mgmt_analyses, 2);
    // The per-cytosine pileup of the same analysis, cut to the [mgmt] region.
    let pileup = m.mgmt.as_ref().unwrap().pileup.as_ref().unwrap();
    assert!(pileup.source.path.ends_with("2_mgmt.bed"));
    assert_eq!(pileup.rows.len(), 180);
    assert!(
        pileup
            .rows
            .iter()
            .all(|r| (129_466_536..=129_467_536).contains(&r.pos))
    );
    assert!(m.cnv.is_some() && m.fusions.is_some() && m.targets.is_some());
    assert!(m.robin.as_ref().unwrap().exporter_matches);
    assert!(m.excluded.is_empty(), "{:?}", m.excluded);
    // Every gene of the panel BED, in BED order.
    let genes = &m.cnv.as_ref().unwrap().genes;
    assert_eq!(genes.len(), 22);
    assert_eq!(genes[0].gene, "GENE_A");
    let egfr = genes.iter().find(|g| g.gene == "EGFR").unwrap();
    assert!(!egfr.values.is_empty());
    assert_eq!(
        m.cnv.as_ref().unwrap().track,
        batman::model::rules::CnvTrack::Log2
    );
    assert!(m.cnv.as_ref().unwrap().bands.len() > 48);
    assert_eq!(m.cnv.as_ref().unwrap().centromeres.len(), 24);
    assert!(m.cnv.as_ref().unwrap().reference_mask);

    let (_, at2) = setup.snapshot(&s, "2h");
    let m = at2.molecular.as_ref().unwrap();
    // 1_mgmt.csv (T0 + 1 h) is in the window; the later results are not.
    assert_eq!(m.mgmt.as_ref().unwrap().name, "1_mgmt.csv");
    assert!(m.cnv.is_none() && m.fusions.is_none() && m.targets.is_none());
    let excluded = m.excluded.join("\n");
    for what in [
        "MGMT: 1 result file",
        "copy number: CNV3.npy",
        "fusions:",
        "target coverage",
    ] {
        assert!(excluded.contains(what), "{what} not in {excluded}");
    }

    // A sample without molecular files gives a snapshot without the `molecular` key, as before.
    let plain = tempfile::tempdir().unwrap();
    let only = plain.path().join("TEST001");
    fs::create_dir_all(&only).unwrap();
    for name in [
        "master.csv",
        "sturgeon_scores.csv",
        "nanodx_scores.csv",
        "PanNanoDX_scores.csv",
        "random_forest_scores.csv",
    ] {
        fs::copy(fixture("robin/TEST001").join(name), only.join(name)).unwrap();
    }
    let (_, old) = Setup::new().snapshot(&only, "2h");
    assert!(old.molecular.is_none());
    let json = serde_json::to_value(&old).unwrap();
    assert!(json.get("molecular").is_none());
}

/// The final report's pages: the result, the clinical details and sign-off, the classifier
/// summary before the molecular summary,
/// and the sample and sequencing quality on page 1; the classifier and CpG site timelines on
/// page 2; the molecular section next, its parts each on a page of their own, before the
/// evidence by classifier.
fn assert_final_layout(pages: &[String]) {
    let pages: Vec<String> = pages.iter().map(|p| squash(p)).collect();
    // The page each needle is on; usize::MAX (never in order) when it is on none.
    let on = |needle: &str| {
        pages
            .iter()
            .position(|p| p.contains(needle))
            .unwrap_or(usize::MAX)
    };
    for want in [
        "INTEGRATED DIAGNOSIS",
        "Molecular finding (section 3)",
        "Sample and sequencing quality",
        "Mean panel target depth",
        "Clinical details",
    ] {
        assert_eq!(on(want), 0, "{want:?} not on page 1");
    }
    let first = &pages[0];
    let at = |needle: &str| first.find(needle).unwrap();
    let table = at("Call (CNS5 family)");
    assert!(at("Clinical details") < table && at("Authorised by") < table);
    assert!(table < at("Molecular finding (section 3)"));
    assert!(at("Molecular finding (section 3)") < at("Sample and sequencing quality"));
    for want in ["2 Classifier timelines", "Timeline of CpG sites used"] {
        assert_eq!(on(want), 1, "{want:?} not on page 2");
    }
    let mgmt = on("3.1 MGMT promoter methylation");
    assert!(mgmt < pages.len(), "no MGMT part");
    assert_eq!(on("3 Supplementary genomic and molecular analysis"), mgmt);
    let order = [
        mgmt,
        on("3.2 Copy number"),
        on("3.3 Fusions"),
        on("3.4 Target coverage"),
        on("4 Evidence by classifier"),
    ];
    assert!(
        mgmt == 2 && order.windows(2).all(|w| w[0] < w[1]) && order[4] < pages.len(),
        "MGMT, copy number, fusions, coverage and the classifier sections do not each start a page: {order:?}"
    );
    assert_eq!(
        on("Sample and sequencing"),
        0,
        "no separate quality section"
    );
}

/// The revised copy number, fusion and coverage parts: ROBIN's copy number summary, whole
/// chromosome, regional and arm events (21p's residual bins are not a gain; 19q's low-level
/// shift is not a gain on the log2 track), the panel genes with a high-level gain or deep loss,
/// the genome-wide fusion table, and the targets with unexpected coverage.
fn assert_revised_molecular(text: &str) {
    for want in [
        "Copy number summary Value Genetic sex XY Bin width 1,000,000 Variance 0.00 Genes in gained regions 5 Genes in lost regions 5",
        "Whole chromosome events Chr State Mean CNV 7 GAIN 0.62 10 LOSS -1.00",
        "9 chr9 p4-p4 20.00 30.00 10.00 -0.52 LOSS CDKN2A, CDKN2B",
        "7 chr7 q2-q11 61.10 159.35 98.25 0.58 GAIN BRAF, CDK6, KIAA1549, MET",
        "Genes with a high-level gain or deep loss Gene Position (panel BED) CNV Call EGFR chr7:55,019,017-55,211,628 +2.70 high-level gain CDKN2A",
        "Genome-wide candidates outside the panel (not reported)",
        "ETV6::NTRK3 6",
        "MET::PTPRZ1 5",
        "Genes with higher or lower coverage than expected",
        "EGFR chr7 118.4× 61.2×",
        "Higher",
    ] {
        assert!(text.contains(want), "{want:?} not in the final draft");
    }
    assert!(
        !text.contains("+21p") && !text.contains("+19q"),
        "overcalled arms"
    );
}

/// Verifies: SRS-RPT-011, SRS-RPT-012, SRS-RPT-009, SRS-DEC-008, SRS-DEC-009, SRS-DEC-010, SRS-DEC-011
#[test]
fn final_draft_prints_molecular_findings_and_the_integrated_diagnosis() {
    let dir = tempfile::tempdir().unwrap();
    let setup = Setup::new();
    let s = sample(dir.path(), 4 * 3600 + 1800);
    let (snap, _) = setup.snapshot(&s, "24h");
    let now: Timestamp = "2026-11-06T00:00:00Z".parse().unwrap();
    let d = draft(&setup.inputs(&snap, ReportKind::Final, None, now)).unwrap();
    let m = &d.model;
    assert_eq!(m.report.badge, "DRAFT · FINAL");
    let molecular = m.molecular.as_ref().unwrap();
    assert_eq!(
        molecular.summary[0][1],
        "Methylated (33.8 % mean methylation)"
    );
    assert!(molecular.summary[1][1].starts_with("+7, −10; +7/−10"));
    assert_eq!(molecular.summary[2][1], "FGFR3::TACC3 (7 reads)");
    assert!(!m.integrated.as_ref().unwrap().complete);
    let lollipop = molecular.mgmt.lollipop.as_ref().unwrap();
    assert_eq!(lollipop.pops.len(), 180);
    assert_eq!(lollipop.marks.len(), 4);
    assert_eq!(lollipop.sites[0][0], "1");
    assert!(
        lollipop.sites[0][2].ends_with("reads)"),
        "{:?}",
        lollipop.sites[0]
    );
    assert!(lollipop.pops.iter().all(|p| (0.0..=1.0).contains(&p.x)));
    assert!(m.agreement.is_empty());
    assert_eq!(
        m.agreement_note,
        "No provisional or interim report of this specimen has been issued."
    );
    assert_final_layout(&d.rendered.pages);
    let text = squash(&d.rendered.pages.join(" "));
    for want in [
        "INTEGRATED DIAGNOSIS",
        "3 Supplementary genomic and molecular analysis",
        "MGMT promoter methylation: Methylated",
        "FGFR3::TACC3",
        "EGFR",
        "high-level gain",
        "Not reported, fewer than 4 reads: EGFR::SEPTIN14 (2).",
        "0.6.0 (validated with these rules)",
        "Mean panel target depth",
        "Agreement with earlier reports",
        "Promoter CpG island by CpG and strand",
        "chr10:129,466,536–129,467,536",
        "Lower half (129,466,536–129,467,035)",
    ] {
        assert!(text.contains(want), "{want:?} not in the final draft");
    }
    assert!(!text.contains("They follow in the final report"));
    assert_revised_molecular(&text);
    // The review is still to come: the draft says what stops issuing it.
    assert!(
        m.notes.iter().all(|n| !n.contains("cannot be issued")),
        "{:?}",
        m.notes
    );

    // The final report golden: the parts that do not depend on the checkout.
    let model: serde_json::Value = serde_json::from_slice(&d.rendered.model_json).unwrap();
    let mut portable = serde_json::Map::new();
    for key in [
        "report",
        "headline",
        "integrated",
        "molecular",
        "agreement",
        "agreement_note",
        "agreement_line",
        "sections",
        "method",
    ] {
        portable.insert(key.into(), model[key].clone());
    }
    assert!(
        portable["report"]["id"]
            .as_str()
            .unwrap()
            .starts_with("TST-DRAFT-")
    );
    portable["report"]["id"] = "<draft id>".into();
    let actual = serde_json::to_string_pretty(&portable).unwrap() + "\n";
    let golden = fixture("golden/final_24h.json");
    if std::env::var_os("BATMAN_UPDATE_GOLDEN").is_some() {
        fs::write(&golden, &actual).unwrap();
    }
    let expected = fs::read_to_string(&golden).unwrap_or_default();
    assert_eq!(
        actual,
        expected,
        "final report model differs from {}; rerun with BATMAN_UPDATE_GOLDEN=1 after review",
        golden.display()
    );
}

/// Verifies: SRS-AUD-008, SRS-AUD-009, SRS-AUD-010, SRS-RPT-010, SRS-REV-004
#[test]
#[expect(clippy::too_many_lines, reason = "one scenario")]
fn final_report_needs_a_consultant_the_diagnosis_and_agreement_with_provisionals() {
    let dir = tempfile::tempdir().unwrap();
    let setup = Setup::new();
    let s = sample(dir.path(), 4 * 3600 + 1800);
    let (snap2, at2) = setup.snapshot(&s, "2h");
    let (snap24, _) = setup.snapshot(&s, "24h");

    // The provisional report at 2 h.
    let at = |t: Timestamp, m: i64| t + SignedDuration::from_mins(m);
    let review2 = setup.file(
        "review_2h.toml",
        "reported_by = \"path1\"\ncomment = \"Supports the frozen section.\"\n",
    );
    let issued2 = authorise(
        &IssueRequest {
            inputs: setup.inputs(
                &snap2,
                ReportKind::Provisional,
                Some(&review2),
                at(at2.cutoff, 10),
            ),
            account: "path1",
        },
        at(at2.cutoff, 15),
    )
    .unwrap();
    let provisional_id = issued2.model.report.id.clone();

    let now: Timestamp = "2026-11-06T00:00:00Z".parse().unwrap();
    // [integrated] does not belong in a provisional review.
    let wrong = setup.file(
        "review_wrong.toml",
        "reported_by = \"path1\"\n[integrated]\ndiagnosis = \"x\"\nhistology = \"x\"\ngrade = \"x\"\n",
    );
    let err = authorise(
        &IssueRequest {
            inputs: setup.inputs(
                &snap2,
                ReportKind::Provisional,
                Some(&wrong),
                at(at2.cutoff, 10),
            ),
            account: "path1",
        },
        at(at2.cutoff, 16),
    )
    .unwrap_err();
    let Error::IssueRefused { problems } = &err else {
        panic!("{err}");
    };
    assert_eq!(
        problems[0],
        "[integrated] belongs in the review of a final report"
    );

    // A neuropathologist without authorise_final may not authorise a final report.
    let bare = setup.file("review_final_bare.toml", "reported_by = \"cons1\"\n");
    let err = authorise(
        &IssueRequest {
            inputs: setup.inputs(&snap24, ReportKind::Final, Some(&bare), now),
            account: "path1",
        },
        now,
    )
    .unwrap_err();
    assert!(matches!(err, Error::NotAuthorised { .. }), "{err}");
    assert!(err.to_string().contains("authorise a final report"));

    // A consultant still needs the integrated diagnosis and the CNV review.
    let err = authorise(
        &IssueRequest {
            inputs: setup.inputs(&snap24, ReportKind::Final, Some(&bare), now),
            account: "cons1",
        },
        now,
    )
    .unwrap_err();
    let Error::IssueRefused { problems } = &err else {
        panic!("{err}");
    };
    let all = problems.join("\n");
    assert!(all.contains("[integrated]"), "{all}");
    assert!(all.contains("cnv_reviewed"), "{all}");

    let full = setup.file(
        "review_final.toml",
        r#"reported_by = "cons1"
comment = "Integrated with the permanent sections."
cnv_reviewed = true

[integrated]
diagnosis = "Glioblastoma, IDH-wildtype"
histology = "Glioblastoma"
grade = "CNS WHO grade 4"
molecular = "IDH wild type; MGMT promoter methylated; +7/−10; EGFR amplification; FGFR3::TACC3"
"#,
    );
    let issued = authorise(
        &IssueRequest {
            inputs: setup.inputs(&snap24, ReportKind::Final, Some(&full), now),
            account: "cons1",
        },
        now,
    )
    .unwrap();
    let m = &issued.model;
    assert_eq!(m.report.badge, "FINAL");
    assert_eq!(m.report.watermark, None);
    assert!(m.integrated.as_ref().unwrap().complete);
    assert_eq!(m.agreement.len(), 1);
    assert_eq!(m.agreement[0].report, format!("{provisional_id} v1"));
    assert_eq!(m.agreement[0].agreement, "Agrees");
    assert!(
        m.agreement_line
            .starts_with("Consistent with the issued earlier report")
    );
    // The ladder comes from the store: the issued 2 h report and this one.
    assert_eq!(m.ladder.len(), 2);
    assert!(m.ladder[0].timepoint.contains("2 h"));
    assert!(issued.dir.join("history-1.json").exists());
    assert!(issued.dir.join(names::MANIFEST).exists());
    let text = squash(&issued.rendered.pages.join(" "));
    assert!(text.contains("Glioblastoma, IDH-wildtype"));
    assert!(text.contains("CNS WHO grade 4"));
    assert!(text.contains(&format!("{provisional_id} v1")));
    assert!(!text.contains("PROVISIONAL INTRAOPERATIVE · "));
}

/// Verifies: SRS-AUD-010
#[test]
fn a_final_report_is_refused_without_verified_robin_assets() {
    let dir = tempfile::tempdir().unwrap();
    let setup = Setup::new();
    let s = sample(dir.path(), 4 * 3600 + 1800);
    // The rules accept another ROBIN version only.
    let rules = fs::read_to_string(&setup.rules).unwrap().replace(
        "robin_versions = [\"0.6.0\"]",
        "robin_versions = [\"0.5.0\"]",
    );
    fs::write(&setup.rules, rules).unwrap();
    let (snap24, _) = setup.snapshot(&s, "24h");
    let full = setup.file(
        "review_final.toml",
        "reported_by = \"cons1\"\ncnv_reviewed = true\n[integrated]\ndiagnosis = \"d\"\nhistology = \"h\"\ngrade = \"g\"\n",
    );
    let now: Timestamp = "2026-11-06T00:00:00Z".parse().unwrap();
    let err = authorise(
        &IssueRequest {
            inputs: setup.inputs(&snap24, ReportKind::Final, Some(&full), now),
            account: "cons1",
        },
        now,
    )
    .unwrap_err();
    let Error::IssueRefused { problems } = &err else {
        panic!("{err}");
    };
    assert!(
        problems
            .iter()
            .any(|p| p.contains("ROBIN 0.6.0 is not in [final] robin_versions")),
        "{problems:?}"
    );
}
