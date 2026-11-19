# Architecture

This is the design architecture of batman. It refines the baseline reporting plan
(*batman — clinical reporting for ROBIN nanopore methylation classification*, draft 0.2,
2026-11-03; "the plan" below, sections cited as §) into the structure the code follows, records
where the implementation deviates from the plan and why, and sets out what each later version
adds.

## 1. Scope of this version

Version 0.1 delivered roadmap **phases 0 and 1** of the plan (§12); version 0.2 adds **phase 2**,
the draft provisional report:

| Phase | Content | State |
|---|---|---|
| 0. Foundations | medtrace repository layout, CI, docs, branch rulesets, register (requirements, software items, hazards, SOUP), traceability gate | Done; register awaiting review and approval |
| 1. Snapshot + decide | `ingest` (ROBIN CSV formats), `snapshot`, `decide`, `replay`, `config-check` | Done |
| 2. Provisional report | `request.json`, report model, `render` with Typst (PDF/A-2a + PDF/UA-1), DRAFT only | Done |
| 3. Lifecycle and audit | `review`, `authorise`, `amend`, `verify`, report store, manifest | Next |
| 4. Final report | Python exporter; MGMT, CNV, fusions, coverage | Planned |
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
                                                                       (phase 3) ▸ review ▸ authorise ▸ audit store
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
| `report::{build, headline, sections, status, charts}` | Report model, headline states, section registry, DRAFT status, chart data | SWI-REPORT | Done (DRAFT only) |
| `render::{world, fonts, assets, render, draft}`, `templates/` | Closed Typst world, laboratory fonts and logo, PDF/A-2a + PDF/UA-1 export | SWI-REPORT | Done |
| `model::review`, `report::ids`, lifecycle states | Review record, issued report IDs, ISSUED/AMENDED/SUPERSEDED | SWI-REPORT | Phase 3 |
| `audit::{store, manifest, verify}` | Append-only report store, manifest, `verify` | SWI-AUDIT | Phase 3 |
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
signature slots, the provenance appendix and the notes for the reviewer. All values are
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

### 5.5 Rendering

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
| D10 | Report IDs from the store (`BAT-2026-00412`) | Drafts get `<prefix>-DRAFT-<8 hex>` from the snapshot ID, specimen and kind | Issued IDs need the append-only store (phase 3); a hashed draft ID is stable across re-renders and cannot be mistaken for an issued one. |
| D11 | PDF date from the authorisation time | A draft's document date is the data cut-off | A draft is not authorised; the cut-off keeps drafts byte-identical across re-renders. Issued reports will use the authorisation time. |
| D12 | Laboratory fonts embedded | The laboratory's font files (`[report] fonts_dir`), else embedded Libertinus Serif and DejaVu Sans Mono from `typst-assets` | A draft must render before the laboratory supplies its fonts; the draft lists the fallback in its reviewer notes and provenance. Issuing (phase 3) will refuse fallback fonts. |
| D13 | Time-point ladder from the report store | Earlier snapshots passed with `--history` | The store arrives in phase 3; the snapshots are the same records the store will hold. |
| D14 | Sequencing QC, bases sequenced and the ROBIN asset check in provisional reports | Section 4 prints the run facts in the snapshot and says QC metrics are not read yet; the headline gives CpG sites only | ROBIN's QC and asset files are not read by `ingest` yet (`ingest::robin::versions`, `coverage`). |
| D15 | `max_age` check at render | Not in drafts | It guards issuing a stale result; it belongs with `authorise` in phase 3. |
| D16 | Charts of value against time to scale, with a time-point ladder on page 1 | Timelines with equal spacing per time point, the call at each time point as a heading, and haloed points labelled with their statistics; earlier calls are recomputed from the report's snapshot | Reviewers read the report by time point; equal spacing keeps the early time points readable next to 24 h. Rewinding gives the same values as a snapshot at the earlier cut-off (tested), so the headings need no extra input files. |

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
| Software requirements | 42 | `SRS-CLI`, `-LOG`, `-ING`, `-SNP`, `-DEC`, `-CFG`, `-RPL`, `-JUR`, `-REQ`, `-RPT`, `-RND`; each with its plan source or decision and software item |
| Software items | 6 | 4 active (CLI B, INGEST B, DECIDE C, REPORT B), 2 planned (AUDIT, EXPORT) |
| Hazards, situations, controls | 17 each | From plan §10 plus HAZ-017 (dates). 10 controls implemented, 6 partial, 1 planned |
| SOUP | 352 | 351 crates from `Cargo.lock` (Typst brings most) and the Rust toolchain, all unreviewed |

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

## 10. Next version (phase 3: lifecycle and audit)

1. **Store:** `audit::store` writes `reports/<id>/v<n>/{report.pdf, model.json, snapshot.json,
   manifest.json}` once and read-only; `manifest.json` holds the SHA-256 of every file, config,
   the template set and the batman binary, and who issued it and when. batman never deletes
   (D10 retention).
2. **Lifecycle:** `review` records the reporter's comment, verbal communications (giver,
   receiver, time, read-back) and tier overrides with reasons in `review.toml`; `authorise`
   issues the next report ID and version from the store, takes the authoriser's identity from
   the operating system account and checks it against a roster in `lab.toml` (D3), and records
   an electronic authorisation bound to the PDF hash (D4). `amend` issues a new version with a
   mandatory reason and marks the old one SUPERSEDED.
3. **Issue checks:** approved rules, the laboratory's own fonts (no fallback), a `max_age`
   between cut-off and authorisation, and the proposed and reported tier both on the report.
4. **Report changes:** status badges and watermarks for PROVISIONAL, AMENDED and SUPERSEDED,
   filled signature slots, the amendment history table, the PDF date from the authorisation
   time.
5. **`verify`:** recomputes the hashes of an issued PDF against its manifest.
6. **Tests:** end-to-end draft → review → authorise → amend → verify on the fixtures; the
   amendment history renders; veraPDF on issued reports in CI.

## 11. Decisions

The plan's open decisions (§13) are answered in [Decisions](decisions.md): Australia is the
primary jurisdiction with UK, US and EU profiles; the integrated tier is reported with
per-classifier detail; dates are `03-Nov-2026` and times `14:32 AEDT`; Source fonts are the
default with Sarasa Gothic as the alternative. Still open for the laboratory:

| Decision | Blocks |
|---|---|
| TGA notification (Class 3 decided) and the NATA scope extension application (D1) | Clinical use |
| Acceptance of the recommendations in [Decisions](decisions.md) by the laboratory director | Issued reports (phase 3) |
| Review of the draft report layout (page 1, sections, wording of fixed texts) | Issued reports (phase 3) |
| Validated thresholds and data gates (`min_probes`, stability) from `batman replay` at 30m–24h (D5, D12) | Any non-draft report |
