# SPDX-License-Identifier: AGPL-3.0-or-later
"""Synthetic MinKNOW-like BAM chunks, and where the stand-ins for ROBIN and the exporter are."""

from __future__ import annotations

import datetime as dt
from collections.abc import Callable, Sequence
from pathlib import Path

import pysam

T0 = dt.datetime(2026, 11, 3, 12, 0, tzinfo=dt.UTC)
FAKE_ROBIN = Path(__file__).parent / "fake_robin.py"
FAKE_EXPORT = Path(__file__).parent / "fake_export.py"

WriteBam = Callable[..., Path]


def write_bam(
    path: Path,
    *,
    read_starts_min: Sequence[float],
    duration_s: float = 30.0,
    lb: str | None = "PATIENT_RUN",
    dt_tag: dt.datetime | None = T0,
    with_st: bool = True,
    with_rg: bool = True,
    aligned: bool = False,
) -> Path:
    """A small unaligned BAM with one read per entry of `read_starts_min` (minutes after T0)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    header: dict[str, object] = {"HD": {"VN": "1.6", "SO": "coordinate" if aligned else "unknown"}}
    if aligned:
        header["SQ"] = [{"SN": "chr10", "LN": 133_797_422}]
    if with_rg:
        rg: dict[str, str] = {"ID": "run1_model", "DS": "runid=run1 basecall_model=dna_r10.4.1"}
        if dt_tag is not None:
            rg["DT"] = dt_tag.isoformat(timespec="milliseconds")
        if lb is not None:
            rg["LB"] = lb
        header["RG"] = [rg]
    with pysam.AlignmentFile(str(path), "wb", header=header) as out:
        for i, m in enumerate(read_starts_min):
            a = pysam.AlignedSegment(out.header)
            a.query_name = f"{path.stem}_read{i}"
            a.query_sequence = "ACGT" * 10
            a.flag = 4
            if aligned:
                a.flag = 0
                a.reference_id = 0
                a.reference_start = 129_466_000 + 100 * i
                a.cigarstring = "40M"
                a.mapping_quality = 60
            a.query_qualities = pysam.qualitystring_to_array("I" * 40)
            if with_rg:
                a.set_tag("RG", "run1_model")
            if with_st:
                st = T0 + dt.timedelta(minutes=m)
                a.set_tag("st", st.isoformat(timespec="milliseconds"), value_type="Z")
                a.set_tag("du", duration_s, value_type="f")
            out.write(a)
    return path
