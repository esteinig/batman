# SPDX-License-Identifier: AGPL-3.0-or-later
"""Planning: timing each chunk from its reads."""

from __future__ import annotations

import datetime as dt
import os
from pathlib import Path

import pytest

from robin_runner.bam import read_timing, write_retimed
from robin_runner.errors import RunnerError
from robin_runner.plan import Plan, scan

from support import T0, WriteBam


def test_timing_reads_the_read_group_and_the_last_read_end(
    make_bam: WriteBam, tmp_path: Path
) -> None:
    bam = make_bam(tmp_path / "a.bam", read_starts_min=[5, 2], duration_s=60)
    t = read_timing(bam)
    assert t.run_start == T0
    assert t.sample_id == "PATIENT_RUN"
    assert t.reads == 2
    assert t.last_read_end == T0 + dt.timedelta(minutes=6)


def test_sample_id_falls_back_to_the_run_id(make_bam: WriteBam, tmp_path: Path) -> None:
    assert (
        read_timing(make_bam(tmp_path / "a.bam", read_starts_min=[1], lb=None)).sample_id == "run1"
    )


def test_chunks_are_ordered_by_when_they_were_due(run_dir: Path) -> None:
    plan = scan(run_dir)
    assert plan.timing == "reads"
    assert [(c.path, c.offset_s) for c in plan.chunks] == [
        ("bam_pass/PAQ_pass_run1_1.bam", 600.0),
        ("bam_fail/PAQ_fail_run1_1.bam", 1200.0),
        ("bam_pass/PAQ_pass_run1_2.bam", 1800.0),
        ("bam_pass/PAQ_pass_run1_3.bam", 4200.0),
    ]
    assert plan.run_start == "2026-11-03T12:00:00.000+00:00"
    assert plan.sample_ids == ["PATIENT_RUN"]
    assert plan.duration_s == 4200.0


def test_pass_only_and_max_hours_leave_chunks_out(run_dir: Path) -> None:
    plan = scan(run_dir, pass_only=True, max_hours=0.5)
    assert [c.path for c in plan.chunks] == [
        "bam_pass/PAQ_pass_run1_1.bam",
        "bam_pass/PAQ_pass_run1_2.bam",
    ]
    assert plan.skipped == 2


def test_plan_survives_json(run_dir: Path) -> None:
    plan = scan(run_dir)
    assert Plan.from_json(plan.to_json(), where="x") == plan
    with pytest.raises(RunnerError, match=r"not a robin-runner\.plan/1 plan"):
        Plan.from_json('{"schema": "other"}', where="x")


def test_without_read_times_the_file_times_are_used(make_bam: WriteBam, tmp_path: Path) -> None:
    a = make_bam(tmp_path / "run" / "a.bam", read_starts_min=[1], with_st=False)
    b = make_bam(tmp_path / "run" / "b.bam", read_starts_min=[2], with_st=False)
    os.utime(a, (1_000_000, 1_000_000))
    os.utime(b, (1_000_090, 1_000_090))
    plan = scan(tmp_path / "run")
    assert plan.timing == "mtime"
    assert [c.offset_s for c in plan.chunks] == [0.0, 90.0]
    assert "modification times" in plan.notes[0]


def test_a_run_without_a_start_needs_one(make_bam: WriteBam, tmp_path: Path) -> None:
    make_bam(tmp_path / "run" / "a.bam", read_starts_min=[10], dt_tag=None)
    with pytest.raises(RunnerError, match="--run-start"):
        scan(tmp_path / "run")
    plan = scan(tmp_path / "run", run_start=T0)
    assert plan.chunks[0].offset_s == 630.0


def test_empty_or_missing_folders_are_refused(tmp_path: Path) -> None:
    with pytest.raises(RunnerError, match="not a directory"):
        scan(tmp_path / "nope")
    (tmp_path / "empty").mkdir()
    with pytest.raises(RunnerError, match="no BAM files"):
        scan(tmp_path / "empty")


def test_a_broken_bam_is_named(tmp_path: Path) -> None:
    (tmp_path / "run").mkdir()
    (tmp_path / "run" / "x.bam").write_bytes(b"not a bam")
    with pytest.raises(RunnerError, match=r"x\.bam"):
        scan(tmp_path / "run")


def test_retimed_copy_has_the_new_start_sample_and_read_times(
    make_bam: WriteBam, tmp_path: Path
) -> None:
    src = make_bam(tmp_path / "a.bam", read_starts_min=[10])
    new = dt.datetime(2026, 11, 20, 8, 0, tzinfo=dt.UTC)
    n = write_retimed(
        src,
        tmp_path / "b.bam",
        sample_id="SIM-001",
        run_start=new,
        retime=lambda t: new + (t - T0) / 2,
    )
    assert n == 1
    t = read_timing(tmp_path / "b.bam")
    assert (t.run_start, t.sample_id) == (new, "SIM-001")
    assert t.last_read_end == new + dt.timedelta(minutes=5, seconds=30)


def test_a_bam_without_read_groups_gets_one(make_bam: WriteBam, tmp_path: Path) -> None:
    src = make_bam(tmp_path / "a.bam", read_starts_min=[1], with_rg=False)
    write_retimed(src, tmp_path / "b.bam", sample_id="SIM-002", run_start=T0, retime=lambda t: t)
    t = read_timing(tmp_path / "b.bam")
    assert (t.run_start, t.sample_id) == (T0, "SIM-002")
