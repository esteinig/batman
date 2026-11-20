# SPDX-License-Identifier: AGPL-3.0-or-later
"""One simulated run: ROBIN watching a folder while a finished run is replayed into it.

Output folder (new or empty):

| Path | Content |
|---|---|
| `plan.json` | The replay plan |
| `watch/` | The retimed BAM chunks, as ROBIN saw them |
| `robin/` | ROBIN's work folder; the sample folder is `robin/<sample ID>` |
| `logs/robin.log`, `logs/export.log` | ROBIN's and batman's exporter's output |
| `runner.json` | What happened, when, with which ROBIN (`robin-runner.run/1`) |
| `cohort.csv` | One row for `batman validate`, when the known diagnosis is given |
| `profile.csv`, `profile_groups.csv` | ROBIN's CPU, memory and I/O against other load |
"""

from __future__ import annotations

import csv
import datetime as dt
import json
import re
import subprocess
import sys
from collections.abc import Sequence
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from robin_runner import __version__
from robin_runner.errors import RunnerError
from robin_runner.plan import Plan
from robin_runner.profile import Profiler
from robin_runner.replay import Clock, ReplayResult, SystemClock, check_watch_dir, replay
from robin_runner.robin import RobinConfig, RobinProcess, robin_version, wait_until_quiet

RUN_SCHEMA = "robin-runner.run/1"
SAMPLE_ID = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")
MGMT = {"", "methylated", "unmethylated"}


@dataclass(frozen=True)
class Truth:
    """The known diagnosis of the replayed run, for `cohort.csv`."""

    family: str
    cns5_type: str = ""
    mgmt: str = ""

    def __post_init__(self) -> None:
        if not self.family.strip():
            raise RunnerError("the known family must not be empty")
        if self.mgmt not in MGMT:
            raise RunnerError("mgmt must be methylated, unmethylated or empty")


@dataclass(frozen=True)
class RunOptions:
    """Everything about one simulated run except ROBIN and the plan."""

    out_dir: Path
    sample_id: str
    speed: float = 1.0
    #: Seconds ROBIN gets to start before T0.
    warmup_s: float = 60.0
    #: Quiet time after the last chunk that counts as finished.
    quiet_s: float = 600.0
    #: Longest wait for that quiet time.
    settle_timeout_s: float = 6 * 3600.0
    #: batman's `robin_export.py` (`batman exporter -o ...`), run on each sample folder.
    export: Path | None = None
    #: Python that runs the exporter: ROBIN's.
    python: Sequence[str] = (sys.executable,)
    truth: Truth | None = None
    run_id: str | None = None
    #: Seconds between resource samples; 0 turns the profiler off.
    profile_interval_s: float = 5.0


@dataclass
class RunRecord:
    """`runner.json`."""

    sample_id: str
    speed: float
    source_run: str
    source_run_start: str
    chunks: int
    robin_command: list[str]
    robin_version: str
    runner_version: str = __version__
    started: str = ""
    finished: str = ""
    status: str = "running"
    error: str = ""
    t0: str = ""
    placed: list[dict[str, Any]] = field(default_factory=list)
    max_lag_s: float = 0.0
    settle_s: float = 0.0
    robin_exit: int | None = None
    sample_dirs: list[str] = field(default_factory=list)
    exports: list[str] = field(default_factory=list)
    cohort: str = ""
    profile: dict[str, Any] | None = None
    schema: str = RUN_SCHEMA


class _WatchingClock:
    """A clock whose sleep fails as soon as ROBIN has exited."""

    def __init__(self, inner: Clock, robin: RobinProcess) -> None:
        self.inner = inner
        self.robin = robin

    def now(self) -> dt.datetime:
        return self.inner.now()

    def monotonic(self) -> float:
        return self.inner.monotonic()

    def sleep(self, seconds: float) -> None:
        self.robin.check_running("during the replay")
        self.inner.sleep(seconds)


def _iso(clock: Clock) -> str:
    return clock.now().isoformat(timespec="seconds")


def run(
    plan: Plan,
    robin: RobinConfig,
    opts: RunOptions,
    *,
    clock: Clock | None = None,
) -> RunRecord:
    """Runs ROBIN on a real-time replay of `plan` and writes the output folder."""
    clock = clock or SystemClock()
    if not SAMPLE_ID.match(opts.sample_id):
        raise RunnerError(
            f"sample ID {opts.sample_id!r}: use 1 to 64 letters, digits, '.', '_' or '-'"
        )
    out = opts.out_dir
    check_watch_dir(out)
    out.mkdir(parents=True, exist_ok=True)
    watch, work, logs = out / "watch", out / "robin", out / "logs"
    work.mkdir()
    (out / "plan.json").write_text(plan.to_json())
    record = RunRecord(
        sample_id=opts.sample_id,
        speed=opts.speed,
        source_run=plan.run_dir,
        source_run_start=plan.run_start,
        chunks=len(plan.chunks),
        robin_command=robin.workflow_args(watch, work),
        robin_version=robin_version(robin),
        started=_iso(clock),
    )
    proc: RobinProcess | None = None
    profiler: Profiler | None = None
    try:
        proc = RobinProcess(record.robin_command, logs / "robin.log")
        profiler = _start_profiler(proc, out, opts.profile_interval_s)
        watching = _WatchingClock(clock, proc)
        _warm_up(watching, opts.warmup_s)
        _phase(profiler, "replay")
        result: ReplayResult = replay(
            plan, watch, sample_id=opts.sample_id, speed=opts.speed, clock=watching
        )
        record.t0 = result.t0
        record.placed = [asdict(p) for p in result.placed]
        record.max_lag_s = result.max_lag_s
        _save(out, record)
        _phase(profiler, "settle")
        record.settle_s = round(
            wait_until_quiet(
                proc, work, quiet_s=opts.quiet_s, timeout_s=opts.settle_timeout_s, clock=clock
            ),
            1,
        )
        if profiler is not None:
            record.profile = asdict(profiler.stop())
            profiler = None
        record.robin_exit = proc.stop()
        proc = None
        _collect(out, opts, record)
        record.status = "ok"
    except KeyboardInterrupt:
        record.status = "interrupted"
        raise
    except RunnerError as e:
        record.status = "failed"
        record.error = str(e)
        raise
    finally:
        if profiler is not None:
            record.profile = asdict(profiler.stop())
        if proc is not None:
            record.robin_exit = proc.stop()
        record.finished = _iso(clock)
        _save(out, record)
    return record


def _collect(out: Path, opts: RunOptions, record: RunRecord) -> None:
    """Finds ROBIN's sample folders, runs the exporter and writes `cohort.csv`."""
    work, logs = out / "robin", out / "logs"
    samples = sample_dirs(work, opts.sample_id)
    if not samples:
        raise RunnerError(f"ROBIN wrote no sample folder for {opts.sample_id} in {work}")
    record.sample_dirs = [s.relative_to(out).as_posix() for s in samples]
    if opts.export is not None:
        for s in samples:
            record.exports.append(_export(opts, s, logs / "export.log").relative_to(out).as_posix())
    if opts.truth is not None:
        if len(samples) != 1:
            raise RunnerError(
                f"{len(samples)} sample folders (barcodes?); cohort.csv needs exactly one"
            )
        _cohort(out / "cohort.csv", opts, samples[0])
        record.cohort = "cohort.csv"


def _start_profiler(proc: RobinProcess, out: Path, interval_s: float) -> Profiler | None:
    if interval_s <= 0:
        return None
    profiler = Profiler(proc.proc.pid, out, interval_s)
    profiler.start()
    return profiler


def _warm_up(clock: Clock, seconds: float) -> None:
    end = clock.monotonic() + seconds
    while (left := end - clock.monotonic()) > 0:
        clock.sleep(min(left, 1.0))


def _phase(profiler: Profiler | None, phase: str) -> None:
    if profiler is not None:
        profiler.phase = phase


def sample_dirs(work: Path, sample_id: str) -> list[Path]:
    """ROBIN's folders for the sample: `<ID>`, or `<ID>_barcodeNN` for a barcoded run."""
    return sorted(
        d
        for d in work.iterdir()
        if d.is_dir() and (d.name == sample_id or d.name.startswith(f"{sample_id}_barcode"))
    )


def _export(opts: RunOptions, sample: Path, log: Path) -> Path:
    assert opts.export is not None
    dest = sample / "batman_export.json"
    args = [*opts.python, "-I", str(opts.export), str(sample), "--out", str(dest)]
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("ab") as f:
        f.write(f"$ {' '.join(args)}\n".encode())
        f.flush()
        code = subprocess.run(
            args, stdout=f, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, check=False
        ).returncode
    if code != 0 or not dest.is_file():
        raise RunnerError(f"batman's exporter failed on {sample} (exit {code}); see {log}")
    return dest


def _cohort(path: Path, opts: RunOptions, sample: Path) -> None:
    assert opts.truth is not None
    with path.open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["run_id", "sample_dir", "family", "type", "t0", "mgmt"])
        w.writerow(
            [
                opts.run_id or opts.sample_id,
                sample.relative_to(path.parent).as_posix(),
                opts.truth.family,
                opts.truth.cns5_type,
                "",
                opts.truth.mgmt,
            ]
        )


def _save(out: Path, record: RunRecord) -> None:
    tmp = out / "runner.json.part"
    tmp.write_text(json.dumps(asdict(record), indent=2) + "\n")
    tmp.replace(out / "runner.json")
