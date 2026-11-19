# Architecture

This is the design architecture of batman. It refines the baseline reporting plan
(*batman — clinical reporting for ROBIN nanopore methylation classification*, draft 0.2,
2026-11-03; "the plan" below, sections cited as §) into the structure the code follows, records
where the implementation deviates from the plan and why, and sets out what each later version
adds.

## 1. Scope of this version

Version 0.1 delivered roadmap **phases 0 and 1** of the plan (§12), version 0.2 **phase 2**, the
draft provisional report, and version 0.3 adds **phase 3**, the report lifecycle and audit:

| Phase | Content | State |
|---|---|---|
| 0. Foundations | medtrace repository layout, CI, docs, branch rulesets, register (requirements, software items, hazards, SOUP), traceability gate | Done; register awaiting review and approval |
| 1. Snapshot + decide | `ingest` (ROBIN CSV formats), `snapshot`, `decide`, `replay`, `config-check` | Done |
| 2. Provisional report | `request.json`, report model, `render` with Typst (PDF/A-2a + PDF/UA-1), DRAFT only | Done |
| 3. Lifecycle and audit | `review`, `authorise`, `amend`, `verify`, `store-init`, report store, manifest | Done |
| 4. Final report | Python exporter; MGMT, CNV, fusions, coverage | Next |
| 5–7 | Validation reports, integrations, other panels (Appendix A) | Planned |

The CLI exposes only implemented commands, so nothing a user can call is a stub.

## 2. Principles

These are the plan's principles (§7.1); each has a concrete form in the code.

| Principle | How the code holds it |
|---|---|
| Library first | All behaviour is in `src/lib.rs` modules; `main.rs` parses arguments, sets up logging and maps `Error::exit_code()` to the process exit code. |
| Pure core, thin edges | `snapshot::asof`, `decide::*` and `replay::write_csv` are pure functions over data types. File access is confined to `ingest::fsutil`, `snapshot::freeze::{write, read}` and the config loaders. |
| Deterministic | A snapshot's ID is a SHA-256 over its content (creation time excluded), so the same inputs give the same ID. Ties between equal scores are resolved by label order. JSON floats round-trip exactly (`serde_json` `float_roundtrip`). |
| Offline | No network access at any point. |
| Fail closed | Wrong panel, changed panel BED, input changing while read, an out-of-scale score, an unknown key in `rules.toml`, an edited snapshot or an existing output file all stop the command with a message that says what to fix. |
| No PHI in logs | Only `request.json` holds patient data. Log and error messages name samples by ROBIN sample ID and reports by report ID, never a request value (SRS-LOG-003, tested at debug level). |
| Templates only lay out | Every printed value is formatted in `report::build`; the Typst templates read `/data/report.json` and draw. They cannot read any other file, import packages, use system fonts or the clock. |

## 3. Data flow

```text
 ROBIN sample dir ──▶ ingest::robin ──▶ RobinSample ─┐
   master.csv          (stable, hashed reads)        │
   *_scores.csv                                      ├─▶ snapshot::freeze::build ──▶ Snapshot (JSON, read-only)
 panel BED ─────────▶ ingest::robin::panel ─────────┤       as-of cut-off, streaks          │
 rules.toml ────────▶ model::rules (strict) ────────┘                                       │
                                                                                            ▼
 labels.csv ────────▶ model::labels ──────────────────────▶ decide::decide ──▶ ProposedResult (JSON)
                                                     gate ▸ tier ▸ stability ▸ harmonise ▸ integrate
                                                                                            │
                                         replay: the same path at each time point ──▶ CSV  │
                                                                                            ▼
                                                                                            │
 request.json ──────▶ model::request (strict, sample check) ─┐                              │
 lab.toml ──────────▶ model::lab + render::assets (fonts,    ├─▶ report::build ──▶ ReportModel (batman.report/1)
 earlier snapshots ─▶ decide (ladder)            logo, hashes)┘                              │
                                                                                            ▼
                         render::world (closed Typst world) ▸ typst::compile ▸ typst_pdf ──▶ DRAFT PDF/A-2a + UA-1
                                                                                            │
 review.toml ───────▶ model::review ▸ audit::review (roster, overrides) ──▶ reviewed DRAFT  │
 OS account ────────▶ audit::identity (roster) ─┐                                           ▼
                                                └─▶ audit::lifecycle::{authorise, amend} ▸ issue checks
                                                       ▸ PDF dated at authorisation ──▶ audit::store
                                                         reports/<id>/v<n>/{report.pdf, model.json, snapshot.json,
                                                         request.json, review.toml, manifest.json}  ◀── verify
```

## 4. Module map

| Module | Role | Software item | State |
|---|---|---|---|
| `main`, `cli`, `logging`, `error` | Arguments, console and file logging, error type and exit codes | SWI-CLI | Done |
| `model::{ClassifierId, rules, labels, snapshot, provenance}` | Data types and configuration loading | SWI-INGEST / SWI-DECIDE | Done |
| `ingest::fsutil` | Case-insensitive lookup, stable reads with SHA-256, write-once read-only files | SWI-INGEST | Done |
| `ingest::robin::{scores, master, panel}` | Classifier CSVs (scale normalisation), `master.csv`, panel check | SWI-INGEST | Done |
| `ingest::robin::{mgmt, coverage, export, versions}` | MGMT, target coverage, exporter JSON, ROBIN version and asset checks | SWI-INGEST | Phase 3 and 4 |
| `snapshot::{timepoint, asof, freeze}` | Time points, as-of selection and streaks, snapshot build/ID/write/read | SWI-INGEST | Done |
| `decide::{gates, tiers, stability, harmonise, integrate}` | Decision engine | SWI-DECIDE | Done |
| `replay` | Validation replay CSV | SWI-DECIDE | Done |
| `check` | `config-check` | SWI-CLI | Done (rules, labels, `lab.toml`) |
| `model::{jurisdiction, lab}` | AU/UK/US/EU profiles, date and time formats, `lab.toml` (identity, jurisdiction, time zone, font set) | SWI-REPORT | Done |
| `model::request` | `request.json`: patient, specimen, requester; sample cross-check | SWI-REPORT | Done |
| `report::{build, headline, sections, status, charts}` | Report model, headline states (proposed and reported), section registry, DRAFT/ISSUED/AMENDED/SUPERSEDED, signatures, amendment history, timelines | SWI-REPORT | Done |
| `render::{world, fonts, assets, render, draft}`, `templates/` | Closed Typst world, laboratory fonts and logo, PDF/A-2a + PDF/UA-1 export | SWI-REPORT | Done |
| `model::review`, `audit::review` | `review.toml` and its checks against the proposal and the roster | SWI-AUDIT | Done |
| `audit::{identity, store, manifest, lifecycle}` | Operating system account and roster, append-only store and report IDs, manifests, `authorise`, `amend`, `verify` | SWI-AUDIT | Done |
| `tools/robin_export.py` | Pickled CNV/fusion data → JSON | SWI-EXPORT | Phase 4 |

## 5. Data contracts

### 5.1 Snapshot (`batman.snapshot/1`)

`model::snapshot::Snapshot`, written by `batman snapshot`:

| Field | Content |
|---|---|
| `schema`, `snapshot_id`, `created_at` | Schema tag; `SNP-` + 16 hex digits of the content SHA-256; creation time (not in the ID) |
| `sample_id`, `t0`, `t0_source`, `timepoint`, `cutoff` | ROBIN sample ID; T0 and whether it came from `master.csv` or `--t0`; time point (e.g. `2h`); cut-off |
| `run` | `run_starts`, `analysis_panel` and every `master.csv` column as text |
| `panel` | The passed panel check: panel, expected panel, hashed BED file and expected hash |
| `classifiers.<id>` | `status` (`ok`, `no_result`, `missing`), `result_time`, `lag_s`, `number_probes`, `n_updates`, `top_class`, `top_pct`, `stable_updates`, `stable_since`, `stable_s`, all latest `scores_pct`, and `series` (each update ≤ cut-off with its top 5 classes) |
| `provenance` | batman version, the rules file and version in force, every ROBIN input (path, size, mtime, SHA-256) |

### 5.2 Proposed result

`decide::ProposedResult`, printed by `batman decide`: snapshot and rules identity (version,
SHA-256, approved or not, `auto_tier`), the labels SHA-256, one `ClassifierDecision` per
classifier (gate, tier, stability, CNS5 label, whether it contributes, first reportable time),
the `Integrated` proposal (state, family, type, supporting/agreeing/contributing classifiers,
discordant candidates) and warnings for the reviewer.

The proposal is what the reviewer accepts or overrides (phase 3). The report model will carry
both the proposed and the reported tier (§10 "automated tier trusted blindly").

### 5.3 Request (`request.json`)

`model::request::Request`: `patient` (`family_name`, `given_names`, `mrn`, `date_of_birth`,
`sex`), `specimen` (`id`, `robin_sample_id`, `kind`, `site`, optional `collected` and `received`
with a UTC offset), `requester` (`name`, `location`, `contact`) and `clinical_details`. Unknown
fields are errors, and errors name the field, never its value. `robin_sample_id` must equal the
snapshot's sample ID or `render` refuses (exit code 4). See `config/examples/request.json`.

### 5.4 Report model (`batman.report/1`)

`report::ReportModel`, written with `render --model`: the report record (draft ID, kind,
status, watermark), page style (paper, language, font families with fallbacks), laboratory,
patient, specimen and requester blocks, the assay texts, the headline box, the time point line,
one row per classifier (with top five classes and its timeline), the overview and CpG timelines,
the time-point ladder, the section registry, the run facts, the decision values in force, the
signature slots, the report comment, the amendment statement and version history (issued
reports), the provenance appendix and the notes for the reviewer (printed on drafts only). All values are
display-ready strings; numbers for charts are already scaled and downsampled.

The charts are clinical timelines (`report::charts`). The time points are the laboratory's
report and replay time points up to the report's own, the `--history` time points and the
report's own. Each earlier time point is the report's snapshot rewound to it
(`snapshot::asof::rewind_snapshot`, SRS-SNP-005) and decided again with the same rules and labels,
so the heading over each time point is the call that time point would have given. Every time
point gets a column of equal width with the time point at its centre (time is linear between
neighbouring time points, and the half column after the last one holds its labels), a heading
card with the top-ranking call, and a large haloed point per classifier labelled with its
statistics; points that support the call (overview), are reportable (classifier timelines) or
are past their data gate (CpG timeline) are ringed. Page 1 shows the overview timeline in place
of the ladder chips; the ladder table stays in section 6.

### 5.5 Review, store and manifest

`review.toml` (`model::review`, example in `config/examples/review.toml`): `reported_by` (roster
account), `comment`, optional `[result] confidence` (`high`, `caution`, `no_call`) with `reason`,
and `[[verbal]]` entries (`given_by`, `given_to`, `at`, `read_back`, `note`). `audit::review::check`
requires the reporter and givers on the roster, lets an override only lower the confidence the
integrated state supports (concordant: high; single classifier: caution; otherwise no call),
requires a confidence when `auto_tier = false`, and keeps verbal times between the cut-off and now.

The store (`audit::store`) is a directory with `batman-store.toml` (schema `batman.store/1`,
laboratory, prefix) and `reports/<id>/v<n>/`. IDs are `<prefix>-<year>-<5 digits>`, the year in
the laboratory's time zone. The report directory and each version directory are created with an
exclusive `create_dir`, every file with `create_new` and then made read-only, and
`manifest.json` (`batman.manifest/1`, `audit::manifest`) last: report ID, version, kind,
status, specimen and sample, snapshot ID, time point and cut-off, reporter, the authorisation
(`by`, `at`, `pdf_sha256`), `amends`, the stored files with size and SHA-256, the input and
asset files with their path and SHA-256, the template set hash and the batman version, commit,
executable path and executable SHA-256. A version directory without a manifest was interrupted
and was never issued. An amendment adds `superseded.json` (`batman.superseded/1`) and
`report-superseded.pdf` to the replaced version; nothing in it changes.

### 5.6 Rendering

`render::draft` loads every input, decides the snapshot (so the panel check runs again), checks
the request's sample, loads the laboratory's fonts and logo, builds the model and compiles
`templates/report.typ` in `render::world::ReportWorld`. The world serves `/report.typ`,
`/lib/*.typ`, `/data/report.json`, `/data/meta.json` (model and template hashes) and
`/assets/logo.*`; any other path or package import fails. `datetime.today()` returns the report
date. A Typst warning fails the render as an error. The PDF is exported with `PdfStandard::A_2a`
and `PdfStandard::Ua_1`, the identifier from `<report id>/<version>` and the timestamp from the
data cut-off, so re-rendering the same inputs gives the same bytes.

## 6. Decision engine semantics

Per classifier, in order (§6.1):

1. **Gate:** `number_probes ≥ min_probes`. The random forest has no probe count and passes only
   with `min_probes = 0`; `rules.toml` rejects a non-zero value for it.
2. **Tier:** `high` at or above `tier_high`, `medium` at or above `tier_medium`, else `low`
   (inclusive thresholds, scores 0–100).
3. **Stability:** the latest streak of identical top classes has at least `min_stable_updates`
   updates and spans at least `min_stable_minutes` (first to last update of the streak).
4. **Harmonise:** `labels.csv` maps the raw label to CNS5 family and type. An unmapped label
   does not contribute and is a warning.

A classifier **contributes** when it has a result, passed its gate and its label is mapped.

Integration (§4.3 states):

| State | Condition |
|---|---|
| `insufficient_data` | No classifier has a result that passed its gate |
| `discordant` | High, stable contributing classifiers fall into more than one class (compared at `level`), and `discordant_if_high_in_other_family` is set. Without it, the largest group wins; a tie stays discordant |
| `concordant` | One class, with at least `concordant_min_high` high, stable classifiers |
| `single_classifier` | One class, with at least one but fewer than `concordant_min_high` high, stable classifiers. With the default of 2 this is exactly one classifier |
| `indeterminate` | Otherwise: data passed the gate but no classifier is high and stable |

For a call, `family` is the CNS5 family of the supporting classifiers and `cns5_type` is set only
when every supporting classifier agrees on it; otherwise the headline names the family.

**Time to call** (§6.3) is computed per classifier in `decide` from the snapshot's series, by
replaying the gate, tier and streak rules update by update.

## 7. Deviations from the plan, and why

| # | Plan | Implementation | Reason |
|---|---|---|---|
| D1 | Scaffold with `medtrace ai scaffold rust` | The medtrace Rust layout written by hand: `medtrace.toml`, the `compliance/` register, the `setup-medtrace` action, medtrace steps in CI, Docs and Release, and `cargo xtask trace`/`soup`/`register` | The medtrace binary was not available where 0.1 was built. `cargo xtask trace` runs medtrace when it is installed and otherwise applies the same checks itself, so the gate works either way. See §9 for reconciling with a real medtrace run. |
| D2 | CLI has no `decide` command | `batman decide` prints the proposal as JSON | Lets the decision engine be inspected and validated before `render` exists; `render` will reuse the same call. |
| D3 | Time-to-call recorded in the snapshot | Computed in `decide` | It depends on gates and thresholds; keeping it out of the snapshot keeps the snapshot a record of ROBIN data and lets a rules change be re-evaluated on the same snapshot. |
| D4 | `series` holds each update's scores | Each update keeps its top 5 classes | ROBIN classifiers have about 100 classes and update every few minutes for 24 h; the full matrix would make snapshots several MB. The latest update keeps all scores. |
| D5 | T0 from `master.csv` | Also `--t0`, recorded as `t0_source = command_line` | Runs where `run_time` is wrong or missing need a documented override rather than an edited input file. |
| D6 | — | A cut-off later than now is refused | A snapshot of a time point that has not happened yet would differ from the same snapshot taken later. |
| D7 | Panel BED found in the ROBIN install | Passed explicitly with `--panel-bed` | Locating the ROBIN install belongs with the ROBIN version and asset checks (`ingest::robin::versions`, phase 3–4); until then the operator names the file and its hash is recorded. |
| D8 | — | `rules.toml` must define all four classifiers | A missing section would silently drop a classifier from integration. |
| D9 | MSRV 1.92 | MSRV 1.92, toolchain pinned to 1.97.0 | Typst 0.15 needs 1.92; CI checks the MSRV separately. |
| D10 | Report IDs from the store (`BAT-2026-00412`) | Issued reports get them from the store; drafts get `<prefix>-DRAFT-<8 hex>` from the snapshot ID, specimen and kind | A hashed draft ID is stable across re-renders and cannot be mistaken for an issued one. |
| D11 | PDF date from the authorisation time | A draft's document date is the data cut-off | A draft is not authorised; the cut-off keeps drafts byte-identical across re-renders. Issued reports use the authorisation time. |
| D12 | Laboratory fonts embedded | The laboratory's font files (`[report] fonts_dir`), else embedded Libertinus Serif and DejaVu Sans Mono from `typst-assets` | A draft must render before the laboratory supplies its fonts; the draft lists the fallback in its reviewer notes and provenance. Issuing refuses fallback fonts. |
| D13 | Time-point ladder from the report store | Earlier snapshots passed with `--history` | The ladder from the store's issued reports follows in phase 4; the snapshots are the records the store holds. |
| D14 | Sequencing QC, bases sequenced and the ROBIN asset check in provisional reports | Section 4 prints the run facts in the snapshot and says QC metrics are not read yet; the headline gives CpG sites only | ROBIN's QC and asset files are not read by `ingest` yet (`ingest::robin::versions`, `coverage`). |
| D15 | `max_age` check at render | Checked by `authorise` (`[issue] max_age_minutes` in `rules.toml`), not by drafts or amendments | It guards issuing a stale result. An amendment corrects an issued report, often days later, so its age is not a reason to refuse it. |
| D16 | Charts of value against time to scale, with a time-point ladder on page 1 | Timelines with equal spacing per time point, the call at each time point as a heading, and haloed points labelled with their statistics; earlier calls are recomputed from the report's snapshot | Reviewers read the report by time point; equal spacing keeps the early time points readable next to 24 h. Rewinding gives the same values as a snapshot at the earlier cut-off (tested), so the headings need no extra input files. |
| D17 | A `review` command that records the review | `review.toml` is written by the pathologist; `batman review` checks it and renders the reviewed draft, and `authorise` stores it | A file the pathologist edits is easier to review and correct than a long command line, and the stored copy is the record. |
| D18 | Report store location from the command line | `[store] path` in `lab.toml`, and a marker file the store must have | One configured store keeps the ID sequence unique; the marker stops writes to an unmounted share's empty mount point. |
| D19 | A tier override in either direction | An override can only lower the confidence the classifiers support, to high, caution or no call | batman must not be the vehicle for a class it did not call; the pathologist can still report any diagnosis in the integrated report. |
| D20 | Only the laboratory's own font files for issued reports | The `embedded` font set (Libertinus Serif, DejaVu Sans Mono, built in) may be chosen in `lab.toml`; a fallback is refused | Choosing the built-in fonts is a laboratory decision recorded in the hashed `lab.toml`; a silent fallback is not. |

## 8. Error handling

`error::Error` is one `thiserror` enum. `Error::exit_code()` groups its variants into the exit
codes in the [usage guide](../user-guide/usage.md#exit-codes): 1 file system, 2 command line,
3 input data or configuration, 4 safety refusal. The binary logs the message at error level and
exits with that code. Library code has no `unwrap`, `expect` or `panic` (denied by workspace
lints).

## 9. Traceability and IEC 62304 items

The medtrace register in `compliance/` is the single source (see [Compliance](compliance.md)):

| Register | Count | Notes |
|---|---|---|
| Software requirements | 53 | `SRS-CLI`, `-LOG`, `-ING`, `-SNP`, `-DEC`, `-CFG`, `-RPL`, `-JUR`, `-REQ`, `-RPT`, `-RND`, `-REV`, `-AUD`; each with its plan source or decision and software item |
| Software items | 6 | 5 active (CLI B, INGEST B, DECIDE C, REPORT B, AUDIT B), 1 planned (EXPORT) |
| Hazards, situations, controls | 19 each | From plan §10 plus HAZ-017 (dates), HAZ-018 (unauthorised release) and HAZ-019 (superseded or duplicate report). 16 controls implemented, 2 partial, 1 planned |
| SOUP | 357 | 356 crates from `Cargo.lock` (Typst brings most) and the Rust toolchain, all unreviewed |

Every item is `draft`. The release gate fails until they are reviewed and approved, the SOUP is
reviewed, and the hazards' probabilities are set in the ISO 14971 analysis.

**Reconciling with medtrace.** The register was written without the medtrace binary, in the
item format documented in `compliance/README.md`. When medtrace is installed, run `medtrace
lint` and `cargo xtask trace --strict` (which then calls medtrace) and adjust field names to
whatever medtrace reports. Comparing a scratch `medtrace ai scaffold rust` (name `batman`, owner
`esteinig`, prefix `BAT`, MSRV 1.92) against this repository shows any remaining template
differences, for example in the `setup-medtrace` action's asset names or the medtrace
subcommands the workflows call (`scan`, `ingest`, `matrix`, `gate`, `gh annotate`,
`gh impact`, `release prepare`, `doc build all`).

## 10. Next version (phase 4: final report)

1. **Exporter:** `tools/robin_export.py` (SWI-EXPORT) turns ROBIN's pickled CNV and fusion data
   into JSON with a schema and a version, run by the laboratory, hashed into the snapshot.
2. **Inputs:** `ingest::robin::{mgmt, coverage, export, versions}`: MGMT promoter methylation,
   target coverage, the exporter's CNV and fusion JSON, the ROBIN version and the asset hashes
   (RCM-010, D14), and the sequencing QC metrics for section 4.
3. **Decisions:** MGMT methylated, unmethylated or borderline from `[mgmt]`; CNV calls (7+/10−,
   EGFR, CDKN2A/B and the other panel genes) from `[cnv]`; fusions with read support.
4. **Report:** `ReportKind::Final` at `[timepoints] final`: section 3 is printed instead of gated,
   the final report closes the provisional ones (their section 6 rows) and the integrated
   diagnosis line is filled by the pathologist in `review.toml`.
5. **Store:** the time-point ladder from the store (D13): earlier issued reports of the specimen
   instead of `--history`.
6. **Tests:** fixtures with MGMT, CNV and fusion outputs; veraPDF on final reports in CI.

## 11. Decisions

The plan's open decisions (§13) are answered in [Decisions](decisions.md): Australia is the
primary jurisdiction with UK, US and EU profiles; the integrated tier is reported with
per-classifier detail; dates are `03-Nov-2026` and times `14:32 AEDT`; Source fonts are the
default with Sarasa Gothic as the alternative. Still open for the laboratory:

| Decision | Blocks |
|---|---|
| TGA notification (Class 3 decided) and the NATA scope extension application (D1) | Clinical use |
| Acceptance of the recommendations in [Decisions](decisions.md) by the laboratory director | Clinical use of issued reports |
| Review of the report layout (page 1, sections, wording of fixed texts) and of the roster, store location and `max_age_minutes` | Clinical use of issued reports |
| Validated thresholds and data gates (`min_probes`, stability) from `batman replay` at 30m–24h (D5, D12) | Any non-draft report |
