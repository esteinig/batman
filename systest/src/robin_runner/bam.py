# SPDX-License-Identifier: AGPL-3.0-or-later
"""Reading the timing of a MinKNOW BAM chunk, and writing a retimed copy for the replay.

ROBIN takes the sample ID from the first read group's `LB` (or the run ID in `DS`) and the
sequencing start from its `DT`; batman takes T0 from that start. MinKNOW also writes each read's
start time (`st`, ISO 8601) and duration in seconds (`du`), from which the time a chunk could
first have existed is known.
"""

from __future__ import annotations

import datetime as dt
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import pysam
from pysam.utils import SamtoolsError

from robin_runner.errors import RunnerError

#: Read group added when a BAM has none, so that ROBIN can still assign the sample.
FALLBACK_RG = "robin-runner"


def parse_time(text: str, *, where: str) -> dt.datetime:
    """Parses an ISO 8601 time with a UTC offset (`Z` allowed)."""
    try:
        t = dt.datetime.fromisoformat(text.strip())
    except ValueError as e:
        raise RunnerError(f"{where}: {text!r} is not an ISO 8601 time") from e
    if t.tzinfo is None:
        raise RunnerError(f"{where}: {text!r} has no UTC offset")
    return t.astimezone(dt.UTC)


def format_time(t: dt.datetime) -> str:
    """Formats a time as MinKNOW does: ISO 8601, milliseconds, `+00:00`."""
    return t.astimezone(dt.UTC).isoformat(timespec="milliseconds")


@dataclass(frozen=True)
class BamTiming:
    """What one BAM chunk says about its sample and its place in the run."""

    path: Path
    #: Earliest read group `DT`, the sequencing start.
    run_start: dt.datetime | None
    #: `LB` of the first read group, else the run ID in its `DS`.
    sample_id: str
    reads: int
    #: Latest read end (`st` + `du`); `None` if no read has `st`.
    last_read_end: dt.datetime | None


def read_timing(path: Path) -> BamTiming:
    """Reads the header and every read's `st`/`du` of one BAM."""
    where = str(path)
    try:
        with pysam.AlignmentFile(str(path), "rb", check_sq=False) as bam:
            header = bam.header.to_dict()
            groups = header.get("RG", [])
            starts = [
                parse_time(str(rg["DT"]), where=f"{where}: @RG DT") for rg in groups if rg.get("DT")
            ]
            sample_id = ""
            if groups:
                sample_id = str(groups[0].get("LB", "")).strip()
                if not sample_id:
                    ds = str(groups[0].get("DS", ""))
                    fields = dict(t.partition("=")[::2] for t in ds.split() if "=" in t)
                    sample_id = fields.get("runid", "").strip()
            reads = 0
            last: dt.datetime | None = None
            for read in bam.fetch(until_eof=True):
                reads += 1
                if not read.has_tag("st"):
                    continue
                start = parse_time(
                    str(read.get_tag("st")), where=f"{where}: read {read.query_name}"
                )
                duration = float(read.get_tag("du")) if read.has_tag("du") else 0.0
                end = start + dt.timedelta(seconds=duration)
                if last is None or end > last:
                    last = end
    except (OSError, ValueError) as e:
        raise RunnerError(f"{where}: not a readable BAM ({e})") from e
    return BamTiming(
        path=path,
        run_start=min(starts) if starts else None,
        sample_id=sample_id,
        reads=reads,
        last_read_end=last,
    )


def write_retimed(
    src: Path,
    dest: Path,
    *,
    sample_id: str,
    run_start: dt.datetime,
    retime: Callable[[dt.datetime], dt.datetime],
) -> int:
    """Writes a copy of `src` to `dest` as if it came from a run started at `run_start`.

    Every read group gets `DT = run_start` and `LB = sample_id` (a BAM without read groups gets
    one), and each read's `st` is mapped through `retime`. Reads are otherwise unchanged. Returns
    the number of reads written.
    """
    where = str(src)
    try:
        with pysam.AlignmentFile(str(src), "rb", check_sq=False) as inp:
            header = inp.header.to_dict()
            groups = header.setdefault("RG", [])
            if not groups:
                groups.append({"ID": FALLBACK_RG})
            for rg in groups:
                rg["DT"] = format_time(run_start)
                rg["LB"] = sample_id
            n = 0
            with pysam.AlignmentFile(str(dest), "wb", header=header) as out:
                for read in inp.fetch(until_eof=True):
                    if read.has_tag("st"):
                        st = parse_time(
                            str(read.get_tag("st")), where=f"{where}: read {read.query_name}"
                        )
                        read.set_tag("st", format_time(retime(st)), value_type="Z")
                    out.write(read)
                    n += 1
    except (OSError, ValueError) as e:
        raise RunnerError(f"{where}: could not write the replay copy ({e})") from e
    return n


def index_if_sorted(path: Path) -> Path | None:
    """Indexes a coordinate-sorted BAM as `<path>.bai`; returns the index, or `None` if unsorted."""
    try:
        with pysam.AlignmentFile(str(path), "rb", check_sq=False) as bam:
            sort_order = bam.header.to_dict().get("HD", {}).get("SO")
        if sort_order != "coordinate":
            return None
        index = path.with_name(path.name + ".bai")
        pysam.index(str(path), str(index))
    except (OSError, ValueError, SamtoolsError) as e:
        raise RunnerError(f"{path}: could not index the replay copy ({e})") from e
    return index
