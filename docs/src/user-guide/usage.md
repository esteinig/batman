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
| 4 | A safety check refused the run: wrong panel, changed panel BED, input changing while read, a request for another sample, an existing output file, a person not on the roster, a failed issue check, a missing or foreign store, or a stored record that does not match its manifest |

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
override it with `review.toml` before it is issued.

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
fonts were used. The same inputs always give a byte-identical PDF. Final reports arrive with a
later version.

### `review <report inputs> --review <PATH> -o <PATH>`

Checks the pathologist's `review.toml` (see `config/examples/review.toml`) against the snapshot
and renders the reviewed **draft**: the reporter, the comment, every verbal communication, and
the confidence reported next to the one batman proposed. The reporter and each giver of a verbal
report must be on the roster (`[[staff]]` in `lab.toml`). An override in `[result]` can only lower
the confidence (high, caution, no call) and needs a reason; with `auto_tier = false` it is
required. Nothing from the review is logged.

### `store-init --lab <PATH>`

Creates the report store at `[store] path` in `lab.toml`: an empty or new directory gets the
marker `batman-store.toml` and `reports/`. Every other command refuses a directory without the
marker, so a share that is not mounted is never written to.

### `authorise <report inputs> --review <PATH> [-o <PATH>]`

Issues version 1 of a new report as the operating system account running it, which must be on
the roster with `authorise = true` and a registration. batman refuses (exit code 4, listing every
reason) unless the rules are approved, the laboratory's chosen fonts are used (no fallback), the
snapshot was taken with the rules in force, the decision has no warning, the data cut-off is at
most `[issue] max_age_minutes` old, and the store holds no report of the same snapshot and kind.
The report gets the store's next ID (`<prefix>-<year>-<5 digits>`), the PROVISIONAL or INTERIM
watermark, filled signature slots and the authorisation time as its date, and is stored with its
model, snapshot, request, review and a manifest of SHA-256 values. `-o` also writes a copy to
send. Standard output gives the ID, the stored path and the PDF's SHA-256.

```sh
batman store-init --lab lab.toml
batman review    --snapshot snap_2h.json --request request.json --lab lab.toml --rules rules.toml \
  --labels labels.csv --review review.toml -o reviewed_2h.pdf
batman authorise --snapshot snap_2h.json --request request.json --lab lab.toml --rules rules.toml \
  --labels labels.csv --review review.toml -o BAT-report.pdf
```

### `amend --report <ID> --reason <TEXT> <report inputs> --review <PATH> [-o <PATH>]`

Issues the next version of an issued report, with the same checks except the age of the data.
The request must be for the same patient and specimen, the snapshot of the same sample, and the
kind the same. Page 1 states which version it replaces and why; section 6 lists every version.
The replaced version gets `superseded.json` and a SUPERSEDED copy of its PDF; its own files are
never changed.

### `verify --store <DIR> [--report <ID>] [--pdf <PATH>]`

Recomputes the size and SHA-256 of every stored file against its manifest and checks the
authorisation is bound to the stored PDF, printing each version as current, SUPERSEDED or
incomplete (an interrupted issue, never released). With `--pdf`, says which stored report and
version a PDF is and whether it is current. Any mismatch, or a PDF not issued from the store,
exits with code 4.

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
