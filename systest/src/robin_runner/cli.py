# SPDX-License-Identifier: AGPL-3.0-or-later
"""Command line: `robin-runner plan | replay | run | suite | fetch | cohort | report`."""

from __future__ import annotations

import argparse
import datetime as dt
import shlex
import sys
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

from robin_runner import __version__
from robin_runner.bam import parse_time
from robin_runner.errors import RunnerError
from robin_runner.fetch import Source, download, find_runs, read_text, s3_lister, select
from robin_runner.plan import Plan, scan
from robin_runner.replay import Placed, replay
from robin_runner.robin import DEFAULT_WORKFLOW, RobinConfig
from robin_runner.runner import RunOptions, Truth, run
from robin_runner.suite import join_cohorts, load, run_suite
from robin_runner.verification import Limits, build, write


def _plan_from(source: Path, args: argparse.Namespace) -> Plan:
    if source.is_file():
        return Plan.from_json(source.read_text(), where=str(source))
    start: dt.datetime | None = None
    if args.run_start:
        start = parse_time(args.run_start, where="--run-start")
    return scan(source, pass_only=args.pass_only, max_hours=args.max_hours, run_start=start)


def _say(message: str) -> None:
    print(message, file=sys.stderr, flush=True)


def _progress(total: int) -> Callable[[Placed], None]:
    def show(p: Placed) -> None:
        _say(
            f"  {p.placed_s / 60:8.1f} min  {p.path}  ({p.reads} reads, due {p.due_s / 60:.1f} min)"
        )

    _say(f"replaying {total} chunks")
    return show


def _fetch(args: argparse.Namespace) -> int:
    source = Source.parse(args.source)
    ls = s3_lister(source)
    runs = find_runs(ls, source.prefix)
    if not runs:
        raise RunnerError(f"no MinKNOW run (a folder with bam_pass/) below {args.source}")
    if args.list:
        for r in runs:
            print(f"s3://{source.bucket}/{r}")
        return 0
    if len(runs) > 1:
        names = "\n  ".join(f"s3://{source.bucket}/{r}" for r in runs)
        raise RunnerError(f"{len(runs)} runs below {args.source}; pick one:\n  {names}")
    sel = select(
        ls,
        runs[0],
        args.hours,
        margin=args.margin,
        with_fail=args.with_fail,
        with_index=args.with_index,
        read=read_text(source),
    )
    _say(
        f"{runs[0]}: run of {sel.run_hours} h; the first {args.hours:g} h hold "
        f"{sel.share:.1%} of its passed reads: {len(sel.files)} files, {sel.size / 2**30:.1f} GiB"
    )
    if args.dry_run:
        for k, s in sel.files:
            print(f"{s / 2**20:9.1f} MiB  {k}")
        return 0
    if args.out_dir is None:
        raise RunnerError("give an output folder")
    got = download(source, sel, args.out_dir, say=_say)
    _say(
        f"done: {got / 2**30:.1f} GiB into {args.out_dir}; next: "
        f"robin-runner plan {args.out_dir} --pass-only --max-hours {args.hours:g}"
    )
    return 0


def _source_options(p: argparse.ArgumentParser) -> None:
    p.add_argument(
        "source", type=Path, help="finished run folder (BAMs found recursively) or plan.json"
    )
    p.add_argument(
        "--pass-only", action="store_true", help="leave out BAMs under fail/ or bam_fail/"
    )
    p.add_argument("--max-hours", type=float, help="replay only the first HOURS of the run")
    p.add_argument(
        "--run-start", help="sequencing start (ISO 8601 with offset) if the BAMs have no @RG DT"
    )


def _parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        prog="robin-runner",
        description=(
            "Replay a finished nanopore run in real time into ROBIN, for batman's system tests."
        ),
    )
    ap.add_argument("--version", action="version", version=f"robin-runner {__version__}")
    sub = ap.add_subparsers(dest="command", required=True)

    p = sub.add_parser("plan", help="time each BAM chunk of a finished run; write the plan as JSON")
    _source_options(p)
    p.add_argument("-o", "--out", type=Path, help="write the plan here (default: standard output)")

    p = sub.add_parser("replay", help="replay a run into a watch folder, without ROBIN")
    _source_options(p)
    p.add_argument("watch_dir", type=Path, help="new or empty folder to write the chunks into")
    p.add_argument("--sample-id", required=True, help="sample ID written into the read groups (LB)")
    p.add_argument(
        "--speed", type=float, default=1.0, help="replay speed; 1 is real time (default)"
    )

    p = sub.add_parser("run", help="start ROBIN on a watch folder and replay a run into it")
    _source_options(p)
    p.add_argument("out_dir", type=Path, help="new or empty output folder")
    p.add_argument("--sample-id", required=True, help="sample ID for this simulated run (LB)")
    p.add_argument(
        "--speed", type=float, default=1.0, help="replay speed; 1 is real time (default)"
    )
    p.add_argument(
        "--robin",
        default="robin",
        help="command that runs the ROBIN fork's CLI (default: robin), "
        "e.g. 'conda run --no-capture-output -n robin-fork robin'",
    )
    p.add_argument(
        "--workflow", default=DEFAULT_WORKFLOW, help=f"ROBIN workflow (default: {DEFAULT_WORKFLOW})"
    )
    p.add_argument("--target-panel", default="rCNS2", help="ROBIN target panel (default: rCNS2)")
    p.add_argument("--center", default="batman-systest", help="ROBIN centre ID")
    p.add_argument("--reference", type=Path, help="reference FASTA for ROBIN")
    p.add_argument(
        "--robin-arg",
        action="append",
        default=[],
        metavar="ARG",
        help="further 'robin workflow' argument (repeatable), e.g. --robin-arg=--no-use-ray",
    )
    p.add_argument(
        "--warmup",
        type=float,
        default=60.0,
        help="seconds ROBIN gets to start before T0 (default 60)",
    )
    p.add_argument(
        "--quiet-minutes",
        type=float,
        default=10.0,
        help="ROBIN counts as finished after this long without new output (default 10)",
    )
    p.add_argument(
        "--settle-hours", type=float, default=6.0, help="longest wait for that (default 6)"
    )
    p.add_argument("--export", type=Path, help="batman's robin_export.py, run on the sample folder")
    p.add_argument(
        "--python",
        default=sys.executable,
        help="Python that runs the exporter, ROBIN's (default: this one)",
    )
    p.add_argument("--family", help="known WHO CNS5 family: write cohort.csv for batman validate")
    p.add_argument("--type", dest="cns5_type", default="", help="known WHO CNS5 type")
    p.add_argument(
        "--mgmt", default="", choices=["", "methylated", "unmethylated"], help="known MGMT status"
    )
    p.add_argument("--run-id", help="run ID in cohort.csv (default: the sample ID)")
    p.add_argument(
        "--profile-interval",
        type=float,
        default=5.0,
        help="seconds between resource samples of ROBIN and the machine; 0 = off (default 5)",
    )

    p = sub.add_parser(
        "fetch", help="download only the first hours of a public MinKNOW run (no login)"
    )
    p.add_argument(
        "source",
        help="run folder, or a folder above it: s3://ont-open-data/<dataset>/<run>/ "
        "or https://<bucket>.s3.amazonaws.com/<prefix>",
    )
    p.add_argument("out_dir", type=Path, nargs="?", help="where to put the run (not with --list)")
    p.add_argument("--hours", type=float, default=2.0, help="hours of the run to fetch (default 2)")
    p.add_argument("--margin", type=float, default=0.1, help="extra share of chunks (default 0.1)")
    p.add_argument("--with-fail", action="store_true", help="also fetch bam_fail")
    p.add_argument("--with-index", action="store_true", help="also fetch the .bai indexes")
    p.add_argument("--dry-run", action="store_true", help="show what would be fetched")
    p.add_argument("--list", action="store_true", help="list the runs below SOURCE and stop")

    p = sub.add_parser("suite", help="run every case of a suite file; write a cohort for batman")
    p.add_argument("suite", type=Path, help="suite file (TOML): ROBIN, replay settings and cases")
    p.add_argument("out_dir", type=Path, help="new or empty output folder")

    _verification_parsers(sub)
    return ap


def _verification_parsers(sub: Any) -> None:
    """`cohort` and `report`."""
    p = sub.add_parser(
        "cohort", help="join the cohort.csv of suite or run folders into one for batman validate"
    )
    p.add_argument("results", type=Path, nargs="+", help="suite or run output folders")
    p.add_argument("-o", "--out", type=Path, required=True, help="the joined cohort.csv (new)")
    p = sub.add_parser(
        "report", help="decide the protocol's automatic verdicts; write the verification report"
    )
    p.add_argument("results", type=Path, nargs="+", help="suite or run output folders")
    p.add_argument("--validation", type=Path, help="batman validate's output folder on them")
    p.add_argument("--exporter", type=Path, help="the robin_export.py the suites ran")
    p.add_argument(
        "--max-lag", type=float, default=60.0, help="largest replay lag, seconds (default 60)"
    )
    p.add_argument(
        "--max-other-load",
        type=float,
        default=1.0,
        help="mean other load for a valid case, cores (default 1)",
    )
    p.add_argument("-o", "--out", type=Path, required=True, help="new or empty report folder")


def _cohort(args: argparse.Namespace) -> int:
    n = join_cohorts(args.results, args.out)
    _say(f"{n} runs in {args.out}; next: batman validate --cohort {args.out} ...")
    return 0


def _report(args: argparse.Namespace) -> int:
    v = build(
        args.results,
        validation=args.validation,
        exporter=args.exporter,
        limits=Limits(max_lag_s=args.max_lag, max_other_cpu=args.max_other_load),
    )
    write(v, args.out)
    failed = [c for c, s in v.summary.items() if s["fail"]]
    _say(
        f"automatic verdict: {v.automatic}"
        + (f" ({', '.join(failed)} failed)" if failed else "")
        + f"; overall: {v.overall}; see {args.out / 'verification.md'}"
    )
    return 1 if v.automatic == "fail" else 0


def _suite(args: argparse.Namespace) -> int:
    suite = run_suite(load(args.suite), args.out_dir, say=_say)
    _say(
        f"done: {len(suite.cases) - suite.failed} of {len(suite.cases)} cases finished; "
        f"next: batman validate --cohort {args.out_dir / 'cohort.csv'} ..."
    )
    return 1 if suite.failed else 0


def _planned(args: argparse.Namespace) -> int:
    plan = _plan_from(args.source, args)
    for note in plan.notes:
        _say(f"note: {note}")
    if args.command == "plan":
        if args.out:
            args.out.write_text(plan.to_json())
        else:
            sys.stdout.write(plan.to_json())
        _say(f"{len(plan.chunks)} chunks over {plan.duration_s / 3600:.2f} h ({plan.timing})")
        return 0
    if args.command == "replay":
        result = replay(
            plan,
            args.watch_dir,
            sample_id=args.sample_id,
            speed=args.speed,
            on_placed=_progress(len(plan.chunks)),
        )
        _say(f"done: T0 {result.t0}, largest lag {result.max_lag_s:.1f} s")
        return 0
    truth = Truth(args.family, args.cns5_type, args.mgmt) if args.family else None
    record = run(
        plan,
        RobinConfig(
            command=shlex.split(args.robin),
            workflow=args.workflow,
            target_panel=args.target_panel,
            center=args.center,
            reference=args.reference,
            extra=args.robin_arg,
        ),
        RunOptions(
            out_dir=args.out_dir,
            sample_id=args.sample_id,
            speed=args.speed,
            warmup_s=args.warmup,
            quiet_s=args.quiet_minutes * 60.0,
            settle_timeout_s=args.settle_hours * 3600.0,
            export=args.export,
            python=shlex.split(args.python),
            truth=truth,
            run_id=args.run_id,
            profile_interval_s=args.profile_interval,
        ),
    )
    _say(
        f"done: {record.chunks} chunks, T0 {record.t0}, sample folder(s) "
        f"{', '.join(record.sample_dirs)}; see {args.out_dir / 'runner.json'}"
    )
    if record.profile:
        p = record.profile
        _say(
            f"ROBIN: {p['robin_cpu_mean']:.1f} cores on average "
            f"(peak {p['robin_cpu_peak']:.1f}), "
            f"{p['robin_rss_peak_gib']:.1f} GiB peak; other load {p['other_cpu_mean']:.1f} "
            f"cores on average (peak {p['other_cpu_peak']:.1f}) of {p['cpu_cores']}"
        )
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    """Runs the command line; returns the exit code."""
    args = _parser().parse_args(argv)
    commands = {"suite": _suite, "fetch": _fetch, "cohort": _cohort, "report": _report}
    try:
        return commands.get(args.command, _planned)(args)
    except RunnerError as e:
        _say(f"error: {e}")
        return 1
    except KeyboardInterrupt:
        _say("interrupted; ROBIN stopped")
        return 130
