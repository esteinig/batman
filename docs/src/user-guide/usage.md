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
| 4 | A safety check refused the run: wrong panel, an export of another sample, changed panel BED, input changing while read, a request for another sample, an existing output file, a person not on the roster, a failed issue check, a missing or foreign store, or a stored record that does not match its manifest |

## Commands

### `snapshot <SAMPLE_DIR> --at <TIMEPOINT> --rules <PATH> --panel-bed <PATH> -o <PATH>`

Freezes a ROBIN sample directory at T0 + time point. T0 is the earliest `run_time` in
`master.csv` unless `--t0 <RFC 3339 time>` is given. The run's `analysis_panel` must equal
`expected_panel` in the rules and the panel BED must have the SHA-256 the rules expect. Only
classifier updates at or before the cut-off are used. The snapshot is written once and made
read-only; batman never overwrites it.

Time points: `90m`, `2h`, `1h30m` (1 minute to 7 days).

When the sample directory also has ROBIN's MGMT results (`<n>_mgmt.csv`, `final_mgmt.csv`),
target and genome coverage (`target_coverage.csv` or `bed_coverage_main.csv`,
`coverage_main.csv`) or the exporter's `batman_export.json`, the snapshot records them for the
final report. A file counts only if it was written by the cut-off plus `[final] settle_minutes`;
later files are left out and listed in the snapshot and on the draft.

With `[mgmt] region` set, the snapshot also keeps ROBIN's per-cytosine MGMT pileup
(`<n>_mgmt.bed`, or `<n>_mgmt_mgmt.bed`, next to the latest `<n>_mgmt.csv`) cut to that window.
The final report draws it as a lollipop figure of the promoter CpG island: one lollipop per CpG
and strand, + strand above the axis and − strand below, with per-strand means over the window
and each half, and the CpGs listed in `[mgmt] sites` numbered:

```toml
[mgmt]
region = "chr10:129466536-129467536"   # hg38; ROBIN's MGMT window. At most 20 kb
sites = [129467255, 129467258, 129467262, 129467272]   # + strand C, 1-based
min_site_coverage = 5                  # fewer reads: drawn hollow
```

The figure is descriptive: the MGMT status still comes from the mean over ROBIN's model sites.

### `decide --snapshot <PATH> --rules <PATH> --labels <PATH> [-o <PATH>]`

Applies the decision rules (data gate, tier, stability, label harmonisation, integration) to a
snapshot and prints the proposed result as JSON. The snapshot's content ID is checked first, so
an edited snapshot is refused. The proposal is not a reported result: a reviewer must accept or
override it with `review.toml` before it is issued.

### `render --snapshot <PATH> --request <PATH> --lab <PATH> --rules <PATH> --labels <PATH> [--history <PATH>]... [--type provisional|interim|final] -o <PATH> [--model <PATH>]`

Renders a **draft** report for review: PDF/A-2a with PDF/UA-1, a DRAFT watermark on every page
and no authorisation. The snapshot is decided again (so the panel check runs), and the request's
`specimen.robin_sample_id` must equal the snapshot's sample ID or the render is refused (exit
code 4). Earlier snapshots of the same run given with `--history` make up the time-point ladder in section 7. The timelines head every time point up to the report's own (the `[timepoints]` in `rules.toml` and any `--history` time points) with the call at that time point, worked out from the report's snapshot.
`--model` also writes the report model JSON. Both files are written once and read-only.

```sh
batman snapshot <robin_work_dir>/<sample_id> --at 1h --rules rules.toml --panel-bed <bed> -o snap_1h.json
batman snapshot <robin_work_dir>/<sample_id> --at 2h --rules rules.toml --panel-bed <bed> -o snap_2h.json
batman render --snapshot snap_2h.json --history snap_1h.json --request request.json \
  --lab lab.toml --rules rules.toml --labels labels.csv -o draft_2h.pdf
```

Page 1 is the result, its authorisation and its quality: the headline, the clinical details,
the comment and the signatures, the classifier table, the summary of the molecular findings
(final reports) and the sample and sequencing quality. Page 2 has the timeline of the methylation
call and the timeline of CpG sites used (section 2). The supplementary genomic and molecular
analysis follows (section 3; in provisional and interim reports a statement on page 2 that it
follows in the final report), then each classifier's evidence on its own page (section 4); every
later section starts a new page. The draft lists notes for the reviewer on page 1, for example unapproved rules or that the
laboratory's fonts were not supplied (`[report] fonts_dir` in `lab.toml`) and embedded fallback
fonts were used. The same inputs always give a byte-identical PDF.

With `profile = "acute_leukaemia_methylation"` in `rules.toml` the report is for acute
leukaemia: MARLIN is the one counted classifier, page 1 names the WHO-HAEM5 class with the ICC
term and the lineage from `labels.csv`, a high, stable MARLIN result reads HIGH CONFIDENCE, and
MARLIN's evidence page adds its scores summed by lineage. The request needs a peripheral blood or
bone marrow `specimen.kind` and should give `specimen.blast_pct`; below `[specimen]
min_blast_pct` (or when it is missing) page 1 carries a caution. There is no final report for
this profile yet. MARLIN's score file (`marlin_scores.csv`) is read in an assumed format until it
is checked against MARLIN's own output. A CNS rules file may add `[classifier.marlin]` to show
MARLIN on its own page for information only; it never counts towards the CNS call.

```sh
batman snapshot <robin_work_dir>/<sample_id> --at 2h --rules rules_leukaemia.toml \
  --panel-bed AML_panel_name_uniq.bed -o snap_2h.json
batman render --snapshot snap_2h.json --request request.json --lab lab.toml \
  --rules rules_leukaemia.toml --labels labels_leukaemia.csv -o draft_2h.pdf
```

With `--type final` the draft is the final report: page 1 gets the integrated diagnosis box
(filled from `review.toml`) and a summary of the molecular findings, and section 3 prints the
MGMT gauge; the copy number arm chart, the genes of the panel BED that are gained or lost and a
separate table of the arms gained or lost with their sizes; the panel fusions with their read
support and a full table of the genome-wide candidates outside the panel (not reported); the
target coverage with the genes whose coverage is higher or lower than expected on their
chromosome (as in ROBIN's report); and the ROBIN version and asset check. Copy number is called
on the track `[cnv] track` names: `log2` is ROBIN 0.6's own (log2 of `CNV.npy` over the expected
copy number, unmappable bins masked by `CNV2.npy`) and needs an export from exporter 1.1;
`difference` (`CNV3.npy`, the default for rules files of batman 0.6) calls more arm changes than
ROBIN does with the same ±0.3 thresholds. Arms with fewer than `min_mappable_fraction` of their
bins mappable (the short arms of the acrocentric chromosomes) are not called. The time-point ladder and the table of
agreement with each issued provisional and interim report of the specimen are read from the
report store (`[store] path` in `lab.toml`), not from `--history`. The notes on page 1 list
anything that stops the final report from being issued.

### `exporter -o <PATH>`

Writes the ROBIN exporter built into this batman, `robin_export.py`. Copy batman's exporter,
never another version: batman compares the SHA-256 recorded in each export with its own, and a
final report is refused for an export from another exporter. Run it in ROBIN's Python
environment (it needs NumPy and pandas, and uses ROBIN's breakpoint validation for fusions when
ROBIN is importable) after the run has finished:

```sh
batman exporter -o robin_export.py
conda run -n robin python -I robin_export.py <robin_work_dir>/<sample_id> \
  --out <robin_work_dir>/<sample_id>/batman_export.json
```

`--cytobands`, `--assets-json` and `--models-dir` default to the files of the ROBIN installed
in that environment; give them when ROBIN is not importable there.

It writes the copy number bins, arm spans and sex estimate, the fusion candidates, the ROBIN
version, every model asset's SHA-256 checked against ROBIN's `assets.json`, and the size, mtime
and SHA-256 of each file it read. It never overwrites an export (exit code 2) and makes it
read-only. `--no-asset-hashes` skips hashing the models; such an export can be drafted from but
not issued.

The formats were taken from the ROBIN 0.6.0 source and tested on synthetic files; they have not
yet been checked against a real ROBIN run.

### `review <report inputs> --review <PATH> -o <PATH>`

Checks the pathologist's `review.toml` (see `config/examples/review.toml`) against the snapshot
and renders the reviewed **draft**: the reporter, the comment, every verbal communication, and
the confidence reported next to the one batman proposed. The reporter and each giver of a verbal
report must be on the roster (`[[staff]]` in `lab.toml`). An override in `[result]` can only lower
the confidence (high, caution, no call) and needs a reason; with `auto_tier = false` it is
required. Nothing from the review is logged.

For a final report (`--type final`) the review also gives the integrated diagnosis in
`[integrated]` (`diagnosis`, `histology`, `grade`, and optionally `molecular`), and
`cnv_reviewed = true` once the copy number plot has been looked at, when `[cnv]
require_visual_review` is set. `[integrated]` in the review of a provisional or interim report is
an error.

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

A final report (`--type final`) needs `authorise_final = true` as well on the roster, and is
refused while any molecular result is missing or failed: no MGMT, copy number, fusion or
coverage result in the snapshot, bins coarser than `[cnv] max_bin_width`, a ROBIN version not in
`[final] robin_versions`, an export from another exporter, a model asset not hashed or not
matching, no `[integrated]` diagnosis, `cnv_reviewed` not set, or a result that differs from an
issued earlier report of the specimen without a comment saying why. The age of the data is not
checked for a final report. It has no watermark.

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
kind the same. Page 1 states which version it replaces and why; section 7 lists every version.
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

### `validate --cohort <PATH> [--at <TP,TP,...>] --rules <PATH> --labels <PATH> --panel-bed <PATH> --lab <PATH> [--sweep <PATH>] -o <DIR>`

Replays every run of a validation cohort at each time point and measures the proposals against
the known diagnoses (plan §11.3). `cohort.csv` has one row per finished run:

| Column | Content |
|---|---|
| `run_id` | The laboratory's ID in the validation file: letters, digits, `.`, `_`, `-`; never a patient identifier |
| `sample_dir` | ROBIN sample directory, relative to `cohort.csv` or absolute |
| `family` | WHO CNS5 family of the integrated diagnosis, spelled as in `labels.csv` |
| `type` | Optional CNS5 type, spelled as in `labels.csv` |
| `t0` | Optional T0 override (RFC 3339 with offset) |
| `mgmt` | Optional MGMT status by the reference method: `methylated` or `unmethylated` |

Each proposal is scored correct, type wrong, WRONG (another family), discordant, indeterminate or
insufficient data. Per time point batman reports the call rate, the family and type accuracy of
calls, the wrong-family, discordance and no-call rates, and the concordant calls, each as n/N with
a Wilson 95 % interval; per classifier the gate, reportable rate and accuracy; the time to the
first call; and the MGMT agreement at the last time point. A run that cannot be read or fails the
panel check is left out and listed with the reason.

`--sweep sweep.toml` evaluates candidate rule values (every combination, at most 10 000) against
acceptance criteria:

```toml
[grid]
"classifier.*.min_probes" = [1000, 3000, 5000]   # every classifier with a probe count
"classifier.sturgeon.tier_high" = [90.0, 95.0]
"classifier.nanodx.min_stable_updates" = [2, 3]
"integrate.concordant_min_high" = [1, 2]
"mgmt.cutoff_pct" = [20.0, 25.0, 30.0]

[acceptance]
max_wrong_pct = 0.0                # wrong-family calls, % of runs, at every time point
min_family_accuracy_pct = 98.0     # % of calls, at every time point with calls
min_call_pct = { "2h" = 50.0 }     # % of runs called at these time points
min_mgmt_agreement_pct = 95.0
```

The swept keys are `classifier.<id or *>.{tier_high, tier_medium, min_probes,
min_stable_updates, min_stable_minutes}`, `integrate.concordant_min_high` and
`mgmt.{cutoff_pct, grey_zone_pct, min_sites}`; everything else stays as in `rules.toml`. A grid
point the rules checks reject (for example `tier_high` below `tier_medium`) is listed as invalid.

The output directory must not exist. batman writes `runs.csv`, `metrics.csv`,
`classifiers.csv`, `sweep.csv` (with `--sweep`), `validation.json` and `validation.pdf`, all
read-only, and prints the report ID. The PDF has the laboratory's header, the metrics and a
chart, every wrong and discordant proposal, the MGMT table, the sweep's best points, every run's
outcome, the definitions, the inputs' SHA-256 and a sign-off block for the validation lead, a
consultant and the laboratory director. batman measures; the laboratory chooses the values and
approves `rules.toml`.

### `config-check --rules <PATH> --labels <PATH> [--lab <PATH>] [--sample <DIR>]... [--require-approved]`

Checks the rules and the label map and lists every finding. With `--lab`, `lab.toml` is checked
against its jurisdiction (AU, UK, US or EU): the fields the jurisdiction requires, the time zone,
the TGA in-house IVD class (AU), the CLIA number (US), the retention period and the font set
(see `config/examples/lab.toml`). With `--sample`, every class column
in the sample's score files must be in the label map. Draft rules, an empty `approved_by` and
placeholder data gates are warnings, or errors with `--require-approved`. Exits with code 3 if
any error was found.
