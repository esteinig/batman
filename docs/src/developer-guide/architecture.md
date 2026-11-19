# Architecture

This is the design architecture of batman. It refines the baseline reporting plan
(*batman — clinical reporting for ROBIN nanopore methylation classification*, draft 0.2,
2026-11-03; "the plan" below, sections cited as §) into the structure the code follows, records
where the implementation deviates from the plan and why, and sets out what each later version
adds.

## 1. Scope of this version

Version 0.1 delivers roadmap **phases 0 and 1** of the plan (§12):

| Phase | Content | State |
|---|---|---|
| 0. Foundations | medtrace repository layout, CI, docs, branch rulesets, register (requirements, software items, hazards, SOUP), traceability gate | Done; register awaiting review and approval |
| 1. Snapshot + decide | `ingest` (ROBIN CSV formats), `snapshot`, `decide`, `replay`, `config-check` | Done |
| 2. Provisional report | `render` with Typst (PDF/A-2a + PDF/UA-1) | Next |
| 3. Lifecycle and audit | `review`, `authorise`, `amend`, `verify`, report store, manifest | Planned |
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
| No PHI in logs | v1 reads no patient data at all. Log messages name samples by ROBIN sample ID only. |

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
                                   (phase 2+) report::build ▸ render (Typst) ▸ audit store
```

## 4. Module map

| Module | Role | Software item | State |
|---|---|---|---|
| `main`, `cli`, `logging`, `error` | Arguments, console and file logging, error type and exit codes | SWI-CLI | Done |
| `model::{ClassifierId, rules, labels, snapshot, provenance}` | Data types and configuration loading | SWI-INGEST / SWI-DECIDE | Done |
| `ingest::fsutil` | Case-insensitive lookup, stable reads with SHA-256, write-once read-only files | SWI-INGEST | Done |
| `ingest::robin::{scores, master, panel}` | Classifier CSVs (scale normalisation), `master.csv`, panel check | SWI-INGEST | Done |
| `ingest::robin::{mgmt, coverage, export, versions}` | MGMT, target coverage, exporter JSON, ROBIN version and asset checks | SWI-INGEST | Phase 2 and 4 |
| `snapshot::{timepoint, asof, freeze}` | Time points, as-of selection and streaks, snapshot build/ID/write/read | SWI-INGEST | Done |
| `decide::{gates, tiers, stability, harmonise, integrate}` | Decision engine | SWI-DECIDE | Done |
| `replay` | Validation replay CSV | SWI-DECIDE | Done |
| `check` | `config-check` | SWI-CLI | Done (rules, labels, `lab.toml`) |
| `model::{jurisdiction, lab}` | AU/UK/US/EU profiles, date and time formats, `lab.toml` (identity, jurisdiction, time zone, font set) | SWI-REPORT | Done |
| `model::{request, review, report}` | Patient request, review record, report model | SWI-REPORT | Phase 2–3 |
| `report::{build, sections, status, ids, charts}` | Report model, section registry, lifecycle state machine | SWI-REPORT | Phase 2–3 |
| `render::{world, fonts, assets, pdf}`, `templates/` | Typst world with embedded templates and fonts, PDF/A + PDF/UA export | SWI-REPORT | Phase 2 |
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
| D7 | Panel BED found in the ROBIN install | Passed explicitly with `--panel-bed` | Locating the ROBIN install belongs with the ROBIN version and asset checks (`ingest::robin::versions`, phase 2); until then the operator names the file and its hash is recorded. |
| D8 | — | `rules.toml` must define all four classifiers | A missing section would silently drop a classifier from integration. |
| D9 | MSRV 1.92 | MSRV 1.92, toolchain pinned to 1.97.0 | Typst 0.15 needs 1.92; CI checks the MSRV separately. |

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
| Software requirements | 23 | `SRS-CLI`, `-LOG`, `-ING`, `-SNP`, `-DEC`, `-CFG`, `-RPL`; each with its plan source and software item |
| Software items | 6 | 3 active (CLI B, INGEST B, DECIDE C), 3 planned (REPORT, AUDIT, EXPORT) |
| Hazards, situations, controls | 16 each | From plan §10. 4 controls implemented, 7 partial, 5 planned for phases 2–3 |
| SOUP | 92 | 91 crates from `Cargo.lock` and the Rust toolchain, all unreviewed |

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

## 10. Next version (phase 2: provisional report)

1. **Risk controls** RCM-002 (specimen ID cross-check), -004, -012, -013 and -015 completed with
   rendering, each with its own requirements.
2. **Request input and roster:** `model::request` (`request.json`, D7) and the authoriser
   roster in `lab.toml` (D3). `model::lab` (identity, jurisdiction, time zone, font set) and its
   `config-check` are done. Sample ID cross-check between request and snapshot.
3. **Report model:** `report::build(snapshot, proposal, request, lab, history) -> ReportModel`,
   the only input the templates see; `report::sections` with the fixed CNS section registry (the
   Appendix A seam); `report::charts` downsampling series to ≤ 200 points.
4. **Rendering:** `typst` / `typst-pdf` 0.15 with a minimal own `World` that serves embedded
   templates, the laboratory's font set (D9: Source or Sarasa, each file pinned by SHA-256) and
   `/data/report.json` only; PDF/A-2a + PDF/UA-1; document
   date and PDF identifier fixed from the report record. DRAFT watermark only in this phase.
5. **Tests:** golden report-model JSON per call state, PDF text extraction (patient ID, call,
   time point, page x of y on every page), byte-identical determinism, veraPDF in CI.

## 11. Decisions

The plan's open decisions (§13) are answered in [Decisions](decisions.md): Australia is the
primary jurisdiction with UK, US and EU profiles; the integrated tier is reported with
per-classifier detail; dates are `03-Nov-2026` and times `14:32 AEDT`; Source fonts are the
default with Sarasa Gothic as the alternative. Still open for the laboratory:

| Decision | Blocks |
|---|---|
| TGA notification (Class 3 decided) and the NATA scope extension application (D1) | Clinical use |
| Acceptance of the recommendations in [Decisions](decisions.md) by the laboratory director | Phase 2 templates |
| Validated thresholds and data gates (`min_probes`, stability) from `batman replay` at 30m–24h (D5, D12) | Any non-draft report |
