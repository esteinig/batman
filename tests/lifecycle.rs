// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lifecycle tests: review, authorise, amend and verify on the synthetic fixtures, through the
//! library (the operating system account is passed in; the binary reads it from the system).

#![allow(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};

use batman::audit::lifecycle::{IssueRequest, VersionState, amend, authorise, identify, verify};
use batman::audit::manifest::names;
use batman::audit::store::Store;
use batman::ingest::robin::{RobinSample, panel};
use batman::model::rules::Rules;
use batman::render::{DraftRequest, draft};
use batman::report::status::{ReportKind, ReportStatus};
use batman::snapshot::freeze;
use jiff::{SignedDuration, Timestamp};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

const STAFF: &str = r#"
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
account = "reg1"
name = "Dr R One"
role = "Pathology registrar"
report = true
"#;

/// A laboratory set up to issue: approved rules, the embedded font set, a store and a roster.
struct Setup {
    dir: tempfile::TempDir,
    rules: PathBuf,
    lab: PathBuf,
    labels: PathBuf,
    snapshot: PathBuf,
    cutoff: Timestamp,
}

impl Setup {
    fn new(approved: bool, fonts: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut rules = fs::read_to_string(fixture("config/rules.toml")).unwrap();
        if approved {
            rules = rules
                .replace("version = \"2026.1-draft\"", "version = \"2026.1\"")
                .replace(
                    "approved_by = \"\"",
                    "approved_by = \"Test validation lead\"",
                );
        }
        let rules_path = dir.path().join("rules.toml");
        fs::write(&rules_path, rules).unwrap();
        let lab = fs::read_to_string(fixture("config/lab.toml")).unwrap()
            + &format!("\n[report]\nfonts = \"{fonts}\"\n")
            + STAFF;
        let lab_path = dir.path().join("lab.toml");
        fs::write(&lab_path, lab).unwrap();
        Store::init(
            &dir.path().join("store"),
            "Test Neuropathology Laboratory",
            "TST",
            "2026-11-01T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let loaded = Rules::load(&rules_path).unwrap();
        let sample = RobinSample::load(&fixture("robin/TEST001")).unwrap();
        let check = panel::check(
            &sample.run,
            &loaded.value,
            &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
        )
        .unwrap();
        let snap = freeze::build(&freeze::Request {
            sample: &sample,
            rules: &loaded,
            panel: &check,
            timepoint: "2h".parse().unwrap(),
            t0: None,
            now: "2026-11-19T00:00:00Z".parse().unwrap(),
        })
        .unwrap();
        let snapshot = dir.path().join("snap_2h.json");
        freeze::write(&snap, &snapshot).unwrap();
        Self {
            rules: rules_path,
            lab: lab_path,
            labels: fixture("config/labels.csv"),
            snapshot,
            cutoff: snap.cutoff,
            dir,
        }
    }

    fn review(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn inputs<'a>(
        &'a self,
        review: &'a Path,
        request: &'a Path,
        now: Timestamp,
    ) -> DraftRequest<'a> {
        DraftRequest {
            snapshot: &self.snapshot,
            request,
            lab: &self.lab,
            rules: &self.rules,
            labels: &self.labels,
            history: &[],
            kind: ReportKind::Provisional,
            review: Some(review),
            now,
        }
    }

    fn store(&self) -> Store {
        Store::open(&self.dir.path().join("store"), Some("TST")).unwrap()
    }

    fn at(&self, minutes: i64) -> Timestamp {
        self.cutoff + SignedDuration::from_mins(minutes)
    }
}

fn accept(lab: &Setup) -> String {
    format!(
        r#"reported_by = "path1"
comment = "Methylation class supports the frozen-section impression."

[[verbal]]
given_by = "path1"
given_to = "Dr A Surgeon, neurosurgeon"
at = "{}"
read_back = true
note = "Provisional methylation class"
"#,
        lab.at(10)
    )
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Verifies: SRS-REV-003, SRS-AUD-002, SRS-AUD-004, SRS-AUD-005, SRS-AUD-006, SRS-AUD-007, SRS-AUD-001
#[test]
#[expect(clippy::too_many_lines, reason = "one scenario")]
fn draft_review_authorise_amend_and_verify() {
    let lab = Setup::new(true, "embedded");
    let request = fixture("config/request.json");
    let review = lab.review("review.toml", &accept(&lab));

    // A reviewed draft shows the reporter, the comment and the verbal report.
    let d = draft(&lab.inputs(&review, &request, lab.at(15))).unwrap();
    assert_eq!(
        d.model.headline.review_line,
        "Proposed by batman and accepted on review."
    );
    let first = squash(&d.rendered.pages[0]);
    assert!(first.contains("Dr P One, Neuropathologist (MED0000000001)"));
    assert!(first.contains("Methylation class supports the frozen-section impression."));
    assert!(first.contains("to Dr A Surgeon, neurosurgeon, read back"));
    assert!(first.contains("DRAFT"));

    // Only a rostered account with authorise may issue.
    let req = |account| IssueRequest {
        inputs: lab.inputs(&review, &request, lab.at(20)),
        account,
    };
    let err = authorise(&req("reg1"), lab.at(20)).unwrap_err();
    assert_eq!(err.exit_code(), 4);
    assert!(err.to_string().contains("may not authorise"), "{err}");
    // A stale result is refused (max_age_minutes = 60).
    let err = authorise(&req("path1"), lab.at(90)).unwrap_err();
    assert!(err.to_string().contains("max_age_minutes"), "{err}");

    let v1 = authorise(&req("path1"), lab.at(20)).unwrap();
    assert_eq!(v1.model.report.id, "TST-2026-00001");
    assert_eq!(v1.model.report.version, "v1");
    assert_eq!(v1.model.report.status, ReportStatus::Issued);
    assert_eq!(v1.model.report.badge, "PROVISIONAL INTRAOPERATIVE");
    let page = squash(&v1.rendered.pages[0]);
    assert!(
        !page.contains("DRAFT"),
        "an issued report carries no DRAFT mark"
    );
    assert!(page.contains("PROVISIONAL"));
    assert!(page.contains("Issued 04-Nov-2026 01:51 AEDT"), "{page}");
    assert!(page.contains("Dr P One, Neuropathologist (MED0000000001) · 04-Nov-2026 01:51 AEDT"));
    for name in [
        names::PDF,
        names::MODEL,
        names::SNAPSHOT,
        names::REQUEST,
        names::REVIEW,
        names::MANIFEST,
    ] {
        let path = v1.dir.join(name);
        assert!(
            fs::metadata(&path).unwrap().permissions().readonly(),
            "{name}"
        );
    }
    assert_eq!(
        v1.manifest.authorisation.pdf_sha256,
        batman::ingest::fsutil::sha256_hex(&fs::read(v1.dir.join(names::PDF)).unwrap())
    );
    assert_eq!(v1.manifest.authorisation.by.account, "path1");
    assert_eq!(v1.manifest.batman.executable_sha256.len(), 64);

    // The same snapshot cannot be issued twice; it is amended instead.
    let err = authorise(&req("path1"), lab.at(25)).unwrap_err();
    assert!(err.to_string().contains("use `batman amend"), "{err}");

    // Amend: the reviewer withholds the class; the proposal and the reason stay on the report.
    let withhold = lab.review(
        "review2.toml",
        &(accept(&lab)
            + "\n[result]\nconfidence = \"no_call\"\nreason = \"Tumour content below 20 % on review of the frozen section.\"\n"),
    );
    let amend_req = IssueRequest {
        inputs: lab.inputs(&withhold, &request, lab.at(300)),
        account: "path1",
    };
    let err = amend(&amend_req, "TST-2026-00001", " ", lab.at(300)).unwrap_err();
    assert!(err.to_string().contains("needs a reason"));
    let v2 = amend(
        &amend_req,
        "TST-2026-00001",
        "Tumour content reassessed",
        lab.at(300),
    )
    .unwrap();
    assert_eq!(v2.model.report.version, "v2");
    assert_eq!(v2.model.report.status, ReportStatus::Amended);
    assert_eq!(
        v2.model.report.badge,
        "AMENDED · PROVISIONAL INTRAOPERATIVE"
    );
    assert!(!v2.model.headline.is_call);
    assert!(
        v2.model
            .headline
            .review_line
            .contains("Glioblastoma, IDH-wildtype")
    );
    assert!(
        v2.model
            .headline
            .review_line
            .contains("Tumour content below 20 %")
    );
    assert_eq!(v2.model.versions.len(), 2);
    assert_eq!(v2.model.versions[0].status, "Issued, superseded");
    assert_eq!(v2.manifest.amends.as_ref().unwrap().version, 1);
    let page = squash(&v2.rendered.pages[0]);
    assert!(page.contains(
        "AMENDED REPORT: this version (v2) replaces v1. Reason: Tumour content reassessed"
    ));
    assert!(page.contains("NO CALL"));
    // The timeline's heading at this time point follows the review and names no class.
    let current = v2.model.charts.overview.milestones.last().unwrap();
    assert_eq!(
        (current.call.as_str(), current.detail.as_str()),
        ("No call", "set on review")
    );
    // v1 is marked superseded without touching its files.
    assert!(v1.dir.join(names::SUPERSEDED).is_file());
    assert!(v1.dir.join(names::SUPERSEDED_PDF).is_file());

    // Verify: every hash matches; v1 is superseded, v2 current; a PDF is identified.
    let store = lab.store();
    let checks = verify(&store, None).unwrap();
    assert_eq!(checks.len(), 2);
    assert!(checks.iter().all(|c| c.problems.is_empty()), "{checks:?}");
    assert_eq!(checks[0].state, VersionState::Superseded);
    assert_eq!(checks[1].state, VersionState::Current);
    let found = identify(&store, &v1.dir.join(names::PDF)).unwrap().unwrap();
    assert_eq!(
        found,
        ("TST-2026-00001".into(), 1, VersionState::Superseded)
    );
    let found = identify(&store, &v2.dir.join(names::PDF)).unwrap().unwrap();
    assert_eq!(found.2, VersionState::Current);
    assert!(identify(&store, &lab.snapshot).unwrap().is_none());

    // A changed record is found.
    let model = v2.dir.join(names::MODEL);
    let mut perms = fs::metadata(&model).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false, reason = "simulates tampering")]
    perms.set_readonly(false);
    fs::set_permissions(&model, perms).unwrap();
    fs::write(&model, "{}").unwrap();
    let checks = verify(&store, Some("TST-2026-00001")).unwrap();
    assert!(
        checks[1]
            .problems
            .iter()
            .any(|p| p.contains("model.json differs"))
    );
}

/// Verifies: SRS-AUD-004
#[test]
fn issue_refuses_draft_rules_and_fallback_fonts() {
    let lab = Setup::new(false, "source");
    let request = fixture("config/request.json");
    let review = lab.review("review.toml", &accept(&lab));
    let err = authorise(
        &IssueRequest {
            inputs: lab.inputs(&review, &request, lab.at(20)),
            account: "path1",
        },
        lab.at(20),
    )
    .unwrap_err();
    assert_eq!(err.exit_code(), 4);
    let message = err.to_string();
    assert!(message.contains("not approved"), "{message}");
    assert!(message.contains("embedded fallback"), "{message}");
    assert!(lab.store().report_ids().unwrap().is_empty());
}

/// Verifies: SRS-AUD-006
#[test]
fn amendment_must_be_for_the_same_patient_and_specimen() {
    let lab = Setup::new(true, "embedded");
    let request = fixture("config/request.json");
    let review = lab.review("review.toml", &accept(&lab));
    authorise(
        &IssueRequest {
            inputs: lab.inputs(&review, &request, lab.at(20)),
            account: "path1",
        },
        lab.at(20),
    )
    .unwrap();
    let other = lab.dir.path().join("other.json");
    fs::write(
        &other,
        fs::read_to_string(&request)
            .unwrap()
            .replace("TST0000001", "TST0000002"),
    )
    .unwrap();
    let err = amend(
        &IssueRequest {
            inputs: lab.inputs(&review, &other, lab.at(30)),
            account: "path1",
        },
        "TST-2026-00001",
        "Correction",
        lab.at(30),
    )
    .unwrap_err();
    assert_eq!(err.exit_code(), 4);
    assert!(
        err.to_string().contains("another patient or specimen"),
        "{err}"
    );
    // The refused amendment left no version behind.
    assert_eq!(lab.store().versions("TST-2026-00001").unwrap().len(), 1);
}
