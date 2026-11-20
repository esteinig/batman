# SPDX-License-Identifier: AGPL-3.0-or-later
"""The verification report: automatic verdicts from the suite records and batman's runs.csv."""

from __future__ import annotations

import csv
import json
import shutil
from pathlib import Path

import pytest

from robin_runner.cli import main
from robin_runner.errors import RunnerError
from robin_runner.verification import FAIL, NOT_EVALUABLE, PASS, build

from support import FAKE_EXPORT, FAKE_ROBIN

IDS = ("SYS-001", "SYS-001-R2", "SYS-001-T15")
FAMILY = "Adult-type diffuse glioma"
RUNS_HEAD = [
    "run_id",
    "sample_id",
    "timepoint",
    "known_family",
    "known_type",
    "state",
    "called_family",
    "called_type",
    "supporting",
    "outcome",
    "mgmt_reference",
    "mgmt_status",
    "snapshot_id",
    "excluded",
]


@pytest.fixture
def results(run_dir: Path, tmp_path: Path, python: list[str]) -> Path:
    """A suite of three finished cases of the same run: a pair of replicates and a short one."""
    cases = ""
    for i in IDS:
        shutil.copytree(run_dir, tmp_path / i)
        cases += f'[[case]]\nrun_id = "{i}"\nrun_dir = "{i}"\nfamily = "{FAMILY}"\n'
    suite = tmp_path / "suite.toml"
    suite.write_text(
        f"""
[robin]
command = "{" ".join(python)} {FAKE_ROBIN}"
extra = ["--no-use-ray"]

[replay]
speed = 4200
warmup_s = 0.2
quiet_minutes = 0.01
settle_hours = 0.01
profile_interval_s = 0.2
export = "{FAKE_EXPORT}"
python = "{" ".join(python)}"
{cases}
"""
    )
    out = tmp_path / "out"
    assert main(["suite", str(suite), str(out)]) == 0
    return out


def _validation(tmp_path: Path, calls: dict[str, list[tuple[str, str]]]) -> Path:
    """A `batman validate` folder whose runs.csv has the given (outcome, family) per time point."""
    folder = tmp_path / "validation"
    folder.mkdir()
    with (folder / "runs.csv").open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(RUNS_HEAD)
        for run_id, points in calls.items():
            for tp, (outcome, family) in zip(("30m", "1h", "2h"), points, strict=True):
                row = dict.fromkeys(RUNS_HEAD, "")
                row.update(
                    run_id=run_id,
                    sample_id=run_id,
                    timepoint=tp,
                    known_family=FAMILY,
                    called_family=family,
                    outcome=outcome,
                    snapshot_id=f"SNP-{run_id}-{tp}",
                )
                w.writerow(row.values())
    return folder


GOOD = [("insufficient data", ""), ("correct", FAMILY), ("correct", FAMILY)]


def test_a_clean_execution_passes_every_automatic_case(results: Path, tmp_path: Path) -> None:
    validation = _validation(tmp_path, dict.fromkeys(IDS, GOOD))
    joined = tmp_path / "cohort-A.csv"
    assert main(["cohort", str(results), "-o", str(joined)]) == 0
    with joined.open() as f:
        rows = list(csv.DictReader(f))
    assert [r["sample_dir"] for r in rows] == [f"out/{i}/robin/{i}" for i in IDS]

    report = tmp_path / "verification-A"
    code = main(
        [
            "report",
            str(results),
            "--validation",
            str(validation),
            "--exporter",
            str(FAKE_EXPORT),
            "--max-other-load",
            "64",
            "-o",
            str(report),
        ]
    )
    v = json.loads((report / "verification.json").read_text())
    assert code == 0, v
    assert v["schema"] == "robin-runner.verification/1"
    for run in v["runs"]:
        assert {c: x["verdict"] for c, x in run["verdicts"].items()} == dict.fromkeys(
            ("SVT-01", "SVT-02", "SVT-03", "SVT-07", "SVT-09", "SVT-10"), PASS
        ), run
        assert run["run_time_matches"] is True
        assert run["score_files"] == 4
    assert v["cohort"]["SVT-06"]["SYS-001 / SYS-001-R2"]["verdict"] == PASS
    assert list(v["cohort"]["SVT-11"]) == ["SYS-001-T15"]
    assert v["consistency"]["verdict"] == PASS
    assert v["outcomes"]["2h"]["correct"] == 3
    assert v["automatic"] == PASS
    assert v["overall"] == "incomplete"  # the manual steps are open
    md = (report / "verification.md").read_text()
    for heading in ("## 1. Summary", "## 3. Cases by run", "## 5. Manual steps", "## Sign-off"):
        assert heading in md
    assert "| SYS-001-R2 | insufficient data | Adult-type diffuse glioma |" in md


def test_wrong_calls_disagreeing_replicates_and_exclusions_fail(
    results: Path, tmp_path: Path
) -> None:
    validation = _validation(
        tmp_path,
        {
            "SYS-001": GOOD,
            "SYS-001-R2": [("no call", ""), ("correct", FAMILY), ("WRONG", "Meningioma")],
        },
    )
    with (validation / "runs.csv").open("a", newline="") as f:
        row = dict.fromkeys(RUNS_HEAD, "")
        row.update(run_id="SYS-001-T15", outcome="excluded", excluded="panel BED differs")
        csv.writer(f, lineterminator="\n").writerow(row.values())
    v = build([results], validation=validation)
    c = v.cohort
    assert c["SVT-05"]["SYS-001-R2"].verdict == FAIL
    assert "2h: WRONG, called Meningioma" in c["SVT-05"]["SYS-001-R2"].reasons
    assert c["SVT-06"]["SYS-001 / SYS-001-R2"].verdict == FAIL
    assert c["SVT-04"]["SYS-001-T15"].verdict == FAIL
    assert c["SVT-05"]["SYS-001-T15"].verdict == NOT_EVALUABLE
    assert v.automatic == FAIL
    assert v.overall == FAIL


def test_changed_inputs_another_exporter_and_a_wrong_t0_are_caught(
    results: Path, tmp_path: Path
) -> None:
    sample = results / "SYS-001" / "robin" / "SYS-001"
    master = sample / "master.csv"
    master.write_text("run_time,analysis_panel\n['2020-01-01T00:00:00+00:00'],['rCNS2']\n")
    (sample / "random_forest_scores.csv").unlink()
    other = tmp_path / "other_export.py"
    other.write_text("# another exporter\n")
    v = build([results], exporter=other)
    run = v.runs[0]
    assert run.verdicts["SVT-03"].verdict == FAIL
    reasons = " ".join(run.verdicts["SVT-03"].reasons)
    assert "is not T0" in reasons
    assert "no random_forest_scores.csv" in reasons
    nine = " ".join(run.verdicts["SVT-09"].reasons)
    assert "written by another exporter" in nine
    assert "source master.csv changed since the export" in nine
    assert v.validation is None
    assert v.automatic == FAIL


def test_a_case_that_never_ran_fails_and_a_slow_replay_is_caught(
    results: Path, tmp_path: Path
) -> None:
    record = json.loads((results / "suite.json").read_text())
    record["cases"].append({"run_id": "SYS-404", "status": "failed", "error": "not a directory"})
    (results / "suite.json").write_text(json.dumps(record))
    runner = results / "SYS-001" / "runner.json"
    data = json.loads(runner.read_text())
    data["max_lag_s"] = 75.0
    runner.write_text(json.dumps(data))
    v = build([results])
    lagged = next(r for r in v.runs if r.run_id == "SYS-001")
    assert lagged.verdicts["SVT-02"].reasons == ["largest lag 75.0 s > 60 s"]
    missing = next(r for r in v.runs if r.run_id == "SYS-404")
    assert missing.verdicts["SVT-03"].reasons == ["not a directory"]
    assert missing.verdicts["SVT-10"].verdict == NOT_EVALUABLE


def test_the_report_refuses_unknown_folders_and_keeps_old_reports(
    results: Path, tmp_path: Path
) -> None:
    with pytest.raises(RunnerError, match="neither a suite folder"):
        build([tmp_path / "nowhere"])
    out = tmp_path / "report"
    out.mkdir()
    (out / "verification.md").write_text("signed\n")
    assert main(["report", str(results), "-o", str(out)]) == 1
    assert (out / "verification.md").read_text() == "signed\n"
    joined = tmp_path / "joined.csv"
    joined.write_text("kept\n")
    assert main(["cohort", str(results), "-o", str(joined)]) == 1
    assert joined.read_text() == "kept\n"
