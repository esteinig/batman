# SPDX-License-Identifier: AGPL-3.0-or-later
"""The resource profiler: ROBIN's process tree against the machine."""

from __future__ import annotations

import csv
import os
import signal
import subprocess
import time
from pathlib import Path

import pytest

from robin_runner.profile import Profiler, group_of

BUSY_TREE = """
import subprocess, sys, time
child = subprocess.Popen([sys.executable, "-c", "while True: pass"])  # same session
time.sleep(30)
"""


class _Proc:
    def __init__(self, pid: int, cmd: list[str], name: str) -> None:
        self.pid, self._cmd, self._name = pid, cmd, name

    def cmdline(self) -> list[str]:
        return self._cmd

    def name(self) -> str:
        return self._name


@pytest.mark.parametrize(
    ("pid", "cmd", "name", "group"),
    [
        (1, ["python", "-m", "robin"], "python", "robin (driver)"),
        (2, ["ray::TypeProcessor.process", ""], "ray::TypeProces", "ray::TypeProcessor.process"),
        (3, ["ray::IDLE"], "ray::IDLE", "ray (idle workers)"),
        (4, ["/env/lib/ray/core/src/ray/raylet/raylet", "--x"], "raylet", "ray (system)"),
        (5, ["/env/bin/python", "/env/lib/ray/dashboard/agent.py"], "python", "ray (system)"),
        (6, ["samtools", "index", "x.bam"], "samtools", "samtools"),
    ],
)
def test_processes_are_grouped_by_what_they_run(
    pid: int, cmd: list[str], name: str, group: str
) -> None:
    assert group_of(_Proc(pid, cmd, name), root=1) == group  # type: ignore[arg-type]


def test_the_tree_is_profiled_against_the_machine(tmp_path: Path, python: list[str]) -> None:
    tree = subprocess.Popen([*python, "-c", BUSY_TREE], start_new_session=True)
    try:
        profiler = Profiler(tree.pid, tmp_path, interval_s=0.2)
        profiler.start()
        time.sleep(1.5)
        profiler.phase = "settle"
        time.sleep(0.5)
        summary = profiler.stop()
    finally:
        os.killpg(tree.pid, signal.SIGKILL)
        tree.wait()
    assert summary.samples >= 5
    assert max(s.robin_processes for s in profiler.samples) >= 2
    assert summary.robin_cpu_peak > 0.5
    assert summary.robin_rss_peak_gib > 0
    assert summary.cpu_cores >= 1
    assert 0 < summary.robin_cpu_share <= 1.0 + 1e-9
    means = [float(g["cpu_mean"]) for g in summary.groups]
    assert means == sorted(means, reverse=True)
    assert "robin (driver)" in {g["group"] for g in summary.groups}
    with (tmp_path / "profile.csv").open() as f:
        rows = list(csv.DictReader(f))
    assert {r["phase"] for r in rows} == {"warmup", "settle"}
    assert all(float(r["other_cpu_cores"]) >= 0 for r in rows)
    with (tmp_path / "profile_groups.csv").open() as f:
        assert {"robin (driver)"} <= {r["group"] for r in csv.DictReader(f)}


def test_a_profiler_with_no_samples_summarises_to_zero(tmp_path: Path) -> None:
    summary = Profiler(2**22 + 12345, tmp_path, interval_s=60).stop()
    assert (summary.samples, summary.robin_cpu_mean, summary.groups) == (0, 0.0, [])
