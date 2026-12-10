// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ROBIN exporter (`tools/robin_export.py`) on synthetic ROBIN copy number and fusion files.
//!
//! Needs Python 3 with `NumPy` and pandas (`BATMAN_PYTHON` names the interpreter; `python3` by
//! default). Set `BATMAN_SKIP_PYTHON=1` to skip on a machine without them; CI does not.
//! `BATMAN_UPDATE_GOLDEN=1` rewrites `tests/fixtures/robin/TEST001/batman_export.json` after
//! the exporter changed.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(rel: &str) -> PathBuf {
    root().join("tests/fixtures").join(rel)
}

/// The interpreter, or `None` when the test is to be skipped.
fn python() -> Option<String> {
    let py = std::env::var("BATMAN_PYTHON")
        .unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.to_owned());
    let ok = Command::new(&py)
        .args(["-I", "-c", "import numpy, pandas"])
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        return Some(py);
    }
    assert!(
        std::env::var_os("BATMAN_SKIP_PYTHON").is_some(),
        "{py} with numpy and pandas is needed for the exporter tests; set BATMAN_PYTHON, or BATMAN_SKIP_PYTHON=1 to skip"
    );
    eprintln!("skipped: {py} with numpy and pandas not available (BATMAN_SKIP_PYTHON)");
    None
}

/// `<tmp>/robin/{TEST001,resources,models}` laid out like the fixtures, with synthetic ROBIN
/// copy number and fusion files written 4 h 35 min after T0.
fn layout(py: &str, tmp: &Path) -> PathBuf {
    let robin = tmp.join("robin");
    for d in ["TEST001", "resources", "models"] {
        fs::create_dir_all(robin.join(d)).unwrap();
    }
    for f in [
        "resources/cytoBand_arms.txt",
        "resources/cenSatRegions.bed",
        "resources/assets.json",
        "models/test_model.bin",
    ] {
        fs::copy(fixture(&format!("robin/{f}")), robin.join(f)).unwrap();
    }
    let status = Command::new(py)
        .arg("-I")
        .arg(fixture("robin/make_molecular.py"))
        .arg(robin.join("TEST001"))
        .arg("--cytobands")
        .arg(robin.join("resources/cytoBand_arms.txt"))
        .args(["--mtime", "1793726762"])
        .status()
        .unwrap();
    assert!(status.success());
    robin
}

/// Runs the exporter in `robin` as the fixture was made: relative paths, the stand-in ROBIN
/// package on the path, a fixed export time.
fn export(py: &str, robin: &Path, out: &str, extra: &[&str]) -> std::process::Output {
    Command::new(py)
        .current_dir(robin)
        .env("PYTHONPATH", fixture("robin/fakepkg"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg("-s")
        .arg(root().join("tools/robin_export.py"))
        .args([
            "TEST001",
            "--out",
            out,
            "--cytobands",
            "resources/cytoBand_arms.txt",
            "--centromeres",
            "resources/cenSatRegions.bed",
            "--assets-json",
            "resources/assets.json",
            "--models-dir",
            "models",
            "--now",
            "2026-11-03T17:10:00Z",
        ])
        .args(extra)
        .output()
        .unwrap()
}

/// The parts of an export that do not depend on the `NumPy` and pandas versions (which change
/// the bytes, and so the hashes, of the pickles).
fn portable(v: &Value) -> Value {
    let mut v = v.clone();
    v["python"] = Value::Null;
    for s in v["sources"].as_array_mut().unwrap() {
        s["sha256"] = Value::Null;
        s["size"] = Value::Null;
        if s["name"] == "cytoBand_arms.txt"
            || s["name"] == "cenSatRegions.bed"
            || s["name"] == "assets.json"
        {
            s["modified"] = Value::Null;
        }
    }
    v
}

/// Verifies: SRS-EXP-002, SRS-EXP-001
#[test]
fn the_exporter_writes_robin_results_as_batman_reads_them() {
    let Some(py) = python() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let robin = layout(&py, tmp.path());
    let out = export(&py, &robin, "TEST001/batman_export.json", &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = robin.join("TEST001/batman_export.json");
    let got: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    // The export is the one batman's own exporter writes, and batman reads it.
    assert_eq!(
        got["exporter_sha256"],
        batman::ingest::robin::export::exporter_sha256()
    );
    let loaded = batman::ingest::robin::export::load(&path, "TEST001").unwrap();
    let e = &loaded.export;
    assert_eq!(e.robin.version.as_deref(), Some("0.6.0"));
    assert_eq!(e.robin.assets.assets[0].status, "ok");
    let cnv = e.cnv.as_ref().unwrap();
    assert_eq!(cnv.bin_width, 1_000_000);
    assert_eq!(cnv.sex_estimate, "XY");
    assert_eq!(cnv.arms.len(), 48);
    assert_eq!(cnv.chromosomes["chr7"].len(), 160);
    // Unmappable short arms come through as null, not NaN.
    assert!(cnv.chromosomes["chr13"][0].is_none());
    let f = e.fusions.as_ref().unwrap();
    assert_eq!(f.method, "read-grouping");
    let panel = f.panel.as_ref().unwrap();
    assert_eq!(
        (
            panel[0].gene1.as_str(),
            panel[0].gene2.as_str(),
            panel[0].reads
        ),
        ("FGFR3", "TACC3", 7)
    );
    assert_eq!(panel[1].reads, 2);

    // The checked-in fixture is what this exporter writes.
    let golden = fixture("robin/TEST001/batman_export.json");
    if std::env::var_os("BATMAN_UPDATE_GOLDEN").is_some() {
        fs::write(&golden, fs::read(&path).unwrap()).unwrap();
    }
    let want: Value = serde_json::from_slice(&fs::read(&golden).unwrap()).unwrap();
    assert_eq!(
        portable(&got),
        portable(&want),
        "the exporter's output differs from {}; rerun with BATMAN_UPDATE_GOLDEN=1 after review",
        golden.display()
    );

    // It never overwrites an export.
    let again = export(&py, &robin, "TEST001/batman_export.json", &[]);
    assert_eq!(again.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&again.stderr).contains("never overwrites"));

    // Without hashing the models the export says so, and batman will not issue from it.
    let unhashed = export(&py, &robin, "unhashed.json", &["--no-asset-hashes"]);
    assert!(unhashed.status.success());
    let u: Value = serde_json::from_slice(&fs::read(robin.join("unhashed.json")).unwrap()).unwrap();
    assert_eq!(u["robin"]["assets"]["checked"], false);
    assert_eq!(u["robin"]["assets"]["assets"][0]["status"], "not_checked");

    // `batman exporter` writes the same script.
    let script = tmp.path().join("robin_export.py");
    let status = Command::new(env!("CARGO_BIN_EXE_batman"))
        .args(["-q", "exporter", "-o"])
        .arg(&script)
        .output()
        .unwrap();
    assert!(status.status.success());
    assert_eq!(
        fs::read(&script).unwrap(),
        fs::read(root().join("tools/robin_export.py")).unwrap()
    );
}
