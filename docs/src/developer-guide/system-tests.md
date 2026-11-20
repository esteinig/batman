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

## Test data: the first hours of ONT's open tumour runs

Before the laboratory's own runs are available, ONT's public [tumour methylation profiling
dataset](https://epi2me.nanoporetech.com/) (2026.11) gives real CNS tumour runs with ROBIN-ready
BAMs: aligned, with 5mC and 5hmC calls, MinKNOW read groups and read times. A whole run is
140–320 GiB of BAMs, but `robin-runner fetch` downloads only the first hours. It needs no AWS
account or CLI.

MinKNOW numbers a run's BAM chunks in the order it writes them, and each run folder has a
`throughput_*.csv` with the passed reads per minute. `fetch` takes the share of passed reads
basecalled by hour H and downloads that share of each `bam_pass` folder's first chunks, plus 10 %
and one more chunk. The run's report and throughput file come with them. `bam_fail`, the indexes,
POD5 and the adaptive sampling logs are left out unless asked for. A broken download resumes,
and `fetch.json` records what was fetched.

```sh
D=s3://ont-open-data/tumour_methylation_profiling_2026.11/Ultra_rapid_Singleplex_Adaptive_Sampling
robin-runner fetch "$D/" --list                                        # the nine runs
robin-runner fetch "$D/UR_TMP_FHF_REP1_AS/" --hours 2 --dry-run        # what 2 h would cost
robin-runner fetch "$D/UR_TMP_FHF_REP1_AS/" data/UR_TMP_FHF_REP1_AS --hours 2
robin-runner plan data/UR_TMP_FHF_REP1_AS --pass-only --max-hours 2   # cut exactly at 2 h
```

The ultra-rapid adaptive sampling runs are the closest to ROBIN's intra-operative use: one
sample per flow cell, no barcodes, and runs of about 72 h. The sizes below are for `bam_pass`,
with the margin included:

| Run | Tumour (as ONT gives it) | First 2 h | First 6 h | First 24 h | Whole run |
|---|---|---|---|---|---|
| `UR_TMP_FHF_REP1_AS` | Glioblastoma (necrotic) | 6.4 GiB | 20 GiB | 82 GiB | 225 GiB |
| `UR_TMP_6I1_REP1_AS` | Glioblastoma (necrotic) | 7.5 GiB | 24 GiB | 95 GiB | 316 GiB |
| `UR_TMP_FLU_REP1_AS` | Astrocytoma | 6.6 GiB | 21 GiB | 83 GiB | 151 GiB |
| `UR_TMP_6RC_REP1_AS`, `_REP2_` | Oligodendroglioma | 6.6 GiB | 21 GiB | 83 GiB | 163, 155 GiB |
| `UR_TMP_CAF_REP1_AS`, `_REP2_` | Meningioma | 6.8 GiB | 21 GiB | 86 GiB | 198, 188 GiB |
| `UR_TMP_VQL_REP1_AS`, `_REP2_` | B-cell non-Hodgkin lymphoma | 3.6, 6.4 GiB | 18, 20 GiB | 79, 81 GiB | 142, 159 GiB |

A first system test needs two runs at 2 h, about 13 GiB. `systest/suites/ont-tmp-2026.11.toml`
has the six single-replicate runs, at 2 h each and about 40 GiB in total;
`ont-tmp-2026.11-rep2.toml` adds the three second replicates, `ont-tmp-2026.11-short.toml` cuts
ONT-FHF at 15 minutes, and `ont-tmp-2026.11-24h.toml` runs ONT-FHF and ONT-6RC over 24 hours.

Before using these runs, know how they differ from a laboratory's ROBIN runs:

- **Panel.** The runs are enriched for ONT's Pan-Cancer panel (723 genes), not ROBIN's rCNS2.
  Classification uses CpGs genome-wide and is not affected. ROBIN's target coverage, fusion and
  focal copy number results follow its own panel, so rCNS2 genes outside the Pan-Cancer panel
  will look shallow. Either accept that and leave the final report's coverage results out of the
  test, or add the Pan-Cancer BED to ROBIN (`robin add-panel`) and point batman's
  `expected_panel` and `panel_bed_sha256` at it in a test copy of the rules.
- **Reference.** The reads are aligned to the 195 sequences of the GRCh38 analysis set, plus 23
  decoy contigs for the KMT2C, MAP2K3 and KCNJ18 paralogues (218 sequences in the header). The
  chromosomes have the same names and lengths as in ROBIN's GRCh38.
  Check on the first run that ROBIN ignores reads on the decoys.
- **Basecalling.** Dorado SUP v5.2 with the `5mCG_5hmCG` model and MinKNOW 6.10. ROBIN 0.6
  combines 5mC and 5hmC as usual.
- **Diagnoses.** ONT gives tumour types only, without IDH, 1p/19q or MGMT results. Use them at
  family level, leave MGMT empty, and map the classifiers' meningioma and lymphoma classes in
  `labels.csv` before scoring.
- **Sample ID.** The read groups carry ONT's library ID (for example `ONLL11191`). The replay
  replaces it with the case's run ID, so ROBIN keeps each case apart.

Measured on the first chunk of `UR_TMP_FHF_REP1_AS`: 59,921 reads (50,000 primary), due 7.5 min
after the start. Rewriting and indexing it for the replay takes about 10 s. That is well inside
the roughly 1.3 minutes between chunks at real time. At `--speed` 5 or more, the replay falls
behind, which the lag in `runner.json` shows.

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

## Verification protocol and report

The system verification protocol (SVT-01 to SVT-11) runs these suites on ONT's reference runs and
records the result as a verification record for the register. Set A is the nine ultra-rapid runs
at 2 h (`ont-tmp-2026.11.toml`, `-rep2.toml` and `-short.toml`), and set B is ONT-FHF and ONT-6RC
at 24 h (`-24h.toml`). Two commands turn the suites' output into the report:

```sh
robin-runner cohort out/A1 out/A2 out/A3 -o out/cohort-A.csv
batman validate --cohort out/cohort-A.csv --at 30m,1h,2h --rules rules.systest.toml \
  --labels labels.systest.csv --panel-bed rCNS2_panel_name_uniq.bed --lab lab.toml \
  -o out/validation-A
robin-runner report out/A1 out/A2 out/A3 --validation out/validation-A \
  --exporter robin_export.py -o out/verification-A
```

`cohort` joins the suites' `cohort.csv` files into one, with each sample folder relative to the
new file. `report` decides the cases that the records settle and writes `verification.json`
(`robin-runner.verification/1`) and `verification.md`, the first draft of the report:

| Case | Decided from | Passes when |
|---|---|---|
| SVT-01 | `plan.json` | the chunks are timed from the reads, with no notes |
| SVT-02 | `runner.json` | every chunk is placed and the largest lag is at most `--max-lag` (60 s) |
| SVT-03 | the sample folder | one folder named after the run ID; `master.csv` `run_time` is T0 (within 1 s) and has one panel; all four classifier score files have rows |
| SVT-04 | `runs.csv` | the run is not excluded and has a snapshot at every time point |
| SVT-05 | `runs.csv` | no outcome is `WRONG` |
| SVT-06 | `runs.csv` | `<ID>` and `<ID>-R<n>` call the same family wherever both call |
| SVT-07 | the score files | every classifier update lies between T0 and the end of the case |
| SVT-09 | `batman_export.json` | right schema; ROBIN version as in `runner.json`; every asset hashed and `ok`; every recorded source unchanged; written by `--exporter` |
| SVT-10 | the profile | the mean other load is below `--max-other-load` (1 core); otherwise repeat the case |
| SVT-11 | `runs.csv` | a run ID ending in `-T<minutes>` has no `WRONG` outcome |

A case is pass, fail or not evaluable for each run (or pair). The report also checks that every
case ran with the same ROBIN version and arguments, and leaves open rows for the manual steps
(two snapshots with one content ID, a 30m cut-off against the score file, and SVT-08's report
renders and veraPDF checks). Its overall verdict is `fail` if any case failed and `incomplete`
until the tester completes and signs it. The exit status is 1 if an automatic verdict failed.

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
