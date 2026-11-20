# SPDX-License-Identifier: AGPL-3.0-or-later
"""Suites: several cases, one cohort for batman validate."""

from __future__ import annotations

import csv
import json
import shutil
from pathlib import Path

import pytest

from robin_runner.cli import main
from robin_runner.errors import RunnerError
from robin_runner.suite import load

from support import FAKE_EXPORT, FAKE_ROBIN


def _suite(tmp_path: Path, python: list[str], cases: str) -> Path:
    path = tmp_path / "suite.toml"
    path.write_text(
        f"""
[robin]
command = "{" ".join(python)} {FAKE_ROBIN}"
extra = ["--no-use-ray"]

[replay]
speed = 4200
warmup_s = 0.2
quiet_minutes = 0.01
settle_hours = 0.01
export = "{FAKE_EXPORT}"
python = "{" ".join(python)}"
{cases}
"""
    )
    return path


def test_a_suite_runs_each_case_and_collects_the_cohort(
    run_dir: Path, tmp_path: Path, python: list[str]
) -> None:
    shutil.copytree(run_dir, tmp_path / "run2")
    suite = _suite(
        tmp_path,
        python,
        """
[[case]]
run_id = "SYS-001"
run_dir = "run"
family = "Glioblastoma, IDH-wildtype"
mgmt = "methylated"

[[case]]
run_id = "SYS-002"
run_dir = "run2"
family = "Medulloblastoma"
type = "Medulloblastoma, SHH-activated and TP53-wildtype"

[[case]]
run_id = "SYS-003"
run_dir = "missing"
family = "Ependymoma"
""",
    )
    out = tmp_path / "out"
    assert main(["suite", str(suite), str(out)]) == 1
    with (out / "cohort.csv").open() as f:
        rows = list(csv.DictReader(f))
    assert [(r["run_id"], r["sample_dir"], r["mgmt"]) for r in rows] == [
        ("SYS-001", "SYS-001/robin/SYS-001", "methylated"),
        ("SYS-002", "SYS-002/robin/SYS-002", ""),
    ]
    assert rows[1]["type"] == "Medulloblastoma, SHH-activated and TP53-wildtype"
    for r in rows:
        assert (out / r["sample_dir"] / "batman_export.json").is_file()
    record = json.loads((out / "suite.json").read_text())
    assert [c["status"] for c in record["cases"]] == ["ok", "ok", "failed"]
    assert "not a directory" in record["cases"][2]["error"]


@pytest.mark.parametrize(
    ("cases", "message"),
    [
        ("", "no \\[\\[case\\]\\]"),
        ('[[case]]\nrun_id = "a/b"\nrun_dir = "r"\nfamily = "F"', "run_id"),
        ('[[case]]\nrun_id = "A"\nfamily = "F"', "missing run_dir"),
        (
            '[[case]]\nrun_id = "A"\nrun_dir = "r"\nfamily = "F"\n'
            '[[case]]\nrun_id = "A"\nrun_dir = "r"\nfamily = "F"',
            "appears twice",
        ),
        ('[[case]]\nrun_id = "A"\nrun_dir = "r"\nfamily = "F"\nmgmt = "maybe"', "mgmt"),
        ('surprise = 1\n[[case]]\nrun_id = "A"\nrun_dir = "r"\nfamily = "F"', "unknown key"),
    ],
)
def test_suite_files_are_checked(
    tmp_path: Path, python: list[str], cases: str, message: str
) -> None:
    with pytest.raises(RunnerError, match=message):
        load(_suite(tmp_path, python, cases))


def test_the_shipped_suites_parse() -> None:
    for path in sorted((Path(__file__).parents[1] / "suites").glob("*.toml")):
        assert len(load(path).cases) >= 1, path
    assert len(load(Path(__file__).parents[1] / "suite.example.toml").cases) == 2
