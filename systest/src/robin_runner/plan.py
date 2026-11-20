# SPDX-License-Identifier: AGPL-3.0-or-later
"""The replay plan: when each BAM chunk of a finished run first existed.

A chunk is due when its last read ended (`st` + `du`), measured from the sequencing start in the
read group `DT`. If any chunk has no read times, every chunk falls back to its file modification
time relative to the earliest one, and the plan says so: copied run folders often lose their
modification times, so that fallback is only as good as the copy.
"""

from __future__ import annotations

import datetime as dt
import json
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Literal

from robin_runner.bam import BamTiming, format_time, parse_time, read_timing
from robin_runner.errors import RunnerError

SCHEMA = "robin-runner.plan/1"

Source = Literal["reads", "mtime"]


@dataclass(frozen=True)
class Chunk:
    """One BAM file of the run."""

    #: Path relative to the run folder, with `/` separators.
    path: str
    #: Seconds after the sequencing start at which the chunk is due.
    offset_s: float
    reads: int
    size: int


@dataclass(frozen=True)
class Plan:
    """The chunks of a run in the order they are due."""

    run_dir: str
    #: Sequencing start of the original run.
    run_start: str
    #: Sample IDs found in the read groups.
    sample_ids: list[str]
    #: Where the offsets come from.
    timing: Source
    chunks: list[Chunk]
    #: Chunks left out by `max_hours` or `pass_only`.
    skipped: int = 0
    notes: list[str] = field(default_factory=list)
    schema: str = SCHEMA

    @property
    def duration_s(self) -> float:
        """Offset of the last chunk."""
        return self.chunks[-1].offset_s if self.chunks else 0.0

    def start(self) -> dt.datetime:
        """The original sequencing start."""
        return parse_time(self.run_start, where="plan run_start")

    def to_json(self) -> str:
        """The plan as JSON."""
        return json.dumps(asdict(self), indent=2) + "\n"

    @classmethod
    def from_json(cls, text: str, *, where: str) -> Plan:
        """Reads a plan written by `to_json`."""
        try:
            data: dict[str, Any] = json.loads(text)
            if data.get("schema") != SCHEMA:
                raise RunnerError(f"{where}: not a {SCHEMA} plan")
            chunks = [Chunk(**c) for c in data.pop("chunks")]
            return cls(chunks=chunks, **data)
        except (json.JSONDecodeError, TypeError, KeyError) as e:
            raise RunnerError(f"{where}: not a valid plan ({e})") from e


def _is_fail(rel: Path) -> bool:
    return any(part in {"fail", "bam_fail"} for part in rel.parts[:-1])


def scan(
    run_dir: Path,
    *,
    pass_only: bool = False,
    max_hours: float | None = None,
    run_start: dt.datetime | None = None,
) -> Plan:
    """Plans the replay of the `*.bam` files under `run_dir`.

    `run_start` overrides the read group `DT` (needed when the BAMs have none).
    """
    if not run_dir.is_dir():
        raise RunnerError(f"{run_dir}: not a directory")
    files = sorted(p for p in run_dir.rglob("*.bam") if p.is_file())
    skipped = 0
    if pass_only:
        kept = [p for p in files if not _is_fail(p.relative_to(run_dir))]
        skipped += len(files) - len(kept)
        files = kept
    if not files:
        raise RunnerError(f"{run_dir}: no BAM files")
    timings = [read_timing(p) for p in files]
    starts = [t.run_start for t in timings if t.run_start is not None]
    if run_start is None:
        if not starts:
            raise RunnerError(
                f"{run_dir}: no @RG DT in any BAM; give the run start with --run-start"
            )
        run_start = min(starts)
    notes: list[str] = []
    timing: Source = "reads"
    if all(t.last_read_end is not None for t in timings):
        offsets = [_offset(t, run_start) for t in timings]
    else:
        timing = "mtime"
        mtimes = [t.path.stat().st_mtime for t in timings]
        first = min(mtimes)
        offsets = [m - first for m in mtimes]
        notes.append(
            "some BAMs have no read start times (st); offsets are file modification times "
            "relative to the earliest file"
        )
    late = [o for o in offsets if o < 0]
    if late:
        notes.append(f"{len(late)} chunk(s) end before the run start; replayed at the start")
    chunks = [
        Chunk(
            path=t.path.relative_to(run_dir).as_posix(),
            offset_s=round(max(o, 0.0), 3),
            reads=t.reads,
            size=t.path.stat().st_size,
        )
        for t, o in zip(timings, offsets, strict=True)
    ]
    chunks.sort(key=lambda c: (c.offset_s, c.path))
    if max_hours is not None:
        limit = max_hours * 3600.0
        kept_chunks = [c for c in chunks if c.offset_s <= limit]
        skipped += len(chunks) - len(kept_chunks)
        chunks = kept_chunks
        if not chunks:
            raise RunnerError(f"{run_dir}: no chunk is due within {max_hours} h")
    return Plan(
        run_dir=str(run_dir),
        run_start=format_time(run_start),
        sample_ids=sorted({t.sample_id for t in timings if t.sample_id}),
        timing=timing,
        chunks=chunks,
        skipped=skipped,
        notes=notes,
    )


def _offset(t: BamTiming, run_start: dt.datetime) -> float:
    assert t.last_read_end is not None
    return (t.last_read_end - run_start).total_seconds()
