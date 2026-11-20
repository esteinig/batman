# SPDX-License-Identifier: AGPL-3.0-or-later
"""Real-time replay of a plan into a watch folder.

Replay starts now, which becomes the new sequencing start (T0). Each chunk is written when it is
due, `offset / speed` seconds after T0, retimed so that the run looks as if it started at T0:
read group `DT = T0`, `LB = sample ID`, and each read's `st` moved by the same amount (and
compressed by `speed`). A chunk is written next to its final name as `<name>.part` and then
renamed, so ROBIN never sees a half-written BAM. A coordinate-sorted chunk gets its `.bai`
index first, as MinKNOW writes it.
"""

from __future__ import annotations

import datetime as dt
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Protocol

from robin_runner.bam import format_time, index_if_sorted, write_retimed
from robin_runner.errors import RunnerError
from robin_runner.plan import Plan

#: Longest single sleep, so that a stop request is noticed promptly.
TICK_S = 1.0


class Clock(Protocol):
    """Wall and monotonic time, replaceable in tests."""

    def now(self) -> dt.datetime: ...

    def monotonic(self) -> float: ...

    def sleep(self, seconds: float) -> None: ...


class SystemClock:
    """The real clock."""

    def now(self) -> dt.datetime:
        return dt.datetime.now(dt.UTC)

    def monotonic(self) -> float:
        return time.monotonic()

    def sleep(self, seconds: float) -> None:
        time.sleep(seconds)


@dataclass(frozen=True)
class Placed:
    """One chunk as written to the watch folder."""

    path: str
    #: Seconds after T0 the chunk was due.
    due_s: float
    #: Seconds after T0 it was in place.
    placed_s: float
    reads: int


@dataclass
class ReplayResult:
    """What the replay did."""

    #: The new sequencing start, RFC 3339.
    t0: str
    speed: float
    sample_id: str
    placed: list[Placed] = field(default_factory=list)
    stopped: bool = False

    @property
    def max_lag_s(self) -> float:
        """Largest delay of a chunk behind its due time."""
        return max((p.placed_s - p.due_s for p in self.placed), default=0.0)


def check_watch_dir(watch_dir: Path) -> None:
    """Refuses a watch folder that already has files, so that two runs never mix."""
    if watch_dir.exists() and any(watch_dir.iterdir()):
        raise RunnerError(f"{watch_dir}: the watch folder must be new or empty")


def replay(
    plan: Plan,
    watch_dir: Path,
    *,
    sample_id: str,
    speed: float = 1.0,
    clock: Clock | None = None,
    stop: threading.Event | None = None,
    on_placed: Callable[[Placed], None] | None = None,
) -> ReplayResult:
    """Writes the plan's chunks into `watch_dir` as they fall due."""
    if speed <= 0:
        raise RunnerError("speed must be above 0")
    if not sample_id.strip():
        raise RunnerError("the sample ID must not be empty")
    clock = clock or SystemClock()
    check_watch_dir(watch_dir)
    watch_dir.mkdir(parents=True, exist_ok=True)
    run_dir = Path(plan.run_dir)
    original = plan.start()
    t0 = clock.now()
    m0 = clock.monotonic()

    def retime(t: dt.datetime) -> dt.datetime:
        return t0 + (t - original) / speed

    result = ReplayResult(t0=format_time(t0), speed=speed, sample_id=sample_id)
    for chunk in plan.chunks:
        due = chunk.offset_s / speed
        while (left := m0 + due - clock.monotonic()) > 0:
            if stop is not None and stop.is_set():
                result.stopped = True
                return result
            clock.sleep(min(left, TICK_S))
        if stop is not None and stop.is_set():
            result.stopped = True
            return result
        src = run_dir / chunk.path
        dest = watch_dir / chunk.path
        dest.parent.mkdir(parents=True, exist_ok=True)
        part = dest.with_name(dest.name + ".part")
        reads = write_retimed(src, part, sample_id=sample_id, run_start=t0, retime=retime)
        # Like MinKNOW: a sorted chunk arrives with its index, the index first.
        index = index_if_sorted(part)
        if index is not None:
            index.replace(dest.with_name(dest.name + ".bai"))
        part.replace(dest)
        placed = Placed(
            path=chunk.path,
            due_s=round(due, 3),
            placed_s=round(clock.monotonic() - m0, 3),
            reads=reads,
        )
        result.placed.append(placed)
        if on_placed is not None:
            on_placed(placed)
    return result
