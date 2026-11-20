# SPDX-License-Identifier: AGPL-3.0-or-later
"""Resource profile of ROBIN's analyses against the rest of the machine's load.

While a simulated run is going, a background thread samples, every few seconds:

- ROBIN: every process in ROBIN's process tree or session (the driver, Ray's own processes,
  Ray workers running the analyses, and tools they start such as samtools or modkit). For each
  it records CPU in cores, resident memory and disk I/O, summed and per group.
- The machine: total CPU in cores, memory in use, 1-minute load average.
- Other load: the machine minus ROBIN.

Groups name what is running. Ray workers show their task (`ray::TypeProcessor.process`), idle
workers are `ray (idle workers)`, Ray's daemons are `ray (system)`, the driver is
`robin (driver)`, and anything else is named by its executable. Work outside the tree, such as
a Docker container started through the Docker daemon, counts as other load.

Output: `profile.csv` (one row per sample), `profile_groups.csv` (one row per sample and
group) and a summary in `runner.json`.
"""

from __future__ import annotations

import contextlib
import csv
import os
import threading
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path

import psutil

GiB = 1024**3

#: Ray daemons, matched on the process name or the start of the command line.
RAY_SYSTEM = ("raylet", "gcs_server", "ray/dashboard", "log_monitor", "monitor.py", "runtime_env")

SAMPLE_COLUMNS = [
    "t_s",
    "phase",
    "robin_cpu_cores",
    "robin_rss_gib",
    "robin_processes",
    "robin_read_mib",
    "robin_write_mib",
    "system_cpu_cores",
    "system_mem_used_gib",
    "other_cpu_cores",
    "other_mem_gib",
    "load_1m",
]


@dataclass(frozen=True)
class Sample:
    """One sample; I/O is cumulative over ROBIN's processes alive at the time."""

    t_s: float
    phase: str
    robin_cpu_cores: float
    robin_rss_gib: float
    robin_processes: int
    robin_read_mib: float
    robin_write_mib: float
    system_cpu_cores: float
    system_mem_used_gib: float
    other_cpu_cores: float
    other_mem_gib: float
    load_1m: float


@dataclass
class ProfileSummary:
    """The profile in `runner.json`."""

    interval_s: float
    samples: int = 0
    cpu_cores: int = 0
    mem_total_gib: float = 0.0
    robin_cpu_mean: float = 0.0
    robin_cpu_peak: float = 0.0
    robin_rss_peak_gib: float = 0.0
    other_cpu_mean: float = 0.0
    other_cpu_peak: float = 0.0
    other_mem_peak_gib: float = 0.0
    system_cpu_peak: float = 0.0
    #: Share of the machine's CPU used by ROBIN, on average, 0 to 1.
    robin_cpu_share: float = 0.0
    #: Groups by mean CPU, highest first: name, mean cores, peak cores, peak memory.
    groups: list[dict[str, float | str]] = field(default_factory=list)


def group_of(proc: psutil.Process, root: int) -> str:
    """What a process of ROBIN's tree is, for the per-group profile."""
    if proc.pid == root:
        return "robin (driver)"
    try:
        cmd = proc.cmdline()
        name = proc.name()
    except (psutil.Error, OSError):
        return "unknown"
    head = cmd[0] if cmd else name
    if head.startswith("ray::"):
        title = head.split()[0]
        return "ray (idle workers)" if title == "ray::IDLE" else title
    joined = " ".join(cmd[:2])
    if name in RAY_SYSTEM or any(s in joined for s in RAY_SYSTEM):
        return "ray (system)"
    return name or "unknown"


class Profiler:
    """Samples ROBIN's process tree and the machine in a background thread."""

    def __init__(self, root_pid: int, out_dir: Path, interval_s: float = 5.0) -> None:
        self.root = root_pid
        self.interval_s = interval_s
        self.phase = "warmup"
        self.samples: list[Sample] = []
        self._groups: dict[str, list[tuple[float, float]]] = {}
        self._procs: dict[int, psutil.Process] = {}
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, name="robin-profiler", daemon=True)
        self._start = time.monotonic()
        self._sid = self._session(root_pid)
        self._samples_path = out_dir / "profile.csv"
        self._groups_path = out_dir / "profile_groups.csv"
        out_dir.mkdir(parents=True, exist_ok=True)
        self._samples_file = self._samples_path.open("w", newline="")
        self._groups_file = self._groups_path.open("w", newline="")
        self._w = csv.writer(self._samples_file, lineterminator="\n")
        self._g = csv.writer(self._groups_file, lineterminator="\n")
        self._w.writerow(SAMPLE_COLUMNS)
        self._g.writerow(["t_s", "phase", "group", "cpu_cores", "rss_gib", "processes"])
        psutil.cpu_percent(None)

    @staticmethod
    def _session(pid: int) -> int | None:
        if not hasattr(os, "getsid"):
            return None
        try:
            return os.getsid(pid)
        except OSError:
            return None

    def start(self) -> None:
        """Starts sampling."""
        self._thread.start()

    def stop(self) -> ProfileSummary:
        """Stops sampling, closes the files and summarises."""
        self._stop.set()
        if self._thread.is_alive():
            self._thread.join(timeout=self.interval_s + 30)
        self._samples_file.close()
        self._groups_file.close()
        return self.summary()

    def _loop(self) -> None:
        while not self._stop.wait(self.interval_s):
            with contextlib.suppress(Exception):
                self.sample()

    def _tree(self) -> list[psutil.Process]:
        found: dict[int, psutil.Process] = {}
        with contextlib.suppress(psutil.Error):
            root = psutil.Process(self.root)
            found[root.pid] = root
            for c in root.children(recursive=True):
                found[c.pid] = c
        if self._sid is not None:
            for p in psutil.process_iter():
                if p.pid in found:
                    continue
                with contextlib.suppress(OSError, psutil.Error):
                    if os.getsid(p.pid) == self._sid:
                        found[p.pid] = p
        # Keep the same Process objects between samples so that cpu_percent measures the interval.
        procs = []
        for pid, p in found.items():
            known = self._procs.get(pid)
            procs.append(known if known is not None and known.is_running() else p)
        self._procs = {p.pid: p for p in procs}
        return procs

    def sample(self) -> Sample:
        """Takes one sample and writes it."""
        t = round(time.monotonic() - self._start, 1)
        groups: dict[str, list[float]] = {}
        cpu = rss = read = write = 0.0
        n = 0
        for p in self._tree():
            try:
                with p.oneshot():
                    c = p.cpu_percent(None) / 100.0
                    r = p.memory_info().rss / GiB
                    io = p.io_counters() if hasattr(p, "io_counters") else None
                    g = group_of(p, self.root)
            except (psutil.Error, OSError):
                continue
            n += 1
            cpu += c
            rss += r
            if io is not None:
                read += io.read_bytes / 2**20
                write += io.write_bytes / 2**20
            acc = groups.setdefault(g, [0.0, 0.0, 0.0])
            acc[0] += c
            acc[1] += r
            acc[2] += 1
        cores = psutil.cpu_count() or 1
        system_cpu = psutil.cpu_percent(None) / 100.0 * cores
        mem = psutil.virtual_memory()
        used = (mem.total - mem.available) / GiB
        load = os.getloadavg()[0] if hasattr(os, "getloadavg") else 0.0
        s = Sample(
            t_s=t,
            phase=self.phase,
            robin_cpu_cores=round(cpu, 3),
            robin_rss_gib=round(rss, 3),
            robin_processes=n,
            robin_read_mib=round(read, 1),
            robin_write_mib=round(write, 1),
            system_cpu_cores=round(system_cpu, 3),
            system_mem_used_gib=round(used, 3),
            other_cpu_cores=round(max(system_cpu - cpu, 0.0), 3),
            other_mem_gib=round(max(used - rss, 0.0), 3),
            load_1m=round(load, 2),
        )
        self.samples.append(s)
        self._w.writerow([asdict(s)[k] for k in SAMPLE_COLUMNS])
        self._samples_file.flush()
        for g, (c, r, k) in sorted(groups.items()):
            self._g.writerow([t, self.phase, g, round(c, 3), round(r, 3), int(k)])
            self._groups.setdefault(g, []).append((c, r))
        self._groups_file.flush()
        return s

    def summary(self) -> ProfileSummary:
        """Means and peaks over the samples taken."""
        s = self.samples
        out = ProfileSummary(
            interval_s=self.interval_s,
            samples=len(s),
            cpu_cores=psutil.cpu_count() or 1,
            mem_total_gib=round(psutil.virtual_memory().total / GiB, 2),
        )
        if not s:
            return out

        def mean(xs: list[float]) -> float:
            return round(sum(xs) / len(xs), 3)

        out.robin_cpu_mean = mean([x.robin_cpu_cores for x in s])
        out.robin_cpu_peak = max(x.robin_cpu_cores for x in s)
        out.robin_rss_peak_gib = max(x.robin_rss_gib for x in s)
        out.other_cpu_mean = mean([x.other_cpu_cores for x in s])
        out.other_cpu_peak = max(x.other_cpu_cores for x in s)
        out.other_mem_peak_gib = max(x.other_mem_gib for x in s)
        out.system_cpu_peak = max(x.system_cpu_cores for x in s)
        total = sum(x.system_cpu_cores for x in s)
        out.robin_cpu_share = round(sum(x.robin_cpu_cores for x in s) / total, 3) if total else 0.0
        rows: list[dict[str, float | str]] = [
            {
                "group": g,
                "cpu_mean": round(sum(c for c, _ in v) / len(s), 3),
                "cpu_peak": round(max(c for c, _ in v), 3),
                "rss_peak_gib": round(max(r for _, r in v), 3),
            }
            for g, v in self._groups.items()
        ]
        out.groups = sorted(rows, key=lambda r: (-float(r["cpu_mean"]), str(r["group"])))
        return out
