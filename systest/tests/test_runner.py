# SPDX-License-Identifier: AGPL-3.0-or-later
"""A whole simulated run against the stand-in ROBIN."""

from __future__ import annotations

import csv
import json
import shlex
from pathlib import Path

import pytest

from robin_runner.cli import main
from robin_runner.errors import RunnerError
from robin_runner.plan import scan
from robin_runner.robin import RobinConfig
from robin_runner.runner import RunOptions, Truth, run

from support import FAKE_EXPORT, FAKE_ROBIN

#: The 70-minute fixture run in about a second.
FAST = 4200.0


def _robin(python: list[str]) -> RobinConfig:
    return RobinConfig(command=[*python, str(FAKE_ROBIN)], extra=["--no-use-ray"])


def _opts(out: Path, python: list[str], **kw: object) -> RunOptions:
    base: dict[str, object] = {
        "out_dir": out,
        "sample_id": "SIM-001",
        "speed": FAST,
        "warmup_s": 0.2,
        "quiet_s": 0.5,
        "settle_timeout_s": 30.0,
        "python": python,
        "profile_interval_s": 0.1,
    }
    base.update(kw)
    return RunOptions(**base)  # type: ignore[arg-type]


def test_a_run_replays_into_robin_and_writes_the_cohort_row(
    run_dir: Path, tmp_path: Path, python: list[str]
) -> None:
    out = tmp_path / "out"
    record = run(
        scan(run_dir, pass_only=True),
        _robin(python),
        _opts(
            out,
            python,
            export=FAKE_EXPORT,
            truth=Truth("Glioblastoma, IDH-wildtype", "", "methylated"),
            run_id="SYS-001",
        ),
    )
    assert record.status == "ok"
    assert record.robin_version == "robin, version 0.6.0-fake"
    assert record.robin_exit == 0
    assert record.sample_dirs == ["robin/SIM-001"]
    assert record.exports == ["robin/SIM-001/batman_export.json"]
    assert record.robin_command[-1] == "--no-use-ray"
    seen = (out / "robin" / "SIM-001" / "seen.csv").read_text().splitlines()
    assert [s.split(",")[0] for s in seen] == [
        "bam_pass/PAQ_pass_run1_1.bam",
        "bam_pass/PAQ_pass_run1_2.bam",
        "bam_pass/PAQ_pass_run1_3.bam",
    ]
    assert {s.split(",")[1] for s in seen} == {record.t0}
    assert {s.split(",")[2] for s in seen} == {"SIM-001"}
    with (out / "cohort.csv").open() as f:
        rows = list(csv.DictReader(f))
    assert rows == [
        {
            "run_id": "SYS-001",
            "sample_dir": "robin/SIM-001",
            "family": "Glioblastoma, IDH-wildtype",
            "type": "",
            "t0": "",
            "mgmt": "methylated",
        }
    ]
    saved = json.loads((out / "runner.json").read_text())
    assert saved["schema"] == "robin-runner.run/1"
    assert saved["status"] == "ok"
    assert len(saved["placed"]) == 3
    assert (out / "plan.json").is_file()
    profile = saved["profile"]
    assert profile["samples"] > 0
    assert profile["robin_rss_peak_gib"] > 0
    assert {g["group"] for g in profile["groups"]} >= {"robin (driver)"}
    assert (out / "profile.csv").read_text().startswith("t_s,phase,robin_cpu_cores")
    assert (out / "logs" / "robin.log").read_text().strip().endswith("stopped")


def test_robin_exiting_early_is_reported_with_its_log(
    run_dir: Path, tmp_path: Path, python: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("FAKE_ROBIN_EXIT", "2")
    out = tmp_path / "out"
    with pytest.raises(RunnerError, match=r"exited with code 2[\s\S]*Acknowledgment"):
        run(scan(run_dir), _robin(python), _opts(out, python))
    saved = json.loads((out / "runner.json").read_text())
    assert saved["status"] == "failed"
    assert "exited with code 2" in saved["error"]


def test_a_bad_sample_id_or_used_output_folder_is_refused(
    run_dir: Path, tmp_path: Path, python: list[str]
) -> None:
    with pytest.raises(RunnerError, match="sample ID"):
        run(scan(run_dir), _robin(python), _opts(tmp_path / "o", python, sample_id="a/b"))
    (tmp_path / "used").mkdir()
    (tmp_path / "used" / "x").write_text("")
    with pytest.raises(RunnerError, match="new or empty"):
        run(scan(run_dir), _robin(python), _opts(tmp_path / "used", python))


def test_truth_is_checked() -> None:
    with pytest.raises(RunnerError, match="mgmt"):
        Truth("Glioblastoma, IDH-wildtype", mgmt="partly")
    with pytest.raises(RunnerError, match="family"):
        Truth(" ")


def test_command_line_plans_and_runs(
    run_dir: Path, tmp_path: Path, python: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    assert main(["plan", str(run_dir), "--pass-only"]) == 0
    plan = json.loads(capsys.readouterr().out)
    assert len(plan["chunks"]) == 3
    plan_file = tmp_path / "plan.json"
    assert main(["plan", str(run_dir), "-o", str(plan_file)]) == 0
    robin = shlex.join([*python, str(FAKE_ROBIN)])
    code = main(
        [
            "run",
            str(plan_file),
            str(tmp_path / "out"),
            "--sample-id",
            "SIM-002",
            "--speed",
            str(FAST),
            "--robin",
            robin,
            "--warmup",
            "0.2",
            "--quiet-minutes",
            "0.01",
            "--family",
            "Medulloblastoma",
        ]
    )
    assert code == 0
    assert "SIM-002" in (tmp_path / "out" / "cohort.csv").read_text()
    assert (
        main(
            ["replay", str(run_dir), str(tmp_path / "w"), "--sample-id", "S", "--speed", str(FAST)]
        )
        == 0
    )
    assert main(["plan", str(tmp_path / "missing")]) == 1
    assert "not a directory" in capsys.readouterr().err
