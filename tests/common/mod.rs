// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the verification suites: synthetic ROBIN runs written to disk, a label map
//! of known classes, snapshots and drafts.

#![allow(dead_code, reason = "each test file uses a part")]
#![allow(clippy::unwrap_used, reason = "tests")]
#![allow(
    clippy::format_push_string,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::struct_excessive_bools,
    clippy::trivially_copy_pass_by_ref,
    reason = "verification test code: short names follow the requirement text"
)]

use std::fs;
use std::path::{Path, PathBuf};

use batman::decide::{ProposedResult, decide};
use batman::ingest::robin::{RobinSample, panel};
use batman::model::ClassifierId;
use batman::model::labels::LabelMap;
use batman::model::rules::Rules;
use batman::model::snapshot::Snapshot;
use batman::render::{Draft, DraftRequest, draft};
use batman::report::status::ReportKind;
use batman::snapshot::freeze;
use jiff::Timestamp;

pub(crate) fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

/// Start of sequencing of the fixture run (`master.csv` of TEST001).
pub(crate) const T0: &str = "2026-11-03T12:31:02Z";

/// T0 plus `minutes`, in epoch milliseconds (rounded to the millisecond).
pub(crate) fn ms(minutes: f64) -> i64 {
    let t0: Timestamp = T0.parse().unwrap();
    #[expect(clippy::cast_possible_truncation, reason = "test times")]
    let off = (minutes * 60_000.0).round() as i64;
    t0.as_millisecond() + off
}

/// A class of the test label map: raw label, CNS5 family, CNS5 type. `XYZ` is unmapped.
pub(crate) const GBM: (&str, &str, &str) = (
    "GBM",
    "Adult-type diffuse glioma",
    "Glioblastoma, IDH-wildtype",
);
pub(crate) const AST: (&str, &str, &str) = (
    "AST",
    "Adult-type diffuse glioma",
    "Astrocytoma, IDH-mutant",
);
pub(crate) const MB: (&str, &str, &str) = ("MB", "Embryonal tumour", "Medulloblastoma");
pub(crate) const XYZ: (&str, &str, &str) = ("XYZ", "", "");

/// Raw labels written to every synthetic score file.
pub(crate) const RAW: [&str; 4] = ["AST", "GBM", "MB", "XYZ"];

/// The test label map, written into `dir`: the same raw labels for every classifier, `XYZ`
/// unmapped, display name = type.
pub(crate) fn labels_file(dir: &Path) -> PathBuf {
    let mut csv = String::from("classifier,raw_label,cns5_family,cns5_type,display_name\n");
    for id in ClassifierId::ALL {
        for (raw, family, t) in [GBM, AST, MB] {
            csv.push_str(&format!("{},{raw},{family},\"{t}\",\"{t}\"\n", id.key()));
        }
    }
    let path = dir.join("labels.csv");
    fs::write(&path, csv).unwrap();
    path
}

/// One update of a synthetic classifier: minutes after T0, the leading raw label, its score on
/// the 0–1 scale, and the CpG count (ignored for the random forest).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Update {
    pub(crate) minute: f64,
    pub(crate) lead: &'static str,
    pub(crate) score: f64,
    pub(crate) probes: u64,
}

/// A score file for `id`: the leading class gets `score`, the others share the rest equally.
pub(crate) fn score_file(id: ClassifierId, updates: &[Update]) -> String {
    let rf = id == ClassifierId::RandomForest;
    let mut s = format!(
        "timestamp,{}{}\n",
        RAW.join(","),
        if rf { "" } else { ",number_probes" }
    );
    #[expect(clippy::cast_precision_loss, reason = "four classes")]
    let others = (RAW.len() - 1) as f64;
    for u in updates {
        // `A=B` leads with two classes on the same score (a tie).
        let leads: Vec<&str> = u.lead.split('=').collect();
        #[expect(clippy::cast_precision_loss, reason = "four classes")]
        let n = leads.len() as f64;
        let rest = ((1.0 - u.score * n) / (others + 1.0 - n)).max(0.0);
        let scale = if rf { 100.0 } else { 1.0 };
        let cells: Vec<String> = RAW
            .iter()
            .map(|r| {
                let v = if leads.contains(r) { u.score } else { rest };
                format!("{:.4}", v * scale)
            })
            .collect();
        s.push_str(&format!("{},{}", ms(u.minute), cells.join(",")));
        if !rf {
            s.push_str(&format!(",{}", u.probes));
        }
        s.push('\n');
    }
    s
}

/// The file name ROBIN gives `id`'s scores.
pub(crate) fn file_name(id: ClassifierId) -> &'static str {
    id.score_file()
}

/// A synthetic run TEST001 in `dir`: the fixture's master.csv and one score file per entry.
pub(crate) fn write_run(dir: &Path, runs: &[(ClassifierId, Vec<Update>)]) -> PathBuf {
    let s = dir.join("TEST001");
    fs::create_dir_all(&s).unwrap();
    fs::copy(fixture("robin/TEST001/master.csv"), s.join("master.csv")).unwrap();
    for (id, updates) in runs {
        fs::write(s.join(file_name(*id)), score_file(*id, updates)).unwrap();
    }
    s
}

/// Freezes `sample` at `at` under `rules`.
pub(crate) fn freeze_at(sample: &Path, rules: &Path, at: &str) -> Snapshot {
    let rules = Rules::load(rules).unwrap();
    let sample = RobinSample::load(sample).unwrap();
    let check = panel::check(
        &sample.run,
        &rules.value,
        &fixture("robin/resources/rCNS2_panel_name_uniq.bed"),
    )
    .unwrap();
    freeze::build(&freeze::Request {
        sample: &sample,
        rules: &rules,
        panel: &check,
        timepoint: at.parse().unwrap(),
        t0: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap()
}

/// Freezes and writes a snapshot; returns its path.
pub(crate) fn snapshot_file(dir: &Path, sample: &Path, rules: &Path, at: &str) -> PathBuf {
    let snap = freeze_at(sample, rules, at);
    let path = dir.join(format!("snap_{at}.json"));
    if !path.exists() {
        freeze::write(&snap, &path).unwrap();
    }
    path
}

/// The decision on `snapshot`.
pub(crate) fn decide_on(snapshot: &Snapshot, rules: &Path, labels: &Path) -> ProposedResult {
    let rules = Rules::load(rules).unwrap();
    let labels = LabelMap::load(labels).unwrap();
    decide(snapshot, &rules, &labels).unwrap()
}

/// A provisional draft of `snapshot` with the fixture request and laboratory.
pub(crate) fn draft_of(snapshot: &Path, rules: &Path, labels: &Path) -> Draft {
    draft(&DraftRequest {
        snapshot,
        request: &fixture("config/request.json"),
        lab: &fixture("config/lab.toml"),
        rules,
        labels,
        history: &[],
        kind: ReportKind::Provisional,
        review: None,
        now: "2026-11-19T00:00:00Z".parse().unwrap(),
    })
    .unwrap()
}

/// Whitespace collapsed to single spaces.
pub(crate) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
