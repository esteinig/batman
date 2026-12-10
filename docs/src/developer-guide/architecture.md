# Architecture

This is the design architecture of batman. It refines the baseline reporting plan
(*batman — clinical reporting for ROBIN nanopore methylation classification*, draft 0.2,
2026-11-03; "the plan" below, sections cited as §) into the structure the code follows, records
where the implementation deviates from the plan and why, and sets out what each later version
adds.

## 1. Scope of this version

Version 0.1 delivered roadmap **phases 0 and 1** of the plan (§12), version 0.2 **phase 2**, the
draft provisional report, version 0.3 **phase 3**, the report lifecycle and audit, version 0.4
**phase 4**, the final report, version 0.5 **phase 5**, validation support, and version 0.6 adds
the MGMT promoter CpG island figure to the final report (SRS-ING-008, SRS-RPT-012). The current
development version adds assay profiles (§5.9): the CNS report is unchanged, and an acute
leukaemia profile reports MARLIN (SRS-PRF-001, SRS-ING-009, SRS-RPT-013, SRS-RPT-014):

| Phase | Content | State |
|---|---|---|
| 0. Foundations | medtrace repository layout, CI, docs, branch rulesets, register (requirements, software items, hazards, SOUP), traceability gate | Done; register awaiting review and approval |
| 1. Snapshot + decide | `ingest` (ROBIN CSV formats), `snapshot`, `decide`, `replay`, `config-check` | Done |
| 2. Provisional report | `request.json`, report model, `render` with Typst (PDF/A-2a + PDF/UA-1), DRAFT only | Done |
| 3. Lifecycle and audit | `review`, `authorise`, `amend`, `verify`, `store-init`, report store, manifest | Done |
| 4. Final report | Python exporter; MGMT, CNV, fusions, coverage; integrated diagnosis; agreement with the provisional reports; consultant authorisation | Done |
| 5. Validation support | `batman validate`: cohort replay against known diagnoses, metrics with Wilson intervals, MGMT agreement, threshold sweep with acceptance criteria, validation report | Done |
| 6. Integrations | LIMS input, FHIR output, PAdES signing, SSO | Next |
| 7 | Other panels (Appendix A) | Acute leukaemia profile with MARLIN built on synthetic data and an assumed score format; others planned |

The ROBIN file formats read in phase 4 (MGMT CSV, the copy number `.npy` files, the fusion
pickles, the coverage CSVs and `assets.json`) were taken from the ROBIN 0.6.0 source and are
tested on synthetic files written to match it. They have not yet been checked against output
from a real ROBIN run; the laboratory's first `batman validate` on its own finished runs is that
check (§10).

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
   *_scores.csv                                      │
   *_mgmt.{csv,bed}, *coverage*.csv                  │
   batman_export.json ◀── tools/robin_export.py      │
     (run in ROBIN's Python: CNV*.npy, fusion *.pkl, │
      ROBIN version, assets.json hashes)             ├─▶ snapshot::freeze::build ──▶ Snapshot (JSON, read-only)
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
 earlier snapshots ─▶ decide (ladder)            logo, hashes)│
 store (final only) ▶ audit::lifecycle::earlier_issued ───────┘                              │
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
| `ingest::robin::{mgmt, coverage}` | `<n>_mgmt.csv`/`final_mgmt.csv`, the per-cytosine `<n>_mgmt.bed` pileup, `target_coverage.csv` (or `bed_coverage_main.csv`), `coverage_main.csv` | SWI-INGEST | Done |
| `ingest::robin::export` | The exporter's JSON (`batman.robin-export/1`), the built-in exporter and its SHA-256 | SWI-EXPORT | Done |
| `snapshot::{timepoint, asof, freeze, molecular}` | Time points, as-of selection and streaks, molecular results by the cut-off plus `[final] settle_minutes`, snapshot build/ID/write/read | SWI-INGEST | Done |
| `decide::{gates, tiers, stability, harmonise, integrate}` | Decision engine | SWI-DECIDE | Done |
| `decide::molecular` | MGMT status, arm and gene copy number calls, fusions, coverage, ROBIN version and asset check | SWI-DECIDE | Done |
| `replay` | Validation replay CSV | SWI-DECIDE | Done |
| `validate::{cohort, metrics, sweep, output, report}`, `templates/validation.typ` | Cohort file, scoring against known diagnoses, Wilson intervals, MGMT agreement, threshold sweep and acceptance, CSV outputs, validation report model | SWI-VALIDATE (template: SWI-REPORT) | Done |
| `check` | `config-check` | SWI-CLI | Done (rules, labels, `lab.toml`) |
| `model::{jurisdiction, lab}` | AU/UK/US/EU profiles, date and time formats, `lab.toml` (identity, jurisdiction, time zone, font set) | SWI-REPORT | Done |
| `model::request` | `request.json`: patient, specimen, requester; sample cross-check | SWI-REPORT | Done |
| `report::{build, headline, sections, status, charts}` | Report model, headline states (proposed and reported), section registry, DRAFT/ISSUED/AMENDED/SUPERSEDED, signatures, amendment history, timelines | SWI-REPORT | Done |
| `report::molecular` | Section 3 of the final report: MGMT gauge, CNV arm chart and gene table, fusions, coverage, ROBIN check; the integrated diagnosis box; agreement with the earlier reports | SWI-REPORT | Done |
| `render::{world, fonts, assets, render, draft}`, `templates/` | Closed Typst world, laboratory fonts and logo, PDF/A-2a + PDF/UA-1 export | SWI-REPORT | Done |
| `model::review`, `audit::review` | `review.toml` and its checks against the proposal and the roster | SWI-AUDIT | Done |
| `audit::{identity, store, manifest, lifecycle}` | Operating system account and roster, append-only store and report IDs, manifests, `authorise`, `amend`, `verify` | SWI-AUDIT | Done |
| `tools/robin_export.py` | ROBIN's NumPy and pickled CNV and fusion data, ROBIN version and model asset hashes → JSON; written out by `batman exporter` | SWI-EXPORT | Done |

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
| `molecular` | Only when the sample has MGMT, coverage or export files: `settle_minutes` and `window_end` (cut-off plus `[final] settle_minutes`), the latest MGMT result written by then and the number of analyses, target and genome coverage, copy number values on the `[cnv] track` per arm and per gene of the panel BED, fusion candidates, the ROBIN version, exporter and asset record, the export file, and the files left out because they were written later |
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
with a UTC offset, and `blast_pct`, a whole-number percentage used by the leukaemia profile),
`requester` (`name`, `location`, `contact`) and `clinical_details`. Unknown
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
are past their data gate (CpG timeline) are ringed. Page 2 shows the overview timeline and the
CpG timeline together, and each classifier's timeline is on its own evidence page in section 3;
the ladder table is in section 7.

Every line is drawn from real updates at or before the cut-off. A line is broken where its value is
unknown (a class outside the top five at an update) instead of being drawn across the gap, and a
line longer than 200 points is downsampled to real updates, keeping the first and the last. The
CpG timeline draws one gate line for each distinct gate in the rules. These properties, and every
marker and heading, are checked by the verification suites ([Verification](verification.md)).

Page layout (SRS-RPT-009): page 1 is the result and its authorisation (integrated diagnosis on a
final report, the headline box, the molecular summary, the classifier table, the clinical details,
the comment and the signatures). Page 2 is the two timelines. Every later section starts a new
page under a full-width heading bar: one page per classifier (3.1 to 3.4), then the
supplementary genomic and molecular analysis (4.1 MGMT, 4.2 copy number, and 4.3 to 4.5 fusions,
coverage and ROBIN on new pages), sample and sequencing, method, history, provenance and
glossary. In provisional and interim reports the molecular analysis is a gated statement that
shares its page with sample and sequencing. The page rule is in the template
(`templates/lib/sections.typ`, `new-page`); the registry in `report::sections` gives the order
and numbers.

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

### 5.7 ROBIN export (`batman.robin-export/1`)

`tools/robin_export.py` runs in ROBIN's Python environment (it needs NumPy and pandas, and
ROBIN itself only for its breakpoint validation and version) and writes
`<sample>/batman_export.json` once, read-only; it refuses to overwrite one. The JSON holds the
exporter's own SHA-256 and version, the export time, the sample ID, the Python version, `robin`
(version, and each model asset in ROBIN's `assets.json` with its expected and actual SHA-256 and
`ok`, `mismatch`, `missing` or `not_checked`), `cnv` (source file, bin width, variance, sex
estimate, arm spans from `cytoBand.txt`, and per-chromosome bin values with `null` for
unmappable bins), `fusions` (method, panel and genome-wide candidates with both breakpoints and
supporting reads) and `sources` (every ROBIN file read, with size, mtime and SHA-256). The script
is built into batman (`include_str!`), written out with `batman exporter -o`, and its SHA-256 is
compared with the one in the export, so batman knows the export came from the exporter
validated with this build.

### 5.8 Validation (`batman.validation/1`)

`batman validate` reads `cohort.csv` (`run_id`, `sample_dir`, `family`, optional `type`, `t0`,
`mgmt`), snapshots every run at every time point once with the rules file, decides it, and scores
the integrated proposal against the known diagnosis: correct, type wrong, wrong family,
discordant, indeterminate or insufficient data. A run that cannot be read is left out and listed.
Rates are n/N with a Wilson 95 % interval. An optional `sweep.toml` names candidate values for
the classifier tiers, data gates and stability, `concordant_min_high` and the MGMT cut-off, grey
zone and site minimum (at most 10 000 grid points) and the acceptance criteria; each grid point
decides the same snapshots with its values, and a point the rules checks reject is listed as
invalid. The output directory holds `runs.csv`, `metrics.csv`, `classifiers.csv`, `sweep.csv`,
`validation.json` (the report model) and `validation.pdf` (PDF/A-2a + PDF/UA-1, rendered from
`templates/validation.typ` in the same closed Typst world), all written once and read-only. The
report ID is `VAL-` and 12 hex digits of the inputs' hashes, the time points and the batman
version.

### 5.9 Assay profiles

`model::profile::Profile`, chosen by `profile` in `rules.toml` (SRS-PRF-001), is the seam the
plan's Appendix A asked for. It fixes the counted classifiers, the classification (CNS5 or
WHO-HAEM5), the title, intended use, method and limitations, the sections and the specimen kinds:

| | `cns_methylation` (default) | `acute_leukaemia_methylation` |
|---|---|---|
| Counted classifiers | Sturgeon, NanoDX, PanNanoDX, random forest | MARLIN |
| Also allowed | MARLIN, for information only | none |
| Classification | WHO CNS5 | WHO-HAEM5, with the ICC term and the lineage (`icc_term`, `lineage` columns of `labels.csv`) |
| Call wording | CONCORDANT / SINGLE-CLASSIFIER CALL | HIGH CONFIDENCE (`concordant_min_high = 1`) |
| Specimens | any | peripheral blood or bone marrow; `[specimen] min_blast_pct` caution |
| Sections | 9, with the molecular analysis | 8, no molecular analysis; no final report |

`Rules::classifier_ids` lists the counted classifiers first and the others after; ingest reads
every known score file, the snapshot freezes the configured ones, `decide` integrates only the
counted ones, and the page-1 table and the overview timeline show only the counted ones. A
classifier shown for information only keeps its own evidence page, marked as such.

MARLIN's score file is an assumed format (SRS-ING-009): `marlin_scores.csv` beside ROBIN's
files, written like them (millisecond `timestamp`, class scores 0–1, `number_probes`). It was
not available to check when this was built; the fixtures (`tests/fixtures/robin/LEUK001`, from
`make_leukaemia.py`) and the `SYN_` class labels are synthetic. Before clinical use the format
is checked against MARLIN's own output, the label map is written from MARLIN's 38 classes by a
haematopathologist, and the profile is validated like the CNS profile (HAZ-024).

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
| `concordant` | One class, with at least `concordant_min_high` high, stable classifiers, and no other class high and stable |
| `single_classifier` | One class, with at least one but fewer than `concordant_min_high` high, stable classifiers. With the default of 2 this is exactly one classifier. Also a majority call: without `discordant_if_high_in_other_family`, the largest group wins even when it has enough classifiers, but another class is also high and stable, so it is not concordant; the other classes are its candidates and the headline says MAJORITY CALL |
| `indeterminate` | Otherwise: data passed the gate but no classifier is high and stable |

For a call, `family` is the CNS5 family of the supporting classifiers and `cns5_type` is set only
when every supporting classifier agrees on it; otherwise the headline names the family.

**Molecular results** (`decide::molecular`, final reports only):

| Result | Rule |
|---|---|
| MGMT | `methylated` at or above `cutoff_pct + grey_zone_pct`, `unmethylated` at or below `cutoff_pct − grey_zone_pct`, otherwise `borderline`; `not assessable` below `min_sites` CpG sites. ROBIN's own status is shown, and a disagreement is a problem to resolve |
| MGMT figure | With `[mgmt] region` and a pileup, a lollipop per CpG and strand in the window (hollow below `min_site_coverage` reads), per-strand means over the window and each half, and the `[mgmt] sites` numbered. Descriptive only; it does not change the status (SRS-RPT-012) |
| Arm | As ROBIN 0.6, on log2(ploidy / expected) from `CNV.npy` with the bins `CNV2.npy` cannot map left out: arms with at least 40 % mappable bins, bins averaged up to 1 Mb, `gain` when the median is above `gain` and more than `min_arm_fraction` of bins are above it, `loss` likewise below `loss`; both arms alike make a whole-chromosome event. Y of a male sample is not called; nothing is called when the bins are wider than `max_bin_width` |
| Region | As ROBIN 0.6: each cytoband not over the centromere with at least 40 % mappable bins, `gain` at or above `gain`, `loss` at or below `loss`, neighbouring bands of the same state merged, with the panel genes overlapping |
| Signatures | `+7/−10` and `1p/19q codeletion`, from the arm calls |
| Gene | Every gene of the panel BED gets ROBIN's gene value (mean of its bins, or a single bin at least 3 × `gain` from 0); only `high-level gain` at or above `focal_gain` and `deep loss` at or below `focal_loss` are listed |
| Fusion | Panel candidates with at least `[fusion] min_reads` reads, named `GENE1::GENE2`; fewer reads are listed as not reported; genome-wide candidates outside the panel with enough reads are tabulated as not reported |
| Coverage | Mean and median panel target depth, targets below `[final] min_target_depth`, genome depth and enrichment, and the targets outside Tukey's fences (1.5 IQR) of the depths on their chromosome (chromosomes with at least 4 targets), as in ROBIN's report |
| ROBIN | Version in `[final] robin_versions`, export written by this build's exporter, every asset hashed and `ok` (RCM-010) |

Anything missing or failed is a problem in the proposal; `authorise --type final` refuses while
any remains.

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
| D7 | Panel BED found in the ROBIN install | Passed explicitly with `--panel-bed` | The operator names the file and its hash is recorded. The ROBIN version and asset check is done by the exporter, which runs in ROBIN's environment (D14); batman itself does not search for the ROBIN install. |
| D8 | — | `rules.toml` must define all four classifiers | A missing section would silently drop a classifier from integration. |
| D9 | MSRV 1.92 | MSRV 1.92, toolchain pinned to 1.97.0 | Typst 0.15 needs 1.92; CI checks the MSRV separately. |
| D10 | Report IDs from the store (`BAT-2026-00412`) | Issued reports get them from the store; drafts get `<prefix>-DRAFT-<8 hex>` from the snapshot ID, specimen and kind | A hashed draft ID is stable across re-renders and cannot be mistaken for an issued one. |
| D11 | PDF date from the authorisation time | A draft's document date is the data cut-off | A draft is not authorised; the cut-off keeps drafts byte-identical across re-renders. Issued reports use the authorisation time. |
| D12 | Laboratory fonts embedded | The laboratory's font files (`[report] fonts_dir`), else embedded Libertinus Serif and DejaVu Sans Mono from `typst-assets` | A draft must render before the laboratory supplies its fonts; the draft lists the fallback in its reviewer notes and provenance. Issuing refuses fallback fonts. |
| D13 | Time-point ladder from the report store | Final reports take the ladder and the agreement table from the store's issued reports of the specimen; provisional reports still take earlier snapshots with `--history` | A provisional report at 2 h usually has no earlier issued report, and its ladder shows the time points the result passed through. The final report closes the issued ones, so it must list exactly those (SRS-AUD-008). |
| D14 | Sequencing QC, bases sequenced and the ROBIN asset check in provisional reports | The ROBIN version and asset check, coverage and genome reads are in the final report; provisional reports print the run facts and CpG sites only | The asset check needs the exporter, run in ROBIN's environment, and the coverage files are written late in the run; neither is reliably there at 1–2 h. |
| D15 | `max_age` check at render | Checked by `authorise` (`[issue] max_age_minutes` in `rules.toml`) for provisional reports, not by drafts, amendments or final reports | It guards issuing a stale intraoperative result. An amendment corrects an issued report, often days later, and a final report is issued after histology, so their age is not a reason to refuse them. |
| D16 | Charts of value against time to scale, with a time-point ladder on page 1 | Timelines with equal spacing per time point, the call at each time point as a heading, and haloed points labelled with their statistics; earlier calls are recomputed from the report's snapshot | Reviewers read the report by time point; equal spacing keeps the early time points readable next to 24 h. Rewinding gives the same values as a snapshot at the earlier cut-off (tested), so the headings need no extra input files. |
| D17 | A `review` command that records the review | `review.toml` is written by the pathologist; `batman review` checks it and renders the reviewed draft, and `authorise` stores it | A file the pathologist edits is easier to review and correct than a long command line, and the stored copy is the record. |
| D18 | Report store location from the command line | `[store] path` in `lab.toml`, and a marker file the store must have | One configured store keeps the ID sequence unique; the marker stops writes to an unmounted share's empty mount point. |
| D19 | A tier override in either direction | An override can only lower the confidence the classifiers support, to high, caution or no call | batman must not be the vehicle for a class it did not call; the pathologist can still report any diagnosis in the integrated report. |
| D20 | Only the laboratory's own font files for issued reports | The `embedded` font set (Libertinus Serif, DejaVu Sans Mono, built in) may be chosen in `lab.toml`; a fallback is refused | Choosing the built-in fonts is a laboratory decision recorded in the hashed `lab.toml`; a silent fallback is not. |
| D21 | Molecular results as at the cut-off | MGMT, coverage, copy number and fusion files count if written by the cut-off plus `[final] settle_minutes` (by mtime); later files are left out and listed | ROBIN writes these files after the analysis that used reads up to a point; a file written a little after the cut-off still reflects data before it. The window is a rules value so it is validated and recorded. |
| D22 | CNV calls | ROBIN 0.6's whole-chromosome, arm and regional calls, two named signatures (+7/−10, 1p/19q codeletion) and high-level gains and deep losses of panel BED genes; amplification and homozygous deletion are worded as possible | ROBIN's own calls, so the report agrees with ROBIN; the expected copy number of X and Y follows ROBIN's sex estimate; nanopore bin values cannot prove amplification or homozygous deletion, and the copy number plot must be reviewed (`cnv_reviewed`). |
| D23 | Any authoriser for a final report | A final report needs `authorise_final = true` on the roster, `[integrated]` and `cnv_reviewed` in `review.toml`, and a comment wherever it differs from an issued earlier report | The final report is the reference result and closes the provisional ones (SRS-AUD-009, -010). |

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
| Software requirements | 75 | `SRS-CLI`, `-LOG`, `-ING`, `-SNP`, `-DEC`, `-CFG`, `-RPL`, `-JUR`, `-REQ`, `-RPT`, `-RND`, `-REV`, `-AUD`, `-EXP`, `-VAL`; each with its plan source or decision and software item |
| Software items | 7 | All active (CLI B, INGEST B, DECIDE C, REPORT B, AUDIT B, EXPORT B, VALIDATE B) |
| Hazards, situations, controls | 23 each | From plan §10 plus HAZ-017 (dates), HAZ-018 (unauthorised release), HAZ-019 (superseded or duplicate report), HAZ-020 to HAZ-022 (a molecular result not of the reported time point, a wrong MGMT, copy number or fusion call, a final report contradicting a provisional one unremarked) and HAZ-023 (validation overstating performance). 21 controls implemented, 2 partial |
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

## 10. Next version (phase 6: integrations)

Before phase 6, the laboratory runs `batman validate` on its own finished ROBIN runs. That is the
first check of the phase 4 formats against real ROBIN output, and the evidence for setting the
thresholds (D12); copy number and fusion calls are compared with the reference methods outside
batman until the cohort file carries their references.

Runs can also be replayed in real time into the laboratory's ROBIN fork with `robin-runner`
(`systest/`, D13), so that the whole chain is tested on real data before live use. See
[System tests](system-tests.md).

Phase 6 (plan §12), each with its own requirements and risk review:

1. **LIMS input:** the request from HL7 v2 or AU FHIR instead of `request.json` (D7).
2. **FHIR output:** a `DiagnosticReport` with the PDF and the coded result.
3. **PAdES signing** of issued reports (D4).
4. **SSO** for authorisers, mapped to the roster (D3).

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
