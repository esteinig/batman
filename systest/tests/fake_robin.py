# SPDX-License-Identifier: AGPL-3.0-or-later
"""Stand-in for `robin`: watches a folder like `robin workflow` and records what it saw.

`--version` prints a version. `workflow <watch> --work-dir <work> ...` polls the watch folder;
for each new `*.bam` it reads the read group, then appends to `<work>/<LB>/seen.csv`
(`path,DT,LB,first st`), writes `master.csv` with ROBIN's `run_time` column, and appends one row
(stamped with the wall clock) to each of the four classifier score files. It exits 0 on
SIGINT. With FAKE_ROBIN_EXIT set it exits at once with that code, as ROBIN does without the
research-use acknowledgment.
"""

from __future__ import annotations

import os
import signal
import subprocess
import sys
import time
from pathlib import Path

import pysam

SCORES = ("sturgeon_scores.csv", "NanoDX_scores.csv", "PanNanoDX_scores.csv")

if "--version" in sys.argv:
    print("robin, version 0.6.0-fake")
    raise SystemExit(0)

if os.environ.get("FAKE_ROBIN_EXIT"):
    print("Acknowledgment interrupted. Exiting.", flush=True)
    raise SystemExit(int(os.environ["FAKE_ROBIN_EXIT"]))

args = sys.argv[1:]
assert args[0] == "workflow", args
watch = Path(args[1])
work = Path(args[args.index("--work-dir") + 1])
assert "--no-gui" in args
state = {"running": True}


def stop(*_: object) -> None:
    state["running"] = False


signal.signal(signal.SIGINT, stop)
# An analysis worker in ROBIN's process tree, busy enough for the profiler to see.
worker = subprocess.Popen(
    [sys.executable, "-c", "import time\nwhile True:\n    sum(range(10000)); time.sleep(0.001)"]
)
print(f"watching {watch}", flush=True)
seen: set[Path] = set()
while state["running"]:
    for bam in sorted(watch.rglob("*.bam")) if watch.exists() else []:
        if bam in seen:
            continue
        seen.add(bam)
        with pysam.AlignmentFile(str(bam), "rb", check_sq=False) as f:
            rg = f.header.to_dict()["RG"][0]
            first = next(f.fetch(until_eof=True))
            st = first.get_tag("st") if first.has_tag("st") else ""
        sample = work / rg["LB"]
        sample.mkdir(parents=True, exist_ok=True)
        with (sample / "seen.csv").open("a") as out:
            out.write(f"{bam.relative_to(watch).as_posix()},{rg['DT']},{rg['LB']},{st}\n")
        (sample / "master.csv").write_text(f"run_time,analysis_panel\n['{rg['DT']}'],['rCNS2']\n")
        now = int(time.time() * 1000)
        for name in SCORES:
            path = sample / name
            new = not path.exists()
            with path.open("a") as out:
                out.write("timestamp,GBM_IDHwt,A_IDH,number_probes\n" if new else "")
                out.write(f"{now},0.9,0.1,{len(seen) * 1000}\n")
        path = sample / "random_forest_scores.csv"
        new = not path.exists()
        with path.open("a") as out:
            out.write("timestamp,GBM,A_IDH\n" if new else "")
            out.write(f"{now},0.9,0.1\n")
        print(f"processed {bam.name}", flush=True)
    time.sleep(0.05)
worker.terminate()
worker.wait()
print("stopped", flush=True)
