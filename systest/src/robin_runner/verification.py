# SPDX-License-Identifier: AGPL-3.0-or-later
"""The verification report: the automatic verdicts of the system verification protocol.

`robin-runner report` reads the folders that `robin-runner suite` (or `run`) wrote and, with
`--validation`, the folder that `batman validate` wrote on their cohort. It decides the cases of
the protocol that the records settle (SVT-01 to 07, 09, 10 and 11) and writes them, with the
evidence behind each verdict, as `verification.json` (`robin-runner.verification/1`) and as
`verification.md`, the first draft of the report. The manual steps (SVT-04 and 07 in part, and
SVT-08) are left as open rows for the tester.

Run IDs pair as replicates when one is the other plus `-R<n>` (`ONT-6RC`, `ONT-6RC-R2`), and a
run ID ending in `-T<minutes>` is a replay cut short on purpose (SVT-11).
"""

from __future__ import annotations

import csv
import datetime as dt
import hashlib
import json
import re
from collections.abc import Iterable
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from robin_runner import __version__
from robin_runner.errors import RunnerError

SCHEMA = "robin-runner.verification/1"
EXPORT_SCHEMA = "batman.robin-export/1"
PASS, FAIL, NOT_EVALUABLE = "pass", "fail", "not evaluable"
#: ROBIN's classifier score files, as batman reads them (case is ignored).
SCORE_FILES = (
    "sturgeon_scores.csv",
    "NanoDX_scores.csv",
    "PanNanoDX_scores.csv",
    "random_forest_scores.csv",
)
CALLED = {"correct", "type wrong", "WRONG"}
OUTCOMES = ("correct", "type wrong", "WRONG", "discordant", "no call", "insufficient data")
REPLICATE = re.compile(r"^(?P<base>.+)-R\d+$")
SHORT = re.compile(r"-T\d+$")
TITLES = {
    "SVT-01": "Reference data fetched and timed from the reads",
    "SVT-02": "Real-time replay keeps to time",
    "SVT-03": "ROBIN analyses the replayed run under its run ID and T0",
    "SVT-04": "batman snapshots ROBIN's real output at every time point",
    "SVT-05": "No wrong-family call",
    "SVT-06": "Replicates agree",
    "SVT-07": "Classifier times and data cut-offs are consistent",
    "SVT-08": "Provisional, interim and final reports render on real data",
    "SVT-09": "The exporter's output is complete and verifiable",
    "SVT-10": "Resource profile of ROBIN on the analysis machine",
    "SVT-11": "Too little data gives no call, not a wrong call",
}
MANUAL = [
    ("SVT-04", "Two snapshots of one run at the same time point have one content ID", "Both IDs"),
    (
        "SVT-07",
        "Latest update in a 30m snapshot is the last score row at or before T0 + 30 min",
        "Snapshot update time; score file row",
    ),
    (
        "SVT-08",
        "Provisional (1h, 2h, 4h), interim (8h) and final (24h) reports rendered",
        "File names and report IDs",
    ),
    ("SVT-08", "veraPDF passes PDF/A-2a and PDF/UA-1 on every PDF", "veraPDF reports"),
    ("SVT-08", "Two renders of each final report are identical", "SHA-256 of both"),
    ("SVT-08", "MGMT CpG island figure on each final report", "Page number"),
]


@dataclass(frozen=True)
class Limits:
    """Acceptance limits of the protocol."""

    max_lag_s: float = 60.0
    max_other_cpu: float = 1.0
    #: Tolerance when comparing T0 with ROBIN's run_time and the classifier times.
    time_tolerance_s: float = 1.0


@dataclass
class Verdict:
    """One case's verdict for one run (or pair of runs)."""

    verdict: str
    reasons: list[str] = field(default_factory=list)


@dataclass
class RunCheck:
    """Everything the report found about one replayed run."""

    run_id: str
    case_dir: str
    status: str = "missing"
    error: str = ""
    chunks: int = 0
    placed: int = 0
    max_lag_s: float | None = None
    t0: str = ""
    sample_dirs: list[str] = field(default_factory=list)
    run_time_matches: bool | None = None
    score_files: int = 0
    export: str = ""
    robin_version: str = ""
    runner_version: str = ""
    robin_args: list[str] = field(default_factory=list)
    profile: dict[str, Any] | None = None
    verdicts: dict[str, Verdict] = field(default_factory=dict)


@dataclass
class Verification:
    """`verification.json`."""

    generated: str
    runner_version: str
    results: list[str]
    validation: str | None
    exporter_sha256: str | None
    limits: Limits
    runs: list[RunCheck] = field(default_factory=list)
    #: Case → run ID (or pair) → verdict, for the cases that need the validation.
    cohort: dict[str, dict[str, Verdict]] = field(default_factory=dict)
    consistency: Verdict = field(default_factory=lambda: Verdict(PASS))
    #: Time point → outcome → number of runs.
    outcomes: dict[str, dict[str, int]] = field(default_factory=dict)
    #: Run ID → time point → called family or outcome.
    calls: dict[str, dict[str, str]] = field(default_factory=dict)
    unmatched: list[str] = field(default_factory=list)
    manual: list[dict[str, str]] = field(default_factory=list)
    summary: dict[str, dict[str, int]] = field(default_factory=dict)
    automatic: str = PASS
    overall: str = "incomplete"
    schema: str = SCHEMA


def _verdict(reasons: list[str], *, evaluable: bool = True) -> Verdict:
    if reasons and evaluable:
        return Verdict(FAIL, reasons)
    return Verdict(NOT_EVALUABLE if reasons else PASS, reasons)


def _load_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError) as e:
        raise RunnerError(f"{path}: {e}") from e


def _time(text: str, where: str) -> dt.datetime:
    try:
        t = dt.datetime.fromisoformat(text.strip().replace("Z", "+00:00"))
    except ValueError as e:
        raise RunnerError(f"{where}: {text!r} is not a time") from e
    if t.tzinfo is None:
        raise RunnerError(f"{where}: {text!r} has no UTC offset")
    return t


def _list_values(cell: str) -> list[str]:
    """ROBIN writes lists into master.csv as `['a', 'b']`."""
    inner = cell.strip().removeprefix("[").removesuffix("]")
    return [v.strip().strip("'\"") for v in inner.split(",") if v.strip().strip("'\"")]


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    return h.hexdigest()


def case_dirs(results: Iterable[Path]) -> list[tuple[str, Path, str]]:
    """(run ID, case folder, suite error) for every case of the given suite or run folders."""
    found: list[tuple[str, Path, str]] = []
    for r in results:
        if (r / "suite.json").is_file():
            for c in _load_json(r / "suite.json").get("cases", []):
                found.append((str(c["run_id"]), r / str(c["run_id"]), str(c.get("error", ""))))
        elif (r / "runner.json").is_file():
            rec = _load_json(r / "runner.json")
            found.append((str(rec.get("sample_id", r.name)), r, ""))
        else:
            raise RunnerError(f"{r}: neither a suite folder (suite.json) nor a run (runner.json)")
    ids = [f[0] for f in found]
    twice = sorted({i for i in ids if ids.count(i) > 1})
    if twice:
        raise RunnerError(f"run ID(s) in more than one result: {', '.join(twice)}")
    return found


def _svt01(case: Path) -> Verdict:
    path = case / "plan.json"
    if not path.is_file():
        return Verdict(FAIL, ["no plan.json"])
    plan = _load_json(path)
    reasons = []
    if plan.get("timing") != "reads":
        reasons.append(f"timing is {plan.get('timing')!r}, not 'reads'")
    reasons += [f"plan note: {n}" for n in plan.get("notes", [])]
    if not plan.get("chunks"):
        reasons.append("no chunks")
    return _verdict(reasons)


def _svt02(rec: dict[str, Any], limits: Limits) -> Verdict:
    reasons = []
    if rec.get("status") != "ok":
        reasons.append(f"status {rec.get('status')}: {rec.get('error', '')}".rstrip(": "))
    placed, chunks = len(rec.get("placed", [])), int(rec.get("chunks", 0))
    if placed != chunks:
        reasons.append(f"{placed} of {chunks} chunks placed")
    lag = float(rec.get("max_lag_s", 0.0))
    if lag > limits.max_lag_s:
        reasons.append(f"largest lag {lag:.1f} s > {limits.max_lag_s:g} s")
    return _verdict(reasons)


def _score_file(sample: Path, name: str) -> Path | None:
    for p in sample.iterdir():
        if p.is_file() and p.name.lower() == name.lower():
            return p
    return None


def _master(sample: Path, t0: dt.datetime, tol: float) -> tuple[list[str], bool | None]:
    path = sample / "master.csv"
    if not path.is_file():
        return ["no master.csv"], None
    with path.open(newline="") as f:
        rows = list(csv.DictReader(f))
    if not rows or "run_time" not in rows[0]:
        return ["master.csv has no run_time"], None
    times = sorted({v for r in rows for v in _list_values(r.get("run_time") or "")})
    panels = sorted({v for r in rows for v in _list_values(r.get("analysis_panel") or "")})
    reasons = []
    matches: bool | None = None
    if len(times) != 1:
        reasons.append(f"run_time has {len(times)} values: {times}")
    else:
        matches = abs((_time(times[0], str(path)) - t0).total_seconds()) <= tol
        if not matches:
            reasons.append(f"run_time {times[0]} is not T0 {t0.isoformat()}")
    if len(panels) != 1:
        reasons.append(f"analysis_panel has {len(panels)} values: {panels}")
    return reasons, matches


def _scores(sample: Path) -> tuple[list[str], list[int]]:
    """Missing or empty score files, and every classifier timestamp (epoch ms)."""
    reasons: list[str] = []
    stamps: list[int] = []
    for name in SCORE_FILES:
        path = _score_file(sample, name)
        if path is None:
            reasons.append(f"no {name}")
            continue
        with path.open(newline="") as f:
            rows = list(csv.DictReader(f))
        if not rows:
            reasons.append(f"{name} has no rows")
            continue
        key = next((k for k in rows[0] if k and k.lower() == "timestamp"), None)
        if key is None:
            reasons.append(f"{name} has no timestamp column")
            continue
        try:
            stamps += [int(float(r[key])) for r in rows]
        except (TypeError, ValueError):
            reasons.append(f"{name}: a timestamp is not a number")
    return reasons, stamps


def _svt07(stamps: list[int], t0: dt.datetime, end: dt.datetime, tol: float) -> Verdict:
    if not stamps:
        return Verdict(NOT_EVALUABLE, ["no classifier updates"])
    lo, hi = (t0.timestamp() - tol) * 1000, (end.timestamp() + tol) * 1000
    out = [s for s in stamps if not lo <= s <= hi]
    if not out:
        return Verdict(PASS)
    first = dt.datetime.fromtimestamp(out[0] / 1000, dt.UTC).isoformat()
    return Verdict(FAIL, [f"{len(out)} classifier update(s) outside [T0, finished], e.g. {first}"])


def _svt09(case: Path, rec: dict[str, Any], exporter_sha256: str | None) -> Verdict:
    exports = rec.get("exports", [])
    if not exports:
        return Verdict(FAIL, ["no batman_export.json"])
    reasons = []
    for e in exports:
        path = case / e
        if not path.is_file():
            reasons.append(f"{e} is missing")
            continue
        x = _load_json(path)
        if x.get("schema") != EXPORT_SCHEMA:
            reasons.append(f"{e}: schema {x.get('schema')!r}")
        version = str((x.get("robin") or {}).get("version") or "")
        if not version or version not in str(rec.get("robin_version", "")):
            reasons.append(
                f"{e}: ROBIN version {version or 'none'} is not runner.json's "
                f"{rec.get('robin_version', '')!r}"
            )
        assets = (x.get("robin") or {}).get("assets") or {}
        rows = assets.get("assets") or []
        if not assets.get("checked") or not rows:
            reasons.append(f"{e}: model assets were not hashed")
        reasons += [
            f"{e}: asset {a.get('key')} is {a.get('status')}"
            for a in rows
            if a.get("status") != "ok"
        ]
        if exporter_sha256 is not None and x.get("exporter_sha256") != exporter_sha256:
            reasons.append(f"{e}: written by another exporter")
        reasons += _sources(path.parent, x.get("sources") or [], e)
    return _verdict(reasons)


def _sources(sample: Path, sources: list[dict[str, Any]], where: str) -> list[str]:
    """Recorded input files that are missing or have changed since the export."""
    reasons = []
    for s in sources:
        path = Path(str(s.get("path", "")))
        if not path.is_file():
            path = sample / str(s.get("name", ""))
        if not path.is_file():
            reasons.append(f"{where}: source {s.get('name')} not found")
        elif _sha256(path) != s.get("sha256"):
            reasons.append(f"{where}: source {s.get('name')} changed since the export")
    return reasons


def _svt10(profile: dict[str, Any] | None, limits: Limits) -> Verdict:
    if not profile:
        return Verdict(NOT_EVALUABLE, ["no resource profile"])
    other = float(profile.get("other_cpu_mean", 0.0))
    if other >= limits.max_other_cpu:
        return Verdict(
            FAIL, [f"other load {other:.2f} cores ≥ {limits.max_other_cpu:g}: repeat the case"]
        )
    return Verdict(PASS)


def _normalised_args(args: list[str], case: Path) -> list[str]:
    """ROBIN's arguments with this case's own folders replaced."""
    out = []
    for a in args:
        p = Path(a)
        out.append(
            f"<{p.name}>" if p.name in {"watch", "robin"} and p.parent.name == case.name else a
        )
    return out


def check_run(
    run_id: str, case: Path, error: str, limits: Limits, exporter: str | None
) -> RunCheck:
    """The per-run cases: SVT-01, 02, 03, 07, 09 and 10."""
    check = RunCheck(run_id=run_id, case_dir=str(case), error=error)
    if not (case / "runner.json").is_file():
        why = error or "no runner.json"
        check.status = "failed"
        for c in ("SVT-01", "SVT-02", "SVT-03", "SVT-07", "SVT-09", "SVT-10"):
            check.verdicts[c] = Verdict(FAIL if c != "SVT-10" else NOT_EVALUABLE, [why])
        check.verdicts["SVT-01"] = (
            _svt01(case) if (case / "plan.json").is_file() else Verdict(FAIL, [why])
        )
        return check
    rec = _load_json(case / "runner.json")
    check.status = str(rec.get("status", ""))
    check.error = str(rec.get("error", "")) or error
    check.chunks = int(rec.get("chunks", 0))
    check.placed = len(rec.get("placed", []))
    check.max_lag_s = float(rec.get("max_lag_s", 0.0))
    check.t0 = str(rec.get("t0", ""))
    check.sample_dirs = [str(s) for s in rec.get("sample_dirs", [])]
    check.robin_version = str(rec.get("robin_version", ""))
    check.runner_version = str(rec.get("runner_version", ""))
    check.robin_args = _normalised_args([str(a) for a in rec.get("robin_command", [])], case)
    check.profile = rec.get("profile")
    check.verdicts["SVT-01"] = _svt01(case)
    check.verdicts["SVT-02"] = _svt02(rec, limits)
    tol = limits.time_tolerance_s
    expected = f"robin/{rec.get('sample_id', run_id)}"
    if not check.t0:
        reason = "the replay never started (no T0)"
        for c in ("SVT-03", "SVT-07"):
            check.verdicts[c] = Verdict(FAIL, [reason])
    elif check.sample_dirs != [expected]:
        reason = f"sample folders {check.sample_dirs or 'none'}, expected [{expected}]"
        check.verdicts["SVT-03"] = Verdict(FAIL, [reason])
        check.verdicts["SVT-07"] = Verdict(NOT_EVALUABLE, [reason])
    else:
        t0 = _time(check.t0, "runner.json t0")
        sample = case / expected
        master, check.run_time_matches = _master(sample, t0, tol)
        missing, stamps = _scores(sample)
        check.score_files = len(SCORE_FILES) - sum(
            1 for m in missing if m.startswith("no ") and m.endswith(".csv")
        )
        check.verdicts["SVT-03"] = _verdict(master + missing)
        end = _time(str(rec.get("finished") or check.t0), "runner.json finished")
        check.verdicts["SVT-07"] = _svt07(stamps, t0, end, tol)
    check.verdicts["SVT-09"] = _svt09(case, rec, exporter)
    check.export = (
        "ok"
        if check.verdicts["SVT-09"].verdict == PASS
        else ("none" if not rec.get("exports") else "failed")
    )
    check.verdicts["SVT-10"] = _svt10(check.profile, limits)
    return check


def read_runs(validation: Path) -> list[dict[str, str]]:
    """`runs.csv` of a `batman validate` output folder."""
    path = validation / "runs.csv"
    try:
        with path.open(newline="") as f:
            rows = list(csv.DictReader(f))
    except OSError as e:
        raise RunnerError(f"{path}: {e}") from e
    need = {"run_id", "timepoint", "called_family", "outcome", "snapshot_id", "excluded"}
    if rows and not need <= set(rows[0]):
        raise RunnerError(f"{path}: not batman's runs.csv (missing {sorted(need - set(rows[0]))})")
    return rows


def _by_run(rows: list[dict[str, str]]) -> dict[str, list[dict[str, str]]]:
    out: dict[str, list[dict[str, str]]] = {}
    for r in rows:
        out.setdefault(r["run_id"], []).append(r)
    return out


def _timepoints(rows: list[dict[str, str]]) -> list[str]:
    seen: list[str] = []
    for r in rows:
        if r["timepoint"] and r["timepoint"] not in seen:
            seen.append(r["timepoint"])
    return seen


def _svt04(rows: list[dict[str, str]], tps: list[str]) -> Verdict:
    if not rows:
        return Verdict(FAIL, ["not in the validation"])
    excluded = [r["excluded"] for r in rows if r["excluded"]]
    if excluded:
        return Verdict(FAIL, [f"excluded: {e}" for e in excluded])
    have = {r["timepoint"] for r in rows if r["snapshot_id"]}
    return _verdict([f"no snapshot at {tp}" for tp in tps if tp not in have])


def _svt05(rows: list[dict[str, str]]) -> Verdict:
    if not rows or any(r["excluded"] for r in rows):
        return Verdict(NOT_EVALUABLE, ["not scored (see SVT-04)"])
    return _verdict(
        [
            f"{r['timepoint']}: WRONG, called {r['called_family']}"
            for r in rows
            if r["outcome"] == "WRONG"
        ]
    )


def _called(rows: list[dict[str, str]]) -> dict[str, str]:
    return {r["timepoint"]: r["called_family"] for r in rows if r["outcome"] in CALLED}


def _svt06(a: list[dict[str, str]], b: list[dict[str, str]]) -> Verdict:
    ca, cb = _called(a), _called(b)
    both = [tp for tp in ca if tp in cb]
    if not both:
        return Verdict(NOT_EVALUABLE, ["no time point at which both replicates are called"])
    return _verdict([f"{tp}: {ca[tp]} and {cb[tp]}" for tp in both if ca[tp] != cb[tp]])


def _svt11(rows: list[dict[str, str]]) -> Verdict:
    if not rows or any(r["excluded"] for r in rows):
        return Verdict(NOT_EVALUABLE, ["not scored (see SVT-04)"])
    v = _svt05(rows)
    v.reasons += [f"{r['timepoint']}: {r['outcome']}" for r in rows if r["outcome"] != "WRONG"]
    return v


def _cohort(v: Verification, rows: list[dict[str, str]]) -> None:
    """SVT-04, 05, 06 and 11 from `runs.csv`, and the outcome tables."""
    runs = _by_run(rows)
    tps = _timepoints(rows)
    ids = [r.run_id for r in v.runs]
    v.unmatched = sorted(set(runs) - set(ids))
    for case in ("SVT-04", "SVT-05", "SVT-06", "SVT-11"):
        v.cohort[case] = {}
    for run_id in ids:
        mine = runs.get(run_id, [])
        v.cohort["SVT-04"][run_id] = _svt04(mine, tps)
        v.cohort["SVT-05"][run_id] = _svt05(mine)
        if SHORT.search(run_id):
            v.cohort["SVT-11"][run_id] = _svt11(mine)
        m = REPLICATE.match(run_id)
        if m and m["base"] in ids:
            v.cohort["SVT-06"][f"{m['base']} / {run_id}"] = _svt06(runs.get(m["base"], []), mine)
        v.calls[run_id] = {
            r["timepoint"]: (r["called_family"] if r["outcome"] in CALLED else r["outcome"])
            for r in mine
            if r["timepoint"]
        }
    for tp in tps:
        counts = dict.fromkeys(OUTCOMES, 0)
        for r in rows:
            if r["timepoint"] == tp and r["run_id"] in ids and r["outcome"] in counts:
                counts[r["outcome"]] += 1
        v.outcomes[tp] = counts


def _consistency(runs: list[RunCheck]) -> Verdict:
    done = [r for r in runs if r.robin_version or r.robin_args]
    reasons = []
    for label, values in (
        ("ROBIN versions", {r.robin_version for r in done}),
        ("ROBIN arguments", {" ".join(r.robin_args) for r in done}),
        ("robin-runner versions", {r.runner_version for r in done}),
    ):
        if len(values) > 1:
            reasons.append(f"{len(values)} {label}: {sorted(values)}")
    if not done:
        return Verdict(NOT_EVALUABLE, ["no case started ROBIN"])
    return _verdict(reasons)


def _summarise(v: Verification) -> None:
    per_case: dict[str, list[Verdict]] = {c: [] for c in TITLES}
    for r in v.runs:
        for c, verdict in r.verdicts.items():
            per_case[c].append(verdict)
    for c, by in v.cohort.items():
        per_case[c] += by.values()
    for c, verdicts in per_case.items():
        v.summary[c] = {
            k: sum(1 for x in verdicts if x.verdict == k) for k in (PASS, FAIL, NOT_EVALUABLE)
        }
    counts = [n for c in v.summary.values() for n in (c[FAIL], c[NOT_EVALUABLE])]
    if any(c[FAIL] for c in v.summary.values()) or v.consistency.verdict == FAIL:
        v.automatic = FAIL
    elif any(counts) or v.validation is None:
        v.automatic = NOT_EVALUABLE
    v.overall = FAIL if v.automatic == FAIL else "incomplete"


def build(
    results: list[Path],
    *,
    validation: Path | None = None,
    exporter: Path | None = None,
    limits: Limits | None = None,
    now: dt.datetime | None = None,
) -> Verification:
    """Checks every case of `results` and, with `validation`, the cohort's results."""
    limits = limits or Limits()
    exporter_sha = _sha256(exporter) if exporter is not None else None
    v = Verification(
        generated=(now or dt.datetime.now(dt.UTC)).isoformat(timespec="seconds"),
        runner_version=__version__,
        results=[str(r) for r in results],
        validation=None if validation is None else str(validation),
        exporter_sha256=exporter_sha,
        limits=limits,
    )
    for run_id, case, error in case_dirs(results):
        v.runs.append(check_run(run_id, case, error, limits, exporter_sha))
    v.consistency = _consistency(v.runs)
    if validation is not None:
        _cohort(v, read_runs(validation))
    v.manual = [{"case": c, "step": s, "evidence": e, "result": "", "by": ""} for c, s, e in MANUAL]
    _summarise(v)
    return v


def _cell(text: object) -> str:
    return str(text).replace("|", "\\|").replace("\n", " ")


def _table(head: list[str], rows: Iterable[list[object]]) -> list[str]:
    lines = ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
    lines += ["| " + " | ".join(_cell(c) for c in row) + " |" for row in rows]
    return [*lines, ""]


def _reasons(title: str, items: Iterable[tuple[str, str, Verdict]]) -> list[str]:
    lines = [
        f"- **{case} {who}**: {v.verdict}. {'; '.join(v.reasons)}"
        for case, who, v in items
        if v.verdict != PASS
    ]
    return [title, "", *lines, ""] if lines else []


RUN_CASES = ("SVT-01", "SVT-02", "SVT-03", "SVT-07", "SVT-09", "SVT-10")


def render_markdown(v: Verification) -> str:
    """`verification.md`: the report's first draft, in the protocol's section order."""
    out = [
        "# System verification report: batman on ONT reference runs",
        "",
        f"Generated {v.generated} by robin-runner {v.runner_version} from "
        f"{', '.join(f'`{r}`' for r in v.results)}"
        + (f" and `{v.validation}`." if v.validation else "; no validation given."),
        "",
        f"**Automatic verdict: {v.automatic}. Overall: {v.overall}** "
        "(the manual steps of section 5 are open until the tester completes them).",
        "",
        "## 1. Summary",
        "",
    ]
    manual = {c for c, _, _ in MANUAL}
    out += _table(
        ["Case", "Title", "Pass", "Fail", "Not evaluable", "Manual steps"],
        [
            [c, t, s[PASS], s[FAIL], s[NOT_EVALUABLE], "open" if c in manual else ""]
            for c, t in TITLES.items()
            if (s := v.summary.get(c, {PASS: 0, FAIL: 0, NOT_EVALUABLE: 0}))
        ],
    )
    out += [
        "## 2. Configuration",
        "",
        "Fill in the configuration table of the protocol (section 2).",
        "",
    ]
    first = next((r for r in v.runs if r.robin_version), None)
    out += _table(
        ["Item", "Value"],
        [
            ["ROBIN version (runner.json)", first.robin_version if first else ""],
            ["ROBIN arguments", " ".join(first.robin_args) if first else ""],
            ["robin-runner version (cases)", first.runner_version if first else ""],
            ["Exporter SHA-256", v.exporter_sha256 or "not given (--exporter)"],
            [
                "Consistent across cases",
                ". ".join([v.consistency.verdict, *v.consistency.reasons]),
            ],
        ],
    )
    out += ["## 3. Cases by run", ""]
    out += _table(
        [
            "Run ID",
            "Status",
            "Chunks",
            "Largest lag (s)",
            "Sample folder",
            "T0 = run_time",
            "Score files",
            "Export",
            "Other load (cores)",
            "SVT-01, 02, 03, 07, 09, 10",
        ],
        [
            [
                r.run_id,
                r.status,
                f"{r.placed} of {r.chunks}",
                "" if r.max_lag_s is None else f"{r.max_lag_s:.1f}",
                ", ".join(r.sample_dirs),
                {True: "yes", False: "no", None: ""}[r.run_time_matches],
                f"{r.score_files} of {len(SCORE_FILES)}",
                r.export,
                f"{r.profile['other_cpu_mean']:.2f}" if r.profile else "",
                ", ".join(r.verdicts[c].verdict for c in RUN_CASES),
            ]
            for r in v.runs
        ],
    )
    out += _reasons(
        "Verdicts other than pass:",
        ((c, r.run_id, r.verdicts[c]) for r in v.runs for c in RUN_CASES),
    )
    out += ["## 4. Results against the known diagnoses", ""]
    if v.validation is None:
        out += ["No `--validation` folder given: SVT-04, 05, 06 and 11 are not evaluated.", ""]
    else:
        out += ["Outcomes per time point (runs of this report):", ""]
        out += _table(
            ["Time point", *OUTCOMES, "Called"],
            [
                [tp, *c.values(), f"{sum(c[o] for o in CALLED)} of {sum(c.values())}"]
                for tp, c in v.outcomes.items()
            ],
        )
        tps = list(v.outcomes)
        out += ["Called family (or no-call state) per run:", ""]
        out += _table(
            ["Run ID", *tps], [[i, *(c.get(tp, "") for tp in tps)] for i, c in v.calls.items()]
        )
        out += _table(
            ["Case", "Subject", "Verdict", "Detail"],
            [
                [c, who, x.verdict, "; ".join(x.reasons)]
                for c, by in v.cohort.items()
                for who, x in by.items()
            ],
        )
        if v.unmatched:
            out += [f"In the validation but not in these results: {', '.join(v.unmatched)}.", ""]
    out += ["Resource profile (SVT-10):", ""]
    out += _table(
        [
            "Run ID",
            "ROBIN CPU mean",
            "ROBIN CPU peak",
            "ROBIN memory peak (GiB)",
            "Other load mean",
            "Machine cores",
        ],
        [
            [
                r.run_id,
                f"{p['robin_cpu_mean']:.2f}",
                f"{p['robin_cpu_peak']:.2f}",
                f"{p['robin_rss_peak_gib']:.2f}",
                f"{p['other_cpu_mean']:.2f}",
                p.get("cpu_cores", ""),
            ]
            for r in v.runs
            if (p := r.profile)
        ],
    )
    out += ["## 5. Manual steps", ""]
    out += _table(
        ["Case", "Step", "Evidence", "Result", "By, date"],
        [[m["case"], m["step"], m["evidence"], "", ""] for m in v.manual],
    )
    out += [
        "## 6. Deviations, problem reports and conclusion",
        "",
        "Deviations (what, why, effect, accepted by), problem reports with links, the "
        "limitations of the data and the conclusion: to be written by the tester.",
        "",
        "## Sign-off",
        "",
    ]
    out += _table(
        ["Role", "Name", "Signature", "Date"],
        [
            ["Tester", "", "", ""],
            ["Reviewer (not the tester)", "", "", ""],
            ["Approver (quality)", "", "", ""],
        ],
    )
    return "\n".join(out).rstrip() + "\n"


def write(v: Verification, out_dir: Path) -> None:
    """Writes `verification.json` and `verification.md` into a new or empty folder."""
    if out_dir.exists() and any(out_dir.iterdir()):
        raise RunnerError(f"{out_dir}: the report folder must be new or empty")
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "verification.json").write_text(json.dumps(asdict(v), indent=2) + "\n")
    (out_dir / "verification.md").write_text(render_markdown(v))
