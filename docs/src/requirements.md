<!-- Generated from compliance/ by `cargo xtask register`; do not edit. -->

# Requirements

The medtrace register in `compliance/` is the source of these tables. Code that implements a requirement is tagged `/// Implements: <ID>`; tests that verify it are tagged `/// Verifies: <ID>`. See [Compliance](developer-guide/compliance.md).

## Software items

| ID | Item | Safety class | State | Paths |
|---|---|---|---|---|
| SWI-AUDIT | Report store and integrity | B | planned | — |
| SWI-CLI | Command line, logging and errors | B | active | `src/main.rs`, `src/lib.rs`, `src/cli.rs`, `src/logging.rs`, `src/error.rs`, `src/check.rs` |
| SWI-DECIDE | Decision engine | C | active | `src/decide/`, `src/replay.rs`, `src/model/rules.rs`, `src/model/labels.rs` |
| SWI-EXPORT | ROBIN Python exporter | B | planned | — |
| SWI-INGEST | ROBIN input and snapshots | B | active | `src/ingest/`, `src/snapshot/`, `src/model/mod.rs`, `src/model/snapshot.rs`, `src/model/provenance.rs` |
| SWI-REPORT | Report model and rendering | B | planned | — |

## Software requirements

| ID | Requirement | Item | Source | Status |
|---|---|---|---|---|
| SRS-CFG-001 | **Validate rules.toml.** `rules.toml` is parsed strictly (unknown keys are errors) and validated: every classifier present, thresholds within 0–100 with high not below medium, `panel_bed_sha256` a SHA-256, time points valid. A draft version, an empty `approved_by` and placeholder data gates are warnings, or errors with `config-check --require-approved`. | SWI-DECIDE, SWI-CLI | Plan §6.2, Plan §9.2 | draft |
| SRS-CFG-002 | **Validate labels.csv and label coverage.** `labels.csv` must have the columns `classifier,raw_label,cns5_family,cns5_type,display_name`, known classifiers, no empty fields and no duplicate labels. `config-check --sample DIR` reports every class column of the sample's score files that the map does not cover. | SWI-DECIDE, SWI-CLI | Plan §5.3, Plan §10 (label mapping) | draft |
| SRS-CLI-001 | **Help and version.** The tool provides `--help` and `--version`. | SWI-CLI | Plan §7.5 | draft |
| SRS-CLI-002 | **Errors on standard error with distinct exit codes.** Errors are written to standard error and end the process with exit code 1 (file system), 2 (invalid command line), 3 (invalid input data or configuration) or 4 (a safety check refused the run). | SWI-CLI | Plan §7.1 (5) | draft |
| SRS-DEC-001 | **Data gate per classifier.** A classifier result passes the data gate when its `number_probes` is at least `min_probes`; a classifier without a probe count passes only when `min_probes` is 0. | SWI-DECIDE | Plan §6.1 | draft |
| SRS-DEC-002 | **Confidence tier per classifier.** The tier of a top score is high at or above `tier_high`, medium at or above `tier_medium`, otherwise low. | SWI-DECIDE | Plan §6.1, Plan §6.2 | draft |
| SRS-DEC-003 | **Stability rule per classifier.** A classifier result is stable when its streak has at least `min_stable_updates` updates and lasts at least `min_stable_minutes`. | SWI-DECIDE | Plan §6.1 | draft |
| SRS-DEC-004 | **Harmonise labels to WHO CNS5.** Top classes are harmonised to WHO CNS5 family and type through `labels.csv`. A label that is not in the map does not contribute to the integrated result and produces a warning. | SWI-DECIDE | Plan §6.1, Plan §10 (label mapping) | draft |
| SRS-DEC-005 | **Integrate classifiers into one proposed state.** The integrated state is: `concordant` if at least `concordant_min_high` contributing classifiers are high and stable in one class and none in another; `single_classifier` if fewer, but at least one, are; `discordant` if high, stable classifiers disagree (with `discordant_if_high_in_other_family`); `indeterminate` if none is high and stable; `insufficient_data` if no classifier passed its data gate. Comparison is at the family or type level set by `level`. Only `concordant` and `single_classifier` name a class. | SWI-DECIDE | Plan §4.3, Plan §6.1 | draft |
| SRS-DEC-006 | **Suspend automated tiering.** With `auto_tier = false` the proposal is marked as needing a tier set by hand, with a warning. | SWI-DECIDE | Plan §6.2, ISO 15189 7.4.1.5 | draft |
| SRS-DEC-007 | **Time to first reportable call.** For each classifier the proposal records the first update at which it passed the data gate with a high, stable top class. | SWI-DECIDE | Plan §6.3 | draft |
| SRS-ING-001 | **Read ROBIN classifier score files.** batman reads the Sturgeon, NanoDX, PanNanoDX and random forest score files from a ROBIN sample directory, matching file names case-insensitively: `timestamp` in epoch milliseconds, one column per class, and `number_probes` (all but the random forest). Rows are ordered by time; a missing column, a non-numeric value, a duplicate timestamp or several files matching one name is an error. | SWI-INGEST | Plan §5.1 | draft |
| SRS-ING-002 | **Normalise classifier scores to 0-100.** Scores are normalised to 0–100 in one place: Sturgeon, NanoDX and PanNanoDX scores (0–1) are multiplied by 100, random forest scores (0–100) are kept. A score that is not finite or is outside the classifier's scale is an error. | SWI-INGEST | Plan §5.1, Plan §10 (score scale) | draft |
| SRS-ING-003 | **Read run start and panel from master.csv.** batman reads `run_time` and `analysis_panel` from `master.csv`, stripping Python list brackets and quotes. T0 is the earliest `run_time`; a time without a UTC offset, or a missing value, is an error. | SWI-INGEST | Plan §3.1, Plan §5.1 | draft |
| SRS-ING-004 | **Refuse runs on another panel or with a changed panel BED.** batman refuses to snapshot or decide a run whose `analysis_panel` differs from `expected_panel` in `rules.toml`, or whose panel BED SHA-256 differs from `panel_bed_sha256`. | SWI-INGEST | Plan §3.2 rule 7, Plan §10 | draft |
| SRS-ING-005 | **Stable, hashed reads of every input.** Every input file is read whole; its size and modification time must be unchanged across the read, otherwise the read is retried and then refused. Path, size, modification time and SHA-256 of every input are recorded in the snapshot. | SWI-INGEST | Plan §4.5, Plan §10 (partial input) | draft |
| SRS-LOG-001 | **Console logging on standard error.** Console log messages go to standard error at info level by default, adjusted with `-v` and `-q`. | SWI-CLI | Plan §7.2 | draft |
| SRS-LOG-002 | **Optional log file.** `--log-file PATH` also appends log messages, at `--log-file-level` (default debug), to `PATH`, creating parent directories. | SWI-CLI | Plan §7.2 | draft |
| SRS-RPL-001 | **Replay a finished run at fixed time points.** `replay` snapshots and decides a finished run at each given time point and writes one CSV row per time point with the integrated state and, per classifier, top class, score, tier, CpG count, stability and first reportable time. | SWI-DECIDE | Plan §7.5, Plan §11.3 | draft |
| SRS-SNP-001 | **Time points and data cut-off.** Time points are given as `<n>h`, `<n>m` or `<n>h<n>m` (1 minute to 7 days). The data cut-off is T0 plus the time point; T0 can be overridden with `--t0`. A cut-off later than the current time is refused. | SWI-INGEST | Plan §3.2 rule 2, Plan §5.4 | draft |
| SRS-SNP-002 | **As-of selection at the cut-off.** For each classifier the snapshot uses only updates at or before the cut-off: the latest such update gives the result, its lag to the cut-off and its CpG count. A classifier with no such update is `no_result`; one with no score file is `missing`. | SWI-INGEST | Plan §3.2 rule 1, Plan §5.4 | draft |
| SRS-SNP-003 | **Stability streak per classifier.** For each classifier the snapshot records the stability streak: the number of consecutive updates, ending at the latest, with the same top class, and its duration. Equal top scores are resolved by label order. | SWI-INGEST | Plan §6.1 | draft |
| SRS-SNP-004 | **Write-once, content-identified snapshot files.** A snapshot is written as JSON with schema `batman.snapshot/1` and a content ID (`SNP-` and 16 hex digits of a SHA-256 over the content, excluding creation time). It is written once, read-only, never over an existing file, and reading it fails if the content no longer matches the ID. | SWI-INGEST | Plan §3.2 rule 1, Plan §9.1 | draft |
