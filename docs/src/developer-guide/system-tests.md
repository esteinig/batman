# System tests: simulated ROBIN runs

Unit and integration tests check batman against synthetic ROBIN files written to match the ROBIN
0.6.0 source. The system test layer checks the whole chain on real data. A finished nanopore
run is replayed in real time into a running ROBIN, typically the laboratory's ROBIN fork. ROBIN
analyses the replay as if it were live, and batman then reads ROBIN's output at its time points
and scores it against the known diagnosis (`batman validate`).

The tool is `robin-runner`, in `systest/`. It is test tooling and not part of the device
software. It runs in ROBIN's Python environment, where its one dependency, pysam, is already
installed.

```text
finished run ──▶ plan ──▶ replay (real time, retimed to now) ──▶ watch/ ──▶ ROBIN fork ──▶ robin/<sample>
 (MinKNOW BAMs)    when each chunk was due                         robin workflow --no-gui      │
                                                                                                  ▼
                                    cohort.csv (known diagnosis) ──▶ batman validate ◀── batman_export.json
```

## How a run is replayed

| Step | What happens |
|---|---|
| Plan | Every `*.bam` under the run folder is read. A chunk is due when its last read ended (`st` + `du`), measured from the sequencing start in the read group `DT`. If any BAM has no read times, file modification times are used instead and the plan says so. Optional: only `pass` chunks, only the first N hours |
| Start ROBIN | `robin workflow <watch> --work-dir <out>/robin --workflow mgmt,cnv,fusion,target,sturgeon,nanodx,pannanodx,random_forest --target-panel rCNS2 --no-gui`, plus any options you add. ROBIN gets a warm-up (60 s by default) before the clock starts |
| Replay | Replay start is the new sequencing start (T0). Each chunk is copied into the watch folder when due, `offset / speed` after T0. In the copy, every read group gets `DT = T0` and `LB = <sample ID>`, and each read's `st` moves with the run. The chunk is written as `<name>.part` and then renamed, so ROBIN never reads a half-written BAM |
| Settle | After the last chunk, the runner waits until ROBIN's output has been quiet for 10 minutes (by default), then stops ROBIN as Ctrl-C would |
| Export | Optionally, batman's `robin_export.py` runs on the sample folder, writing `batman_export.json` |
| Profile | Every 5 s (by default) the runner samples ROBIN's whole process tree against the machine. That is CPU in cores, resident memory and disk I/O, in total and per group, alongside total CPU, memory and load average. The rest of the machine, minus ROBIN, is the other load |
| Record | `runner.json` records the source run, T0, speed and ROBIN's command and version. It also has each chunk's due and actual time, the largest lag, ROBIN's exit code and the sample folders. With a known diagnosis, `cohort.csv` is written for `batman validate` |

Because T0 is the replay start, ROBIN's `master.csv` reports the new start, its classifier
timestamps are wall-clock time, and its files are written in real time. batman's snapshots at
30m, 2h, 24h and so on therefore see what a live run would have shown at those times. A new
sample ID keeps the replay apart from the original run in ROBIN's work folder.

## Resource profile

The profile shows how much of the machine ROBIN's analyses take while a run is going, and how
much else was competing with them. It helps size the analysis machine, and it explains a slow
call: was ROBIN busy, or was something else?

| File | Content |
|---|---|
| `profile.csv` | One row per sample: phase (`warmup`, `replay`, `settle`), ROBIN's CPU in cores, memory (GiB), process count and cumulative read/write (MiB), the machine's CPU in cores, memory in use and 1-minute load, and the other load (machine minus ROBIN) |
| `profile_groups.csv` | One row per sample and group: CPU, memory and process count |
| `runner.json` → `profile` | Means and peaks: ROBIN's CPU and memory, the other load, ROBIN's share of the machine's CPU, and the groups by mean CPU |

ROBIN's processes are its process tree plus anything in its session. Groups name what runs:

- Ray workers show their task, such as `ray::TypeProcessor.process`.
- `ray (idle workers)` covers workers with nothing to do.
- `ray (system)` covers Ray's own daemons.
- `robin (driver)` is ROBIN's main process.
- Any other process, such as samtools or modkit, is named by its executable.

Work done outside the tree counts as other load. An example is a Docker container started
through the Docker daemon.

Set the interval with `--profile-interval` (`profile_interval_s` in a suite), and use `0` to
turn the profiler off. The suite's `suite.json` repeats each case's means and peaks.

## Setting up the ROBIN fork

Install the fork pinned to a commit, in its own environment, and run the runner from that
environment:

```sh
conda env create -n robin-fork -f robin.yml                    # from the fork's checkout
conda run -n robin-fork pip install "git+https://github.com/<owner>/ROBIN@<commit>"
conda run -n robin-fork robin utils update-models              # ROBIN's models, as its docs say
conda run -n robin-fork pip install ./systest                  # robin-runner
batman exporter -o robin_export.py                             # the exporter of the batman build under test
```

ROBIN asks for a research-use acknowledgment when it starts. The runner never answers it for
you. Read ROBIN's disclaimer, then set `ROBIN_RESEARCH_ACK` yourself in the shell that runs the
runner. Without it, ROBIN exits at once and the runner reports that with the end of ROBIN's log.

## Running one case

```sh
robin-runner plan /data/runs/2025-03-04_GBM --pass-only -o plan.json          # check the timing first
robin-runner run plan.json out/SYS-001 --sample-id SYS-001 \
  --reference /refs/GCA_000001405.15_GRCh38_no_alt_analysis_set.fna \
  --export robin_export.py \
  --family "Glioblastoma, IDH-wildtype" --mgmt methylated
```

`--robin` gives the command that runs the fork. The default is `robin` on the PATH; another
example is `--robin "conda run --no-capture-output -n robin-fork robin"`. Further
`robin workflow` options go in `--robin-arg`, once per option.

`robin-runner replay` writes the chunks into a folder without starting ROBIN. Use it when ROBIN
is started some other way, for example with its GUI.

## Running a suite

A suite file lists the ROBIN to use, the replay settings and the cases. See
`systest/suite.example.toml`.

```sh
robin-runner suite systest/suite.example.toml out/
batman validate --cohort out/cohort.csv --rules rules.toml --labels labels.csv \
  --panel-bed rCNS2_panel_name_uniq.bed --lab lab.toml -o out/validation
```

The cases run one after another, each into `out/<run_id>/`. `out/cohort.csv` collects the
cases that finished and `out/suite.json` lists them all. A failed case is recorded and the suite
continues; the exit status is 1 if any case failed.

## Limits

- **Real time is the reference.** `--speed 2` halves the replay, but ROBIN's analyses take as
  long as they take, so faster replays call later relative to the data. They are for
  rehearsing the set-up, not for time-to-call figures or setting thresholds.
- **One run at a time.** Each case has ROBIN to itself; running cases in parallel would share
  ROBIN's CPUs and change the timing.
- **The quiet time is a heuristic.** A ROBIN that pauses for longer than `--quiet-minutes`
  between outputs is stopped early. Set it above the slowest analysis interval of your
  installation.
- **The reads are patient data.** The replay rewrites sample IDs and times, not the sequence.
  Keep the inputs and outputs on the laboratory's systems, and use run IDs (never patient
  identifiers) as sample IDs.
- **The profile is sampled.** CPU is averaged over each interval, and processes that start and
  finish between two samples are missed. Use a shorter interval to see short analyses.
- **No substitute for a live run.** MinKNOW's own chunking, adaptive sampling and the
  sequencer's load are not simulated. The first live runs are still verified separately.

## Tests of the tool

```sh
cd systest
uv run pytest        # synthetic BAMs and a stand-in ROBIN (tests/fake_robin.py)
uv run ruff check . && uv run ruff format --check . && uv run mypy
```

CI runs these in the "System test tool" job. The tests do not need ROBIN. A run against the
real ROBIN fork is done on a machine with its models and reference.
