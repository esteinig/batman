// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integration tests: run the built `batman` binary on the synthetic ROBIN fixtures in
//! `tests/fixtures` (no real patient data).

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::*;

#[allow(
    clippy::unwrap_used,
    reason = "test helper: a missing binary must fail the test"
)]
fn bin() -> Command {
    Command::cargo_bin("batman").unwrap()
}

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

fn sample() -> PathBuf {
    fixture("robin/TEST001")
}
fn rules() -> PathBuf {
    fixture("config/rules.toml")
}
fn labels() -> PathBuf {
    fixture("config/labels.csv")
}
fn bed() -> PathBuf {
    fixture("robin/resources/rCNS2_panel_name_uniq.bed")
}

fn snapshot(dir: &Path, at: &str) -> PathBuf {
    let out = dir.join(format!("snap_{at}.json"));
    bin()
        .arg("snapshot")
        .arg(sample())
        .args(["--at", at, "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(&out)
        .assert()
        .success();
    out
}

#[allow(
    clippy::unwrap_used,
    reason = "test helper: invalid JSON must fail the test"
)]
fn decide(snapshot: &Path, rules: &Path) -> serde_json::Value {
    let out = bin()
        .arg("decide")
        .arg("--snapshot")
        .arg(snapshot)
        .arg("--rules")
        .arg(rules)
        .arg("--labels")
        .arg(labels())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    serde_json::from_slice(&out).unwrap()
}

/// Verifies: SRS-CLI-001
#[test]
fn help_and_version_are_available() {
    bin()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage:"))
        .stdout(predicate::str::contains("snapshot"))
        .stdout(predicate::str::contains("replay"));
    bin()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
}

/// Verifies: SRS-CLI-002
#[test]
fn errors_go_to_stderr_with_distinct_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    bin()
        .arg("snapshot")
        .arg(dir.path().join("NOSUCHSAMPLE"))
        .args(["--at", "2h", "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(dir.path().join("s.json"))
        .assert()
        .code(3)
        .stdout("")
        .stderr(predicate::str::contains("required input not found"));
    bin().args(["snapshot"]).assert().code(2);
}

/// Verifies: SRS-LOG-001
#[test]
fn verbose_logs_to_stderr_not_stdout() {
    bin()
        .args(["-v", "config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--sample")
        .arg(sample())
        .assert()
        .success()
        .stdout(predicate::str::contains("0 error(s)"))
        .stdout(predicate::str::contains("[DEBUG]").not())
        .stderr(predicate::str::contains(
            "[DEBUG] TEST001: Sturgeon has 29 updates",
        ));
}

/// Verifies: SRS-LOG-002
#[test]
fn log_file_receives_messages_at_its_own_level() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("logs/run.log");
    bin()
        .args(["-qqq", "config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--sample")
        .arg(sample())
        .arg("--log-file")
        .arg(&log)
        .assert()
        .success()
        .stderr("");
    let written = fs::read_to_string(&log).unwrap();
    assert!(written.contains("DEBUG"), "log file was {written:?}");
    assert!(
        written.contains("Sturgeon has 29 updates"),
        "log file was {written:?}"
    );
}

/// Verifies: SRS-ING-001, SRS-ING-003, SRS-SNP-001, SRS-SNP-002, SRS-SNP-004
#[test]
fn snapshot_freezes_the_sample_at_the_cutoff() {
    let dir = tempfile::tempdir().unwrap();
    let path = snapshot(dir.path(), "2h");
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    let snap: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(snap["schema"], "batman.snapshot/1");
    assert_eq!(snap["sample_id"], "TEST001");
    assert_eq!(snap["t0"], "2026-11-03T12:31:02Z");
    assert_eq!(snap["t0_source"], "master_csv");
    assert_eq!(snap["timepoint"], "2h");
    assert_eq!(snap["cutoff"], "2026-11-03T14:31:02Z");
    let sturgeon = &snap["classifiers"]["sturgeon"];
    assert_eq!(sturgeon["status"], "ok");
    assert_eq!(sturgeon["result_time"], "2026-11-03T14:31:02Z");
    assert_eq!(sturgeon["number_probes"], 7200);
    assert_eq!(sturgeon["top_class"], "GBM_IDHwt");
    // nanodx_scores.csv is lower case in the fixture: found case-insensitively.
    assert_eq!(snap["classifiers"]["nanodx"]["status"], "ok");
    let inputs = snap["provenance"]["inputs"].as_array().unwrap();
    assert_eq!(inputs.len(), 5);
    assert!(
        inputs
            .iter()
            .all(|i| i["sha256"].as_str().unwrap().len() == 64)
    );
    assert!(snap["snapshot_id"].as_str().unwrap().starts_with("SNP-"));

    // Same inputs, same content ID.
    let again = snapshot(dir.path(), "2h0m");
    let again: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(again).unwrap()).unwrap();
    assert_eq!(snap["snapshot_id"], again["snapshot_id"]);
}

/// Verifies: SRS-SNP-004
#[test]
fn snapshots_are_never_overwritten_and_edits_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    let path = snapshot(dir.path(), "2h");
    bin()
        .arg("snapshot")
        .arg(sample())
        .args(["--at", "4h", "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(&path)
        .assert()
        .code(4)
        .stderr(predicate::str::contains("already exists"));

    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("\"number_probes\": 7200", "\"number_probes\": 72000");
    let edited = dir.path().join("edited.json");
    fs::write(&edited, text).unwrap();
    bin()
        .arg("decide")
        .arg("--snapshot")
        .arg(&edited)
        .arg("--rules")
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .assert()
        .code(3)
        .stderr(predicate::str::contains("does not match its content"));
}

/// Verifies: SRS-SNP-001
#[test]
fn a_cutoff_in_the_future_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    bin()
        .arg("snapshot")
        .arg(sample())
        .args(["--at", "1h", "--t0", "2099-01-01T00:00:00Z", "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(dir.path().join("s.json"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("in the future"));
}

/// Verifies: SRS-ING-004
#[test]
fn runs_on_other_panels_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    bin()
        .arg("snapshot")
        .arg(fixture("robin/WRONGPANEL"))
        .args(["--at", "2h", "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(dir.path().join("s.json"))
        .assert()
        .code(4)
        .stderr(predicate::str::contains("analysis_panel is \"AML\""));
    assert!(!dir.path().join("s.json").exists());
}

/// Verifies: SRS-ING-004
#[test]
fn a_changed_panel_bed_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let edited = dir.path().join("rCNS2_panel_name_uniq.bed");
    let mut bed_text = fs::read_to_string(bed()).unwrap();
    bed_text.push_str("chr2\t1\t2\tEXTRA\n");
    fs::write(&edited, bed_text).unwrap();
    bin()
        .arg("snapshot")
        .arg(sample())
        .args(["--at", "2h", "--rules"])
        .arg(rules())
        .arg("--panel-bed")
        .arg(&edited)
        .arg("-o")
        .arg(dir.path().join("s.json"))
        .assert()
        .code(4)
        .stderr(predicate::str::contains("panel check failed"));
}

/// Verifies: SRS-DEC-001, SRS-DEC-002, SRS-DEC-003, SRS-DEC-004, SRS-DEC-005, SRS-DEC-007
#[test]
fn decide_proposes_a_concordant_call_at_2h() {
    let dir = tempfile::tempdir().unwrap();
    let result = decide(&snapshot(dir.path(), "2h"), &rules());
    let integrated = &result["integrated"];
    assert_eq!(integrated["state"], "concordant");
    assert_eq!(integrated["family"], "Adult-type diffuse glioma");
    assert_eq!(integrated["cns5_type"], "Glioblastoma, IDH-wildtype");
    assert_eq!(
        integrated["supporting"],
        serde_json::json!(["sturgeon", "nanodx"])
    );
    let rf = &result["classifiers"]["random_forest"];
    assert_eq!(rf["tier"], "high");
    assert_eq!(rf["stable"], false, "3 updates over 20 min < 30 min");
    let sturgeon = &result["classifiers"]["sturgeon"];
    assert_eq!(sturgeon["gate"]["passed"], true);
    assert_eq!(
        sturgeon["label"]["cns5_family"],
        "Adult-type diffuse glioma"
    );
    assert_eq!(sturgeon["first_reportable"], "2026-11-03T14:31:02Z");
    assert_eq!(result["rules_approved"], false);
    assert_eq!(result["auto_tier"], true);
}

/// Verifies: SRS-DEC-006
#[test]
fn auto_tier_off_is_carried_into_the_proposal() {
    let dir = tempfile::tempdir().unwrap();
    let snap = snapshot(dir.path(), "2h");
    let manual = dir.path().join("rules_manual.toml");
    let text = fs::read_to_string(rules())
        .unwrap()
        .replace("auto_tier = true", "auto_tier = false");
    fs::write(&manual, text).unwrap();
    let result = decide(&snap, &manual);
    assert_eq!(result["auto_tier"], false);
    let warnings = result["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("by hand"))
    );
    assert!(warnings.iter().any(|w| {
        w.as_str()
            .unwrap()
            .contains("snapshot was taken with rules")
    }));
}

/// Verifies: SRS-RPL-001, SRS-DEC-005
#[test]
fn replay_writes_calls_versus_time() {
    let out = bin()
        .arg("replay")
        .arg(sample())
        .args(["--at", "1h,2h,4h", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--panel-bed")
        .arg(bed())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let mut reader = csv::Reader::from_reader(out.as_slice());
    let headers = reader.headers().unwrap().clone();
    let col = |name: &str| headers.iter().position(|h| h == name).unwrap();
    let rows: Vec<csv::StringRecord> = reader.records().map(Result::unwrap).collect();
    let cell = |row: usize, name: &str| rows[row].get(col(name)).unwrap().to_owned();
    assert_eq!(rows.len(), 3);
    assert_eq!(cell(0, "timepoint"), "1h");
    assert_eq!(cell(0, "state"), "insufficient_data");
    assert_eq!(cell(0, "family"), "");
    assert_eq!(cell(1, "state"), "concordant");
    assert_eq!(cell(1, "supporting"), "sturgeon;nanodx");
    assert_eq!(cell(2, "state"), "concordant");
    assert_eq!(cell(2, "supporting"), "sturgeon;nanodx;random_forest");
    assert_eq!(cell(2, "sturgeon_number_probes"), "14400");
}

/// Verifies: SRS-CFG-001
#[test]
fn config_check_reports_unusable_and_unapproved_rules() {
    bin()
        .args(["config-check", "--rules"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("config/examples/rules.toml"))
        .arg("--labels")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("config/examples/labels.csv"))
        .assert()
        .code(3)
        .stdout(predicate::str::contains("is not a SHA-256"))
        .stdout(predicate::str::contains("min_probes = 0 is a placeholder"));
    bin()
        .args(["config-check", "--require-approved", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .assert()
        .code(3)
        .stdout(predicate::str::contains("error: ").and(predicate::str::contains("not approved")));
}

/// Verifies: SRS-CFG-002
#[test]
fn config_check_finds_unmapped_labels_in_samples() {
    let dir = tempfile::tempdir().unwrap();
    let partial = dir.path().join("labels.csv");
    let mut text = fs::read_to_string(labels())
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("random_forest,MB,"))
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');
    fs::write(&partial, text).unwrap();
    bin()
        .args(["config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(&partial)
        .arg("--sample")
        .arg(sample())
        .assert()
        .code(3)
        .stdout(predicate::str::contains(
            "Random forest class \"MB\" is not in labels.csv",
        ));
}

/// Verifies: SRS-CFG-003
#[test]
fn config_check_validates_the_lab_against_its_jurisdiction() {
    bin()
        .args(["config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--lab")
        .arg(fixture("config/lab.toml"))
        .assert()
        .success()
        .stdout(predicate::str::contains("0 error(s)"));
    bin()
        .args(["config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--lab")
        .arg(fixture("config/lab_us_incomplete.toml"))
        .assert()
        .code(3)
        .stdout(predicate::str::contains(
            "[identifiers] clia is required in United States",
        ));
    bin()
        .args(["config-check", "--rules"])
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--lab")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("config/examples/lab.toml"))
        .assert()
        .stdout(predicate::str::contains("lab.toml").not());
}

/// Verifies: SRS-RPL-001
#[test]
fn replay_defaults_to_the_rules_replay_timepoints() {
    let out = bin()
        .arg("replay")
        .arg(sample())
        .arg("--rules")
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("--panel-bed")
        .arg(bed())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let mut reader = csv::Reader::from_reader(out.as_slice());
    let col = reader
        .headers()
        .unwrap()
        .iter()
        .position(|h| h == "timepoint")
        .unwrap();
    let timepoints: Vec<String> = reader
        .records()
        .map(|r| r.unwrap().get(col).unwrap().to_owned())
        .collect();
    assert_eq!(timepoints, ["30m", "1h", "2h", "4h", "8h", "12h", "24h"]);

    let dir = tempfile::tempdir().unwrap();
    let without = dir.path().join("rules.toml");
    let text = fs::read_to_string(rules()).unwrap();
    let text = text
        .lines()
        .filter(|l| !l.starts_with("replay"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&without, text).unwrap();
    bin()
        .arg("replay")
        .arg(sample())
        .arg("--rules")
        .arg(&without)
        .arg("--labels")
        .arg(labels())
        .arg("--panel-bed")
        .arg(bed())
        .assert()
        .code(3)
        .stderr(predicate::str::contains(
            "give --at or set [timepoints] replay",
        ));
}

fn request() -> PathBuf {
    fixture("config/request.json")
}

fn render_cmd(snapshot: &Path, request: &Path, output: &Path) -> Command {
    let mut cmd = bin();
    cmd.arg("render")
        .arg("--snapshot")
        .arg(snapshot)
        .arg("--request")
        .arg(request)
        .arg("--lab")
        .arg(fixture("config/lab.toml"))
        .arg("--rules")
        .arg(rules())
        .arg("--labels")
        .arg(labels())
        .arg("-o")
        .arg(output);
    cmd
}

/// Verifies: SRS-RND-003, SRS-RND-002, SRS-RPT-002
#[test]
fn render_writes_a_read_only_draft_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let snap = snapshot(dir.path(), "2h");
    let pdf = dir.path().join("draft.pdf");
    let model = dir.path().join("model.json");
    render_cmd(&snap, &request(), &pdf)
        .arg("--model")
        .arg(&model)
        .assert()
        .success();
    assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
    assert!(fs::metadata(&pdf).unwrap().permissions().readonly());
    let m: serde_json::Value = serde_json::from_str(&fs::read_to_string(&model).unwrap()).unwrap();
    assert_eq!(m["report"]["status"], "draft");
    assert_eq!(m["report"]["watermark"], "DRAFT");
    render_cmd(&snap, &request(), &pdf)
        .assert()
        .code(4)
        .stderr(predicate::str::contains("already exists"));
}

/// Verifies: SRS-REQ-002
#[test]
fn render_refuses_a_request_for_another_sample() {
    let dir = tempfile::tempdir().unwrap();
    let snap = snapshot(dir.path(), "2h");
    let other = dir.path().join("request.json");
    fs::write(
        &other,
        fs::read_to_string(request())
            .unwrap()
            .replace("\"TEST001\"", "\"TEST002\""),
    )
    .unwrap();
    let pdf = dir.path().join("draft.pdf");
    render_cmd(&snap, &other, &pdf)
        .assert()
        .code(4)
        .stderr(predicate::str::contains("specimen check failed"));
    assert!(!pdf.exists());
}

/// Verifies: SRS-LOG-003, SRS-REQ-001
#[test]
fn logs_and_errors_never_contain_patient_data() {
    let dir = tempfile::tempdir().unwrap();
    let snap = snapshot(dir.path(), "2h");
    let pdf = dir.path().join("draft.pdf");
    let out = render_cmd(&snap, &request(), &pdf)
        .arg("-vv")
        .assert()
        .success()
        .get_output()
        .clone();
    let bad = dir.path().join("bad.json");
    fs::write(
        &bad,
        fs::read_to_string(request())
            .unwrap()
            .replace("\"1970-01-09\"", "\"1970-13-09\""),
    )
    .unwrap();
    let err = render_cmd(&snap, &bad, &dir.path().join("x.pdf"))
        .assert()
        .code(3)
        .get_output()
        .clone();
    for stream in [&out.stdout, &out.stderr, &err.stderr] {
        let text = String::from_utf8_lossy(stream);
        for phi in ["Testpatient", "TESTPATIENT", "Alex", "TST0000001", "1970"] {
            assert!(!text.contains(phi), "{phi:?} in output: {text}");
        }
    }
}

/// Report inputs as command-line arguments.
fn report_args(cmd: &mut Command, snap: &Path, lab: &Path, rules: &Path) {
    cmd.arg("--snapshot")
        .arg(snap)
        .arg("--request")
        .arg(request())
        .arg("--lab")
        .arg(lab)
        .arg("--rules")
        .arg(rules)
        .arg("--labels")
        .arg(labels());
}

/// Verifies: SRS-AUD-001, SRS-AUD-002, SRS-AUD-003, SRS-AUD-007, SRS-CLI-001
#[test]
#[allow(clippy::unwrap_used, reason = "test")]
#[expect(clippy::too_many_lines, reason = "one scenario")]
fn authorise_as_the_signed_in_account_then_amend_and_verify() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // Approved rules whose max_age allows the fixture's 2026 cut-off to be issued today.
    let rules_path = d.join("rules.toml");
    fs::write(
        &rules_path,
        fs::read_to_string(rules())
            .unwrap()
            .replace("version = \"2026.1-draft\"", "version = \"2026.1\"")
            .replace(
                "approved_by = \"\"",
                "approved_by = \"Test validation lead\"",
            )
            .replace("max_age_minutes = 60", "max_age_minutes = 4000000000"),
    )
    .unwrap();
    let account = batman::audit::identity::current_account().unwrap();
    let lab = d.join("lab.toml");
    fs::write(
        &lab,
        fs::read_to_string(fixture("config/lab.toml")).unwrap()
            + &format!(
                "\n[report]\nfonts = \"embedded\"\n\n[store]\npath = \"store\"\n\n[[staff]]\naccount = {account:?}\nname = \"Dr P One\"\nrole = \"Neuropathologist\"\nregistration = \"MED0000000001\"\nreport = true\nauthorise = true\n"
            ),
    )
    .unwrap();
    let review = d.join("review.toml");
    fs::write(&review, format!("reported_by = {account:?}\n")).unwrap();
    let out = d.join("snap_2h.json");
    bin()
        .arg("snapshot")
        .arg(sample())
        .args(["--at", "2h", "--rules"])
        .arg(&rules_path)
        .arg("--panel-bed")
        .arg(bed())
        .arg("-o")
        .arg(&out)
        .assert()
        .success();

    // Without a store, nothing is issued.
    let mut cmd = bin();
    cmd.arg("authorise");
    report_args(&mut cmd, &out, &lab, &rules_path);
    cmd.arg("--review")
        .arg(&review)
        .assert()
        .code(4)
        .stderr(predicate::str::contains("not a batman store"));
    bin()
        .args(["store-init", "--lab"])
        .arg(&lab)
        .assert()
        .success();

    // The reviewed draft.
    let mut cmd = bin();
    cmd.arg("review");
    report_args(&mut cmd, &out, &lab, &rules_path);
    cmd.arg("--review")
        .arg(&review)
        .arg("-o")
        .arg(d.join("reviewed.pdf"))
        .assert()
        .success();

    let copy = d.join("issued.pdf");
    let mut cmd = bin();
    cmd.arg("authorise");
    report_args(&mut cmd, &out, &lab, &rules_path);
    let year = jiff::Zoned::now()
        .with_time_zone(jiff::tz::TimeZone::get("Australia/Sydney").unwrap())
        .year();
    cmd.arg("--review")
        .arg(&review)
        .arg("-o")
        .arg(&copy)
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "TST-{year}-00001 v1 issued"
        )));
    let id = format!("TST-{year}-00001");

    let mut cmd = bin();
    cmd.args(["amend", "--report", &id, "--reason", "Comment added"]);
    report_args(&mut cmd, &out, &lab, &rules_path);
    cmd.arg("--review")
        .arg(&review)
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("{id} v2 issued")));

    let store = d.join("store");
    bin()
        .args(["verify", "--store"])
        .arg(&store)
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("{id} v1: ok, SUPERSEDED")))
        .stdout(predicate::str::contains(format!("{id} v2: ok, current")));
    bin()
        .args(["verify", "--store"])
        .arg(&store)
        .arg("--pdf")
        .arg(&copy)
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("{id} v1, SUPERSEDED")));
    bin()
        .args(["verify", "--store"])
        .arg(&store)
        .arg("--pdf")
        .arg(d.join("reviewed.pdf"))
        .assert()
        .code(4)
        .stderr(predicate::str::contains(
            "not a report issued from this store",
        ));
}
