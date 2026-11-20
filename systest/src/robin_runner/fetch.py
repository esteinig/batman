# SPDX-License-Identifier: AGPL-3.0-or-later
"""Download only the first hours of a public MinKNOW run, for system tests.

Open datasets such as `s3://ont-open-data/tumour_methylation_profiling_2026.11` hold whole runs
of 150 to 320 GiB of BAMs each. A system test needs the first hours only. MinKNOW numbers its
BAM chunks in the order it writes them (`..._0.bam`, `..._1.bam`, ...), and the run's
`throughput_*.csv` gives the passed reads per minute. The share of passed reads basecalled by
hour H is therefore the share of each `bam_pass` folder's chunks needed, plus a margin. After
the download, `robin-runner plan --max-hours H` cuts the replay at H exactly from the read times.

Nothing needs signing in: the bucket is read anonymously over HTTPS. Only `bam_pass` is fetched
by default; `bam_fail`, the `.bai` indexes, POD5 and adaptive sampling logs are left out.
"""

from __future__ import annotations

import csv
import io
import json
import math
import re
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from collections.abc import Callable
from dataclasses import asdict, dataclass, field
from pathlib import Path

from robin_runner.errors import RunnerError

NS = "{http://s3.amazonaws.com/doc/2006-03-01/}"
BATCH = re.compile(r"_(\d+)\.bam$")
#: A listing: (sub-folders, [(key, size)]).
Listing = tuple[list[str], list[tuple[str, int]]]
Lister = Callable[[str], Listing]


@dataclass(frozen=True)
class Source:
    """A bucket and a key prefix ending in `/`."""

    bucket: str
    prefix: str

    @classmethod
    def parse(cls, text: str, default_bucket: str = "ont-open-data") -> Source:
        """`s3://bucket/prefix`, `https://bucket.s3.amazonaws.com/prefix` or a bare prefix."""
        t = text.strip()
        if t.startswith("s3://"):
            bucket, _, prefix = t[5:].partition("/")
        elif t.startswith("https://") and ".s3.amazonaws.com/" in t:
            host, _, prefix = t[8:].partition("/")
            bucket = host.split(".s3.amazonaws.com")[0]
        else:
            bucket, prefix = default_bucket, t
        prefix = prefix.lstrip("/")
        if not bucket or not prefix:
            raise RunnerError(
                f"{text!r}: give a run folder, e.g. s3://ont-open-data/<dataset>/<run>/"
            )
        return cls(bucket, prefix if prefix.endswith("/") else prefix + "/")

    def url(self, key: str) -> str:
        """HTTPS URL of a key."""
        return f"https://{self.bucket}.s3.amazonaws.com/{urllib.parse.quote(key)}"


def s3_lister(source: Source) -> Lister:
    """Lists a prefix of `source.bucket` anonymously (S3 ListObjectsV2, one level)."""

    def ls(prefix: str) -> Listing:
        dirs: list[str] = []
        files: list[tuple[str, int]] = []
        token: str | None = None
        while True:
            q = {"list-type": "2", "prefix": prefix, "delimiter": "/"}
            if token:
                q["continuation-token"] = token
            url = f"https://{source.bucket}.s3.amazonaws.com/?{urllib.parse.urlencode(q)}"
            try:
                with urllib.request.urlopen(url, timeout=120) as r:
                    root = ET.fromstring(r.read())
            except (OSError, ET.ParseError) as e:
                raise RunnerError(f"listing s3://{source.bucket}/{prefix} failed: {e}") from e
            dirs += [str(p.findtext(f"{NS}Prefix")) for p in root.findall(f"{NS}CommonPrefixes")]
            files += [
                (str(c.findtext(f"{NS}Key")), int(c.findtext(f"{NS}Size") or 0))
                for c in root.findall(f"{NS}Contents")
            ]
            if root.findtext(f"{NS}IsTruncated") != "true":
                return dirs, files
            token = root.findtext(f"{NS}NextContinuationToken")

    return ls


def find_runs(ls: Lister, prefix: str, depth: int = 4) -> list[str]:
    """MinKNOW run folders (those with a `bam_pass/`) at or below `prefix`."""
    dirs, _ = ls(prefix)
    if any(d.endswith("/bam_pass/") for d in dirs):
        return [prefix]
    if depth == 0:
        return []
    return [r for d in dirs for r in find_runs(ls, d, depth - 1)]


def passed_share(throughput_csv: str, hours: float) -> tuple[float, float]:
    """Share of the run's passed reads basecalled by `hours`, and the run length in hours."""
    rows = list(csv.DictReader(io.StringIO(throughput_csv)))
    try:
        points = [
            (int(r["Experiment Time (minutes)"]), int(r["Basecalled Reads Passed"])) for r in rows
        ]
    except (KeyError, ValueError) as e:
        raise RunnerError(f"throughput file: unexpected columns ({e})") from e
    if not points or points[-1][1] <= 0:
        raise RunnerError("throughput file: no passed reads")
    total = points[-1][1]
    limit = hours * 60
    upto = max((p for m, p in points if m <= limit), default=0)
    return upto / total, points[-1][0] / 60


@dataclass
class Selection:
    """What to download from one run."""

    run: str
    hours: float
    run_hours: float
    share: float
    files: list[tuple[str, int]] = field(default_factory=list)

    @property
    def size(self) -> int:
        """Bytes to download."""
        return sum(s for _, s in self.files)


def select(
    ls: Lister,
    run: str,
    hours: float,
    *,
    margin: float = 0.1,
    with_fail: bool = False,
    with_index: bool = False,
    read: Callable[[str], str],
) -> Selection:
    """Chooses the first chunks of each BAM folder of `run` that cover `hours`."""
    if hours <= 0:
        raise RunnerError("hours must be above 0")
    dirs, files = ls(run)
    thr = [k for k, _ in files if "/throughput_" in k and k.endswith(".csv")]
    if not thr:
        raise RunnerError(f"{run}: no throughput_*.csv to time the chunks with")
    share, run_hours = passed_share(read(thr[0]), hours)
    folders = [
        d for d in dirs if d.endswith("/bam_pass/") or (with_fail and d.endswith("/bam_fail/"))
    ]
    sel = Selection(run=run, hours=hours, run_hours=round(run_hours, 1), share=round(share, 4))
    sel.files += [
        (k, s) for k, s in files if re.search(r"/(throughput_[^/]*\.csv|report_[^/]*\.md)$", k)
    ]
    queue = list(folders)
    while queue:
        folder = queue.pop(0)
        sub, items = ls(folder)
        queue += sub  # barcodeNN/
        bams = sorted(
            ((k, s) for k, s in items if BATCH.search(k)),
            key=lambda ks: int(BATCH.search(ks[0]).group(1)),  # type: ignore[union-attr]
        )
        if not bams:
            continue
        n = min(len(bams), math.ceil(len(bams) * share * (1 + margin)) + 1)
        index = {k: s for k, s in items if k.endswith(".bai")}
        for k, s in bams[:n]:
            sel.files.append((k, s))
            if with_index and k + ".bai" in index:
                sel.files.append((k + ".bai", index[k + ".bai"]))
    return sel


def download(
    source: Source,
    sel: Selection,
    out: Path,
    *,
    say: Callable[[str], None] = lambda _: None,
    opener: Callable[[str], io.BufferedIOBase] | None = None,
) -> int:
    """Downloads the selection below `out`, keeping the run's layout; returns bytes fetched.

    A file already there with the right size is kept, so an interrupted download resumes.
    """

    def default_open(url: str) -> io.BufferedIOBase:
        return urllib.request.urlopen(url, timeout=300)  # type: ignore[no-any-return]

    get = opener or default_open
    fetched = 0
    started = time.monotonic()
    for i, (key, size) in enumerate(sel.files, start=1):
        dest = out / key[len(sel.run) :]
        if dest.is_file() and dest.stat().st_size == size:
            continue
        dest.parent.mkdir(parents=True, exist_ok=True)
        part = dest.with_name(dest.name + ".part")
        try:
            with get(source.url(key)) as r, part.open("wb") as f:
                while chunk := r.read(1 << 20):
                    f.write(chunk)
        except OSError as e:
            raise RunnerError(f"downloading {key} failed: {e}") from e
        if part.stat().st_size != size:
            raise RunnerError(f"{key}: got {part.stat().st_size} bytes, expected {size}")
        part.replace(dest)
        fetched += size
        rate = fetched / max(time.monotonic() - started, 1e-6) / 2**20
        say(f"  [{i}/{len(sel.files)}] {dest.relative_to(out)}  ({rate:.0f} MiB/s)")
    (out / "fetch.json").write_text(
        json.dumps(
            {"bucket": source.bucket, **asdict(sel), "files": [k for k, _ in sel.files]}, indent=2
        )
        + "\n"
    )
    return fetched


def read_text(source: Source) -> Callable[[str], str]:
    """Reads a small text object of the bucket."""

    def read(key: str) -> str:
        try:
            with urllib.request.urlopen(source.url(key), timeout=120) as r:
                return bytes(r.read()).decode()
        except OSError as e:
            raise RunnerError(f"reading {key} failed: {e}") from e

    return read
