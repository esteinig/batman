# SPDX-License-Identifier: AGPL-3.0-or-later
"""Replay: chunks placed when due, retimed to the new start."""

from __future__ import annotations

import datetime as dt
import threading
from pathlib import Path

import pytest

from robin_runner.bam import read_timing
from robin_runner.errors import RunnerError
from robin_runner.plan import scan
from robin_runner.replay import replay

NOW = dt.datetime(2026, 11, 20, 9, 0, tzinfo=dt.UTC)


class FakeClock:
    """Time moves only when the code sleeps."""

    def __init__(self) -> None:
        self.t = 0.0
        self.sleeps: list[float] = []

    def now(self) -> dt.datetime:
        return NOW + dt.timedelta(seconds=self.t)

    def monotonic(self) -> float:
        return self.t

    def sleep(self, seconds: float) -> None:
        self.sleeps.append(seconds)
        self.t += seconds


def test_chunks_are_placed_when_due_and_retimed(run_dir: Path, tmp_path: Path) -> None:
    clock = FakeClock()
    watch = tmp_path / "watch"
    result = replay(scan(run_dir), watch, sample_id="SIM-001", speed=2.0, clock=clock)
    assert result.t0 == "2026-11-20T09:00:00.000+00:00"
    assert [(p.path, p.due_s, p.placed_s) for p in result.placed] == [
        ("bam_pass/PAQ_pass_run1_1.bam", 300.0, 300.0),
        ("bam_fail/PAQ_fail_run1_1.bam", 600.0, 600.0),
        ("bam_pass/PAQ_pass_run1_2.bam", 900.0, 900.0),
        ("bam_pass/PAQ_pass_run1_3.bam", 2100.0, 2100.0),
    ]
    assert max(clock.sleeps) <= 1.0
    t = read_timing(watch / "bam_pass" / "PAQ_pass_run1_3.bam")
    assert (t.run_start, t.sample_id) == (NOW, "SIM-001")
    # The last read started 69.5 min into the run: 34.75 min at double speed, plus its 30 s.
    assert t.last_read_end == NOW + dt.timedelta(minutes=34.75, seconds=30)
    assert not list(watch.rglob("*.part"))
    assert result.max_lag_s == 0.0


def test_a_used_watch_folder_is_refused(run_dir: Path, tmp_path: Path) -> None:
    (tmp_path / "watch").mkdir()
    (tmp_path / "watch" / "old.bam").write_bytes(b"")
    with pytest.raises(RunnerError, match="new or empty"):
        replay(scan(run_dir), tmp_path / "watch", sample_id="S", clock=FakeClock())


def test_speed_and_sample_id_are_checked(run_dir: Path, tmp_path: Path) -> None:
    with pytest.raises(RunnerError, match="speed"):
        replay(scan(run_dir), tmp_path / "w", sample_id="S", speed=0, clock=FakeClock())
    with pytest.raises(RunnerError, match="sample ID"):
        replay(scan(run_dir), tmp_path / "w", sample_id=" ", clock=FakeClock())


def test_a_stop_request_ends_the_replay(run_dir: Path, tmp_path: Path) -> None:
    stop = threading.Event()
    clock = FakeClock()

    def placed(_: object) -> None:
        stop.set()

    result = replay(
        scan(run_dir), tmp_path / "w", sample_id="S", clock=clock, stop=stop, on_placed=placed
    )
    assert result.stopped
    assert len(result.placed) == 1
