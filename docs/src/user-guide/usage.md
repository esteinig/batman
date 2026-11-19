# Usage

```text
batman [OPTIONS] <COMMAND>
```

| Option | Effect |
|---|---|
| `-v`, `--verbose` | More console output (`-v` debug, `-vv` trace) |
| `-q`, `--quiet` | Less console output (`-q` warnings, `-qq` errors, `-qqq` none) |
| `--log-file <PATH>` | Also append the log to `PATH` |
| `--log-file-level <LEVEL>` | Level written to the file: `off`, `error`, `warn`, `info`, `debug` (default), `trace` |

Console messages go to standard error, so standard output carries only command results. Log
messages never contain patient identifiers.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | File system or other runtime failure |
| 2 | Invalid command line (including a time point whose cut-off is in the future) |
| 3 | Invalid input data or laboratory configuration, or a report template failed |
| 4 | A safety check refused the run: wrong panel, changed panel BED, input changing while read, a request for another sample, or an existing output file |

## Commands

### `snapshot <SAMPLE_DIR> --at <TIMEPOINT> --rules <PATH> --panel-bed <PATH> -o <PATH>`

Freezes a ROBIN sample directory at T0 + time point. T0 is the earliest `run_time` in
`master.csv` unless `--t0 <RFC 3339 time>` is given. The run's `analysis_panel` must equal
`expected_panel` in the rules and the panel BED must have the SHA-256 the rules expect. Only
classifier updates at or before the cut-off are used. The snapshot is written once and made
read-only; batman never overwrites it.

Time points: `90m`, `2h`, `1h30m` (1 minute to 7 days).

### `decide --snapshot <PATH> --rules <PATH> --labels <PATH> [-o <PATH>]`

Applies the decision rules (data gate, tier, stability, label harmonisation, integration) to a
snapshot and prints the proposed result as JSON. The snapshot's content ID is checked first, so
an edited snapshot is refused. The proposal is not a reported result: a reviewer must accept or
override it (with the report lifecycle, a later version).

### `render --snapshot <PATH> --request <PATH> --lab <PATH> --rules <PATH> --labels <PATH> [--history <PATH>]... [--type provisional|interim] -o <PATH> [--model <PATH>]`

Renders a **draft** report for review: PDF/A-2a with PDF/UA-1, a DRAFT watermark on every page
and no authorisation. The snapshot is decided again (so the panel check runs), and the request's
`specimen.robin_sample_id` must equal the snapshot's sample ID or the render is refused (exit
code 4). Earlier snapshots of the same run given with `--history` make up the time-point ladder in section 6. The timelines head every time point up to the report's own (the `[timepoints]` in `rules.toml` and any `--history` time points) with the call at that time point, worked out from the report's snapshot.
`--model` also writes the report model JSON. Both files are written once and read-only.

```sh
batman snapshot <robin_work_dir>/<sample_id> --at 1h --rules rules.toml --panel-bed <bed> -o snap_1h.json
batman snapshot <robin_work_dir>/<sample_id> --at 2h --rules rules.toml --panel-bed <bed> -o snap_2h.json
batman render --snapshot snap_2h.json --history snap_1h.json --request request.json \
  --lab lab.toml --rules rules.toml --labels labels.csv -o draft_2h.pdf
```

The draft lists notes for the reviewer on page 1, for example unapproved rules or that the
laboratory's fonts were not supplied (`[report] fonts_dir` in `lab.toml`) and embedded fallback
fonts were used. The same inputs always give a byte-identical PDF. Final reports and issuing
(review, authorisation, amendment) arrive with later versions.

### `replay <SAMPLE_DIR> [--at <TP,TP,...>] --rules <PATH> --labels <PATH> --panel-bed <PATH> [-o <PATH>]`

Snapshots and decides a finished run at each time point and writes one CSV row per time point:
integrated state, family, type, supporting and agreeing classifiers, and per classifier its top
class, score, tier, CpG count, stability and first reportable time. Use it for the laboratory's
validation (call rate, accuracy and time to call per time point). Without `--at`, the time
points are `[timepoints] replay` in `rules.toml`; the laboratory's validation uses 30m, 1h, 2h,
4h, 8h, 12h and 24h.

### `config-check --rules <PATH> --labels <PATH> [--lab <PATH>] [--sample <DIR>]... [--require-approved]`

Checks the rules and the label map and lists every finding. With `--lab`, `lab.toml` is checked
against its jurisdiction (AU, UK, US or EU): the fields the jurisdiction requires, the time zone,
the TGA in-house IVD class (AU), the CLIA number (US), the retention period and the font set
(see `config/examples/lab.toml`). With `--sample`, every class column
in the sample's score files must be in the label map. Draft rules, an empty `approved_by` and
placeholder data gates are warnings, or errors with `--require-approved`. Exits with code 3 if
any error was found.
