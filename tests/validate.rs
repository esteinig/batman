// SPDX-License-Identifier: AGPL-3.0-or-later
//! `batman validate` on a synthetic cohort made from the TEST001 fixture: the same run under
//! four known diagnoses (correct, type wrong, wrong family) plus a run cut short and a missing
//! one.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use batman::error::Error;
use batman::{ValidateArgs, validate_command};
use jiff::Timestamp;
use serde_json::Value;

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

/// T0 of the fixture run.
const T0: u64 = 1_793_710_262;

/// A copy of TEST001 as sample `name`; `rows` keeps only the first score updates.
fn run(dir: &Path, name: &str, rows: Option<usize>) {
    let out = dir.join("runs").join(name);
    fs::create_dir_all(&out).unwrap();
    for entry in fs::read_dir(fixture("robin/TEST001")).unwrap() {
        let entry = entry.unwrap();
        let to = out.join(entry.file_name());
        let mut text = fs::read_to_string(entry.path()).unwrap();
        let file = entry.file_name().to_string_lossy().into_owned();
        if file == "master.csv" {
            text = text.replace("\"TEST001\"", &format!("\"{name}\""));
        } else if file == "batman_export.json" {
            text = text.replace(
                "\"sample_id\": \"TEST001\"",
                &format!("\"sample_id\": \"{name}\""),
            );
        } else if let (Some(n), true) = (rows, file.ends_with("_scores.csv")) {
            text = text.lines().take(n + 1).collect::<Vec<_>>().join("\n") + "\n";
        }
        fs::write(&to, text).unwrap();
        if file.ends_with("_mgmt.csv") || file.contains("coverage") {
            fs::File::options()
                .write(true)
                .open(&to)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(T0 + 16_200))
                .unwrap();
        }
    }
}

fn cohort(dir: &Path) -> PathBuf {
    run(dir, "RUN_A", None);
    run(dir, "RUN_B", None);
    run(dir, "RUN_C", None);
    run(dir, "RUN_D", Some(2));
    let path = dir.join("cohort.csv");
    fs::write(
        &path,
        "run_id,sample_dir,family,type,mgmt\n\
         RUN_A,runs/RUN_A,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",methylated\n\
         RUN_B,runs/RUN_B,Adult-type diffuse glioma,\"Astrocytoma, IDH-mutant\",unmethylated\n\
         RUN_C,runs/RUN_C,Embryonal tumour,\"Medulloblastoma, SHH-activated\",\n\
         RUN_D,runs/RUN_D,Adult-type diffuse glioma,,\n\
         RUN_E,runs/RUN_E,Adult-type diffuse glioma,,\n",
    )
    .unwrap();
    path
}

const SWEEP: &str = r#"[grid]
"classifier.*.min_probes" = [1000, 5000, 20000]
"integrate.concordant_min_high" = [1, 2]
"classifier.nanodx.tier_high" = [10.0, 50.0]

[acceptance]
max_wrong_pct = 30.0
min_call_pct = { "2h" = 50.0 }
min_mgmt_agreement_pct = 50.0
"#;

struct Paths {
    cohort: PathBuf,
    sweep: PathBuf,
    rules: PathBuf,
    labels: PathBuf,
    bed: PathBuf,
    lab: PathBuf,
}

fn paths(dir: &Path) -> Paths {
    let sweep = dir.join("sweep.toml");
    fs::write(&sweep, SWEEP).unwrap();
    Paths {
        cohort: cohort(dir),
        sweep,
        rules: fixture("config/rules.toml"),
        labels: fixture("config/labels.csv"),
        bed: fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
        lab: fixture("config/lab.toml"),
    }
}

fn args<'a>(
    p: &'a Paths,
    at: &'a [batman::snapshot::timepoint::Timepoint],
    out: &'a Path,
) -> ValidateArgs<'a> {
    ValidateArgs {
        cohort: &p.cohort,
        at,
        rules: &p.rules,
        labels: &p.labels,
        panel_bed: &p.bed,
        lab: &p.lab,
        sweep: Some(&p.sweep),
        output: out,
        now: "2026-11-19T00:00:00Z".parse::<Timestamp>().unwrap(),
    }
}

fn csv_rows(path: &Path) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut r = csv::Reader::from_path(path).unwrap();
    let headers = r.headers().unwrap().clone();
    r.records()
        .map(|row| {
            headers
                .iter()
                .zip(row.unwrap().iter())
                .map(|(h, v)| (h.to_owned(), v.to_owned()))
                .collect()
        })
        .collect()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Verifies: SRS-VAL-001, SRS-VAL-002, SRS-VAL-003, SRS-VAL-004, SRS-VAL-005
#[test]
#[expect(clippy::too_many_lines, reason = "one scenario")]
fn validate_measures_a_cohort_against_known_diagnoses() {
    let dir = tempfile::tempdir().unwrap();
    let p = paths(dir.path());
    let at: Vec<_> = ["1h", "2h", "24h"]
        .iter()
        .map(|t| t.parse().unwrap())
        .collect();
    let out = dir.path().join("out");
    let line = validate_command(&args(&p, &at, &out)).unwrap();
    assert!(line.starts_with("VAL-"), "{line}");
    assert!(line.contains("4 of 5 runs at 3 time points"), "{line}");

    for f in [
        "runs.csv",
        "metrics.csv",
        "classifiers.csv",
        "sweep.csv",
        "validation.json",
        "validation.pdf",
    ] {
        assert!(
            fs::metadata(out.join(f)).unwrap().permissions().readonly(),
            "{f}"
        );
    }

    // Every run at every time point, the missing one with its reason.
    let runs = csv_rows(&out.join("runs.csv"));
    assert_eq!(runs.len(), 4 * 3 + 1);
    let at2 = |id: &str| {
        runs.iter()
            .find(|r| r["run_id"] == id && r["timepoint"] == "2h")
            .unwrap()
            .clone()
    };
    assert_eq!(at2("RUN_A")["outcome"], "correct");
    assert_eq!(at2("RUN_B")["outcome"], "type wrong");
    assert_eq!(at2("RUN_C")["outcome"], "WRONG");
    assert_eq!(at2("RUN_D")["outcome"], "no call");
    let e = runs.iter().find(|r| r["run_id"] == "RUN_E").unwrap();
    assert_eq!(e["outcome"], "excluded");
    assert!(e["excluded"].contains("not found"));

    // Integrated metrics: 3 of 4 called at 2 h, 2 of them in the right family, 1 wrong.
    let m = csv_rows(&out.join("metrics.csv"));
    let m2 = m.iter().find(|r| r["timepoint"] == "2h").unwrap();
    assert_eq!((m2["runs"].as_str(), m2["calls_n"].as_str()), ("4", "3"));
    assert_eq!(m2["family_accuracy_n"], "2");
    assert_eq!(
        (
            m2["type_accuracy_n"].as_str(),
            m2["type_accuracy_of"].as_str()
        ),
        ("1", "2")
    );
    assert_eq!(
        (m2["wrong_n"].as_str(), m2["wrong_pct"].as_str()),
        ("1", "25.00")
    );
    assert_eq!(m2["wrong_low95"], "4.56");
    let m1 = m.iter().find(|r| r["timepoint"] == "1h").unwrap();
    assert_eq!(m1["insufficient_n"], "4");

    // The sweep: 3 × 2 × 2 points; nanodx tier_high 10 is below its tier_medium (invalid).
    let sweep = csv_rows(&out.join("sweep.csv"));
    let invalid: Vec<_> = sweep.iter().filter(|r| r["valid"] == "no").collect();
    assert_eq!(invalid.len(), 6);
    assert!(invalid[0]["failures"].contains("tier_high"));
    assert_eq!(sweep.len(), 6 + 6 * 3);
    // min_probes 20000 is never reached by the fixture: no call at 2 h, which fails min_call_pct.
    let high: Vec<_> = sweep
        .iter()
        .filter(|r| r["classifier.*.min_probes"] == "20000" && r["valid"] == "yes")
        .collect();
    assert!(high.iter().all(|r| r["meets"] == "no"));
    assert!(
        high.iter()
            .any(|r| r["failures"].contains("2h: call rate 0.0 % < 50 %"))
    );

    // The model and the PDF.
    let model: Value =
        serde_json::from_slice(&fs::read(out.join("validation.json")).unwrap()).unwrap();
    assert_eq!(model["schema"], "batman.validation/1");
    assert_eq!(model["excluded"]["rows"][0][0], "RUN_E");
    assert!(
        model["mgmt_line"]
            .as_str()
            .unwrap()
            .contains("agreement 1/2")
    );
    let pdf = fs::read(out.join("validation.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));

    // A golden of the parts that do not depend on where the test runs.
    let mut portable = serde_json::Map::new();
    for key in [
        "summary",
        "notes",
        "metrics",
        "metrics_more",
        "chart",
        "chart_alt",
        "classifiers",
        "time_to_call",
        "by_family",
        "cases",
        "mgmt",
        "mgmt_line",
        "acceptance",
        "baseline_acceptance",
        "sweep",
        "runs",
        "method",
    ] {
        portable.insert(key.into(), model[key].clone());
    }
    // The ID also hashes the batman version, which a release changes.
    assert!(model["id"].as_str().unwrap().starts_with("VAL-"));
    let actual = serde_json::to_string_pretty(&portable).unwrap() + "\n";
    let golden = fixture("golden/validation.json");
    if std::env::var_os("BATMAN_UPDATE_GOLDEN").is_some() {
        fs::write(&golden, &actual).unwrap();
    }
    assert_eq!(
        actual,
        fs::read_to_string(&golden).unwrap_or_default(),
        "validation model differs from {}; rerun with BATMAN_UPDATE_GOLDEN=1 after review",
        golden.display()
    );

    // The text of the report, typeset again from the same inputs.
    let assets = batman::render::assets(&batman::model::lab::Lab::load(&p.lab).unwrap()).unwrap();
    let model_v = return_model(&p, &at);
    let rendered = batman::render::render_validation(
        &model_v,
        &assets,
        "2026-11-19T00:00:00Z".parse().unwrap(),
    )
    .unwrap();
    let text = squash(&rendered.pages.join(" "));
    for want in [
        "VALIDATION",
        "Integrated result by time point",
        "Wrong and discordant proposals",
        "RUN_C",
        "Medulloblastoma, SHH-activated",
        "MGMT promoter methylation",
        "Threshold sweep",
        "Approved by (laboratory director)",
        "Not a patient report",
    ] {
        assert!(text.contains(want), "{want:?} not in the validation report");
    }
}

/// The model of a validation of `p` at `at`, built without writing files.
fn return_model(
    p: &Paths,
    at: &[batman::snapshot::timepoint::Timepoint],
) -> batman::validate::report::ValidationModel {
    use batman::validate::{cohort::Cohort, report, sweep::Sweep};
    let rules = batman::model::rules::Rules::load(&p.rules).unwrap();
    let labels = batman::model::labels::LabelMap::load(&p.labels).unwrap();
    let cohort = Cohort::load(&p.cohort).unwrap();
    let sweep = Sweep::load(&p.sweep).unwrap();
    let lab = batman::model::lab::Lab::load(&p.lab).unwrap();
    let now: Timestamp = "2026-11-19T00:00:00Z".parse().unwrap();
    let v = batman::validate::run(&batman::validate::Request {
        cohort: &cohort,
        rules: &rules,
        labels: &labels,
        panel_bed: &p.bed,
        timepoints: at,
        sweep: Some(&sweep),
        now,
    })
    .unwrap();
    let assets = batman::render::assets(&lab).unwrap();
    let (_, bed) = batman::ingest::fsutil::read_stable(&p.bed).unwrap();
    report::build(&report::Inputs {
        validation: &v,
        cohort: &cohort.source,
        rules: &rules,
        labels: &labels.source,
        panel_bed: &bed,
        sweep: Some((&sweep.value, &sweep.source)),
        lab: &lab.value,
        environment: &assets.environment,
        now,
    })
}

/// Verifies: SRS-VAL-005, SRS-VAL-004
#[test]
fn validate_never_overwrites_and_checks_the_acceptance_time_points() {
    let dir = tempfile::tempdir().unwrap();
    let p = paths(dir.path());
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let at: Vec<_> = ["2h"].iter().map(|t| t.parse().unwrap()).collect();
    let err = validate_command(&args(&p, &at, &out)).unwrap_err();
    assert!(matches!(err, Error::Exists { .. }), "{err}");

    let at: Vec<_> = ["1h"].iter().map(|t| t.parse().unwrap()).collect();
    let err = validate_command(&args(&p, &at, &dir.path().join("new"))).unwrap_err();
    assert!(err.to_string().contains("min_call_pct names 2h"), "{err}");
    assert!(!dir.path().join("new").exists());

    // The binary: an existing output directory is a safety refusal (exit code 4).
    let status = Command::new(env!("CARGO_BIN_EXE_batman"))
        .args(["-q", "validate", "--at", "2h", "--cohort"])
        .arg(&p.cohort)
        .arg("--rules")
        .arg(&p.rules)
        .arg("--labels")
        .arg(&p.labels)
        .arg("--panel-bed")
        .arg(&p.bed)
        .arg("--lab")
        .arg(&p.lab)
        .arg("-o")
        .arg(&out)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(4));
}
