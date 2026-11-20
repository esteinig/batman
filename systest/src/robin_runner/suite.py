# SPDX-License-Identifier: AGPL-3.0-or-later
"""A system test suite: several finished runs with known diagnoses, replayed one after another.

The suite file (TOML) names the ROBIN to use, the replay settings and the cases:

```toml
[robin]
command = "conda run --no-capture-output -n robin-fork robin"
reference = "/refs/GCA_000001405.15_GRCh38_no_alt_analysis_set.fna"
# workflow, target_panel, center and extra (a list) as for `robin-runner run`

[replay]
speed = 1.0            # real time
max_hours = 24
pass_only = false
warmup_s = 60
quiet_minutes = 10
settle_hours = 6
profile_interval_s = 5  # resource samples of ROBIN vs the machine; 0 turns it off
export = "robin_export.py"                         # from `batman exporter -o robin_export.py`
python = "conda run --no-capture-output -n robin-fork python"

[[case]]
run_id = "SYS-001"     # also the simulated sample ID
run_dir = "/data/runs/2025-03-04_GBM"
family = "Glioblastoma, IDH-wildtype"
type = ""
mgmt = "methylated"
```

Relative paths are relative to the suite file. Each case is written to `<out>/<run_id>/` as by
`robin-runner run`, and `<out>/cohort.csv` collects every case that finished, ready for
`batman validate --cohort <out>/cohort.csv`. `<out>/suite.json` lists every case with its status.
A failed case is recorded and the suite goes on; the exit status says whether any failed.
"""

from __future__ import annotations

import csv
import json
import os
import shlex
import tomllib
from collections.abc import Callable
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from robin_runner.errors import RunnerError
from robin_runner.plan import scan
from robin_runner.replay import check_watch_dir
from robin_runner.robin import DEFAULT_WORKFLOW, RobinConfig
from robin_runner.runner import SAMPLE_ID, RunOptions, Truth, run

SUITE_SCHEMA = "robin-runner.suite/1"


@dataclass(frozen=True)
class Case:
    """One run of the suite."""

    run_id: str
    run_dir: Path
    truth: Truth


@dataclass(frozen=True)
class Suite:
    """A parsed suite file."""

    robin: RobinConfig
    speed: float
    max_hours: float | None
    pass_only: bool
    warmup_s: float
    quiet_s: float
    settle_s: float
    export: Path | None
    python: list[str]
    cases: list[Case]
    profile_interval_s: float = 5.0


@dataclass
class SuiteRecord:
    """`suite.json`."""

    cases: list[dict[str, Any]] = field(default_factory=list)
    schema: str = SUITE_SCHEMA

    @property
    def failed(self) -> int:
        """Cases that did not finish."""
        return sum(1 for c in self.cases if c["status"] != "ok")


ROBIN_KEYS = {"command", "workflow", "target_panel", "center", "reference", "extra"}
REPLAY_KEYS = {
    "speed",
    "max_hours",
    "pass_only",
    "warmup_s",
    "quiet_minutes",
    "settle_hours",
    "export",
    "python",
    "profile_interval_s",
}
CASE_KEYS = {"run_id", "run_dir", "family", "type", "mgmt"}


def _known(table: dict[str, Any], keys: set[str], where: str) -> None:
    unknown = set(table) - keys
    if unknown:
        raise RunnerError(f"{where}: unknown key(s) {', '.join(sorted(unknown))}")


def _table(data: dict[str, Any], key: str, where: str, keys: set[str]) -> dict[str, Any]:
    value = data.get(key, {})
    if not isinstance(value, dict):
        raise RunnerError(f"{where}: [{key}] must be a table")
    _known(value, keys, f"{where}: [{key}]")
    return value


def load(path: Path) -> Suite:
    """Reads and checks a suite file."""
    where = str(path)
    try:
        data = tomllib.loads(path.read_text())
    except (OSError, tomllib.TOMLDecodeError) as e:
        raise RunnerError(f"{where}: {e}") from e
    base = path.parent
    _known(data, {"robin", "replay", "case"}, where)
    robin = _table(data, "robin", where, ROBIN_KEYS)
    rep = _table(data, "replay", where, REPLAY_KEYS)

    def rel(value: Any) -> Path | None:
        return None if value in (None, "") else base / Path(str(value)).expanduser()

    cases = []
    seen: set[str] = set()
    for i, c in enumerate(data.get("case", []), start=1):
        here = f"{where}: case {i}"
        _known(c, CASE_KEYS, here)
        try:
            run_id = str(c["run_id"])
            run_dir = rel(c["run_dir"])
            family = str(c["family"])
        except KeyError as e:
            raise RunnerError(f"{here}: missing {e.args[0]}") from e
        if not SAMPLE_ID.match(run_id):
            raise RunnerError(f"{here}: run_id {run_id!r}: use letters, digits, '.', '_' or '-'")
        if run_id in seen:
            raise RunnerError(f"{here}: run_id {run_id} appears twice")
        seen.add(run_id)
        assert run_dir is not None
        cases.append(
            Case(
                run_id,
                run_dir,
                Truth(family, str(c.get("type", "")), str(c.get("mgmt", ""))),
            )
        )
    if not cases:
        raise RunnerError(f"{where}: no [[case]]")
    return Suite(
        robin=RobinConfig(
            command=shlex.split(str(robin.get("command", "robin"))),
            workflow=str(robin.get("workflow", DEFAULT_WORKFLOW)),
            target_panel=str(robin.get("target_panel", "rCNS2")),
            center=str(robin.get("center", "batman-systest")),
            reference=rel(robin.get("reference")),
            extra=[str(x) for x in robin.get("extra", [])],
        ),
        speed=float(rep.get("speed", 1.0)),
        max_hours=None if rep.get("max_hours") is None else float(rep["max_hours"]),
        pass_only=bool(rep.get("pass_only", False)),
        warmup_s=float(rep.get("warmup_s", 60.0)),
        quiet_s=float(rep.get("quiet_minutes", 10.0)) * 60.0,
        settle_s=float(rep.get("settle_hours", 6.0)) * 3600.0,
        export=rel(rep.get("export")),
        python=shlex.split(str(rep["python"])) if rep.get("python") else [],
        cases=cases,
        profile_interval_s=float(rep.get("profile_interval_s", 5.0)),
    )


def run_suite(
    suite: Suite, out: Path, *, say: Callable[[str], None] = lambda _: None
) -> SuiteRecord:
    """Runs every case into `out/<run_id>` and writes `out/cohort.csv` and `out/suite.json`."""
    check_watch_dir(out)
    out.mkdir(parents=True, exist_ok=True)
    record = SuiteRecord()
    rows: list[list[str]] = []
    for case in suite.cases:
        say(f"case {case.run_id}: {case.run_dir}")
        entry: dict[str, Any] = {"run_id": case.run_id, "run_dir": str(case.run_dir)}
        try:
            plan = scan(case.run_dir, pass_only=suite.pass_only, max_hours=suite.max_hours)
            opts = RunOptions(
                out_dir=out / case.run_id,
                sample_id=case.run_id,
                speed=suite.speed,
                warmup_s=suite.warmup_s,
                quiet_s=suite.quiet_s,
                settle_timeout_s=suite.settle_s,
                export=suite.export,
                truth=case.truth,
                run_id=case.run_id,
                profile_interval_s=suite.profile_interval_s,
                **({"python": suite.python} if suite.python else {}),
            )
            r = run(plan, suite.robin, opts)
            entry.update(status=r.status, t0=r.t0, chunks=r.chunks, max_lag_s=r.max_lag_s)
            if r.profile is not None:
                entry["profile"] = {
                    k: r.profile[k]
                    for k in (
                        "robin_cpu_mean",
                        "robin_cpu_peak",
                        "robin_rss_peak_gib",
                        "other_cpu_mean",
                    )
                }
            with (out / case.run_id / "cohort.csv").open() as f:
                for row in csv.DictReader(f):
                    rows.append(
                        [
                            row["run_id"],
                            f"{case.run_id}/{row['sample_dir']}",
                            row["family"],
                            row["type"],
                            row["t0"],
                            row["mgmt"],
                        ]
                    )
        except RunnerError as e:
            entry.update(status="failed", error=str(e))
            say(f"case {case.run_id} failed: {e}")
        record.cases.append(entry)
        _write(out, record, rows)
    return record


def _write(out: Path, record: SuiteRecord, rows: list[list[str]]) -> None:
    with (out / "cohort.csv").open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["run_id", "sample_dir", "family", "type", "t0", "mgmt"])
        w.writerows(rows)
    (out / "suite.json").write_text(json.dumps(asdict(record), indent=2) + "\n")


def join_cohorts(results: list[Path], dest: Path) -> int:
    """Joins the `cohort.csv` of suite or run folders into `dest`; returns the number of runs.

    Each `sample_dir` is rewritten relative to `dest`'s folder, so that `batman validate` finds it.
    """
    if dest.exists():
        raise RunnerError(f"{dest} exists; give a new file")
    head = ["run_id", "sample_dir", "family", "type", "t0", "mgmt"]
    rows: list[list[str]] = []
    seen: set[str] = set()
    for r in results:
        src = r / "cohort.csv"
        try:
            with src.open(newline="") as f:
                found = list(csv.DictReader(f))
        except OSError as e:
            raise RunnerError(f"{src}: {e}") from e
        for row in found:
            if row["run_id"] in seen:
                raise RunnerError(f"{src}: run_id {row['run_id']} appears twice")
            seen.add(row["run_id"])
            sample = (src.parent / row["sample_dir"]).resolve()
            rel = os.path.relpath(sample, dest.parent.resolve())
            rows.append([row[k] if k != "sample_dir" else Path(rel).as_posix() for k in head])
    if not rows:
        raise RunnerError("no finished run in the given cohort files")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with dest.open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(head)
        w.writerows(rows)
    return len(rows)
