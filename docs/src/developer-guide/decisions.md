# Decisions

This page records the answers to the open decisions in §13 of the reporting plan. Each entry
gives the recommendation, why, what batman already does about it and what the laboratory still
has to confirm. Recommendations are the developers' proposal; the laboratory director accepts or
changes them, and the accepted version is the one the validation plan cites.

Australia is the primary jurisdiction. The United Kingdom, United States and European Union are
supported as alternative profiles (D1).

| # | Decision | Recommendation | State |
|---|---|---|---|
| D1 | Jurisdiction | AU primary; UK, US and EU profiles. Class 3 TGA in-house IVD; NATA scope extension | **Decided.** Profiles implemented (SRS-JUR-001, SRS-CFG-003) |
| D2 | Integrated tier or per-classifier only | Integrated tier with per-classifier detail; human review mandatory | Implemented; overrides only lower the confidence and both are printed (SRS-REV-002, SRS-REV-003) |
| D3 | Authoriser identity | Hospital single sign-on identity of the operating system account, mapped to a roster in `lab.toml` | Implemented (SRS-AUD-003); roster entries to be set by the laboratory |
| D4 | Signature method | Electronic authorisation record bound to the report hash; no scanned signatures | Implemented in the manifest (SRS-AUD-002) |
| D5 | Time points | 1 h, 2 h and 4 h provisional, then final. Validation replay at 30 min, 1, 2, 4, 8, 12 and 24 h | **Replay points decided** and in `rules.toml` (SRS-RPL-001) |
| D6 | Embed `model.json` in the PDF | No; PDF/A-2a with a sidecar manifest | Implemented: PDF/A-2a + PDF/UA-1 (SRS-RND-002) with the model, snapshot and manifest beside it in the store (SRS-AUD-002) |
| D7 | Request input | Manual JSON in v1; HL7 V2 or AU FHIR from the LIS later | Phase 2, then phase 5 |
| D8 | Language, dates and times | en-AU; `03-Nov-2026`; `14:32 AEDT` | Implemented (SRS-JUR-002, SRS-JUR-003) |
| D9 | Branding and fonts | Source fonts by default, Sarasa Gothic as the alternative set; lab logo; colour-blind-safe palette | Implemented in draft rendering (SRS-RPT-001, SRS-RND-001) |
| D10 | Retention and store location | Reports and their records at least 10 years and past age 25 for children; raw data 4 years; append-only store on a backed-up laboratory share | Minimum enforced in `lab.toml`; append-only store implemented (SRS-AUD-001); share to be chosen by the laboratory |
| D11 | Multi-panel extension | Not before v1 is validated and in service | Deferred |
| D12 | Thresholds and data gates | Set with `batman validate` at the D5 replay points on the laboratory's retrospective cohort; molecular thresholds against the laboratory's reference methods | Tooling implemented (SRS-VAL-001 to -005); values open (laboratory) |

## D1. Jurisdiction

**Recommendation:** Australia (`jurisdiction = "AU"` in `lab.toml`), with the UK, US and EU
profiles kept so that the same build serves collaborating sites.

A profile sets the defaults (language, paper, date style, usual accreditation body, labels) and
the `lab.toml` fields that must be filled before a report can be issued:

| | AU | UK | US | EU |
|---|---|---|---|---|
| Language | en-AU | en-GB | en-US | en |
| Paper | A4 | A4 | Letter | A4 |
| Date | `03-Nov-2026` | `03-Nov-2026` | `Nov 03, 2026` | `03-Nov-2026` |
| Accreditation | NATA (AS ISO 15189) | UKAS (ISO 15189) | CAP, where held | National body (EN ISO 15189) |
| Required in `lab.toml` | Address, accreditation number, regulatory statement, TGA in-house IVD class | Address, accreditation number, regulatory statement | Address, CLIA number, regulatory statement | Address, accreditation number, regulatory statement |
| Framework | TGA in-house IVD; NPAAC | UK MDR 2002 health institution exemption | CLIA laboratory-developed test | IVDR Article 5(5) |
| Report retention minimum enforced | 10 years | (lab policy) | (lab policy) | (lab policy) |

The regulatory statement is always the laboratory's own wording; batman never writes regulatory
text. `batman config-check --lab lab.toml` reports every missing or invalid field.

**Decided for Australia (19-Nov-2026):**

- The test is a **Class 3 TGA in-house IVD** (`in_house_ivd_class = 3`). The TGA lists human
  genetic tests as an example of a Class 3 in-house IVD. Class 3 is exempt from ARTG inclusion
  but needs NATA accreditation to ISO 15189, compliance with the NPAAC standards and notification
  to the TGA. `config-check` warns if class 4 (which needs ARTG inclusion) is ever set.
- The laboratory will apply for a **NATA scope extension** to cover the test.

**Still to do for Australia:**

- Record the classification rationale against Schedule 2A of the Therapeutic Goods (Medical
  Devices) Regulations 2002 in the validation file.
- Notify the TGA of the in-house IVD, naming batman and ROBIN with their versions (the TGA
  notification template has a software and version column), and update the notification when
  a new batman version is released for clinical use.
- Validate under the NPAAC *Requirements for the Development and Use of In-House IVDs* (5th
  edition, 2025, in force April 2026). The methylation classifiers are non-transparent
  algorithms, so the NPAAC multivariate index assay provisions probably apply.
- Watch the 6th edition of those requirements and the new National Pathology Standards, both due
  to commence in July 2027.
- If any part of the test is not fully validated, the report must say that its diagnostic
  validity has not been established (NPAAC *Requirements for Medical Pathology Services*). The
  provisional template carries a slot for that statement.

## D2. Integrated tier

**Recommendation:** report the integrated state (concordant, single classifier, discordant,
indeterminate, insufficient data) as the headline, with every classifier's top class, score,
tier, CpG count and stability underneath.

The integrated state is what a neurosurgeon will read first, and showing it with the evidence
beneath is more transparent than leaving each reader to integrate four classifiers. The engine
only proposes: a pathologist reviews and authorises every report (D3, D4), and `auto_tier =
false` in `rules.toml` suspends automated tiering. SWI-DECIDE stays at safety class C until the
ISO 14971 risk analysis shows the review and the risk controls justify a lower class.

## D3. Authoriser identity

**Recommendation:** batman takes the identity of the person running `authorise` from the
operating system account, which the hospital's single sign-on already controls, and looks it up
in a roster in `lab.toml` (name, role, AHPRA registration number). batman stores no passwords. A
person not on the roster cannot authorise. Handing authorisation to the laboratory information
system (LIS) is a later option once reports flow through it (D7).

## D4. Signature method

**Recommendation:** an electronic authorisation record: who authorised, their role and
registration number, when, and the SHA-256 of the exact PDF released, kept in the append-only
store. No scanned signature images. PAdES digital signatures can be added later if a recipient
system requires them.

ISO 15189 and NPAAC ask that the person releasing a result is identifiable and authorised; they
do not ask for a handwritten or cryptographic signature. A record bound to the report hash shows
who released which bytes.

## D5. Time points

**Recommendation:** keep the plan's 1 h, 2 h and 4 h provisional reports and a final report.
They are set in `rules.toml` (`[timepoints]`), so the laboratory can change them without a code
change.

**Decided (19-Nov-2026):** the validation replays every retrospective run at **30 min, 1 h, 2 h,
4 h, 8 h, 12 h and 24 h**. These are `[timepoints] replay` in `rules.toml`, and `batman replay`
uses them when `--at` is not given:

```toml
[timepoints]
provisional = ["1h", "2h", "4h"]
interim = ["8h"]
final = "24h"
replay = ["30m", "1h", "2h", "4h", "8h", "12h", "24h"]
```

The replay shows the call rate, accuracy and time to a reportable call at each point. The 30 min
and 12 h points bracket the reported ones: if 30 min already gives reliable calls, an earlier
provisional report can be considered; if 12 h adds little over 8 h, the interim report can
stay at 8 h. The provisional schedule is confirmed or changed from those results.

## D6. Embedding `model.json`

**Recommendation:** do not embed it in v1. Produce PDF/A-2a (with PDF/UA) and keep the report
model, snapshot and manifest next to the PDF in the store, each identified by SHA-256.
Embedding needs PDF/A-3 and makes the PDF the only carrier of the data; a sidecar is easier to
verify and to migrate.

## D7. Request input

**Recommendation:** a manual `request.json` (patient identifiers, requester, specimen) in v1,
checked against the snapshot's sample ID. Later, take the request from the LIS. NPAAC's
*Requirements for Information Communication and Reporting* (6th edition, 2026) make HL7 V2.4 the
minimum for electronic exchange in Australia, with AU FHIR as an option, so an HL7 V2 order
message or a FHIR ServiceRequest is the natural interface.

## D8. Language, dates and times

**Recommendation:** Australian English (en-AU), dates as `03-Nov-2026`, times on the 24-hour
clock with the zone in force (`14:32 AEDT`).

NPAAC's communication requirements show dates with a month abbreviation (`30-Jan-14`) rather
than numerals; batman uses a four-digit year so no century is implied. Numeric dates such as
`03/11/2026` are never produced, in any profile, because they read differently in Australia and
the US (HAZ-017). Times are stored in UTC and shown in the laboratory's zone using a time zone
database bundled with batman, so a report reads the same on every machine. The other profiles
use en-GB, en-US (`Nov 03, 2026`) or en; ISO dates (`2026-11-03`) are available as an override.

## D9. Branding and fonts

**Recommendation:** use the `source` font set by default and offer Sarasa Gothic as the
alternative set; take the logo from the laboratory; use a colour-blind-safe palette in which
colour is never the only cue.

The font set is chosen in `lab.toml`:

```toml
[report]
fonts = "source"      # or "sarasa"
# orthography = "SC"  # sarasa only: SC, TC, HC, J, K or CL
```

| Set | Text | Headings | Identifiers and tables | Scripts |
|---|---|---|---|---|
| `source` (default) | Source Sans 3 | Source Serif 4 | JetBrains Mono | Latin, Greek, Cyrillic |
| `sarasa` | Sarasa UI | Sarasa UI | Sarasa Mono | Adds Chinese, Japanese and Korean |

[Sarasa Gothic](https://picaq.github.io/sarasa/) (be5invis, built from Source Han Sans and
Iosevka) comes in Gothic, UI, Mono, Term and Fixed families, five weights, and six regional
orthographies (SC, TC, HC, J, K, CL). Its Mono family sets Latin at exactly half the width of a
CJK character, so tables of IDs and scores stay aligned even with CJK text. Choose it when
patient names or comments arrive in Chinese, Japanese or Korean script; with the `source` set
those characters would not render. It is distributed under the SIL Open Font License according
to its repository; confirm the licence file of the release you pin before deployment.

Both sets are open-licensed so they can be embedded in PDF/A. The laboratory supplies the font
files in the directory named by `[report] fonts_dir` in `lab.toml`, and batman records each
file's SHA-256 in the report's provenance. Until it does, drafts use two fallbacks embedded in
batman (Libertinus Serif for text, DejaVu Sans Mono for tables) and say so in the reviewer
notes; issuing a report with fallback fonts will be refused (phase 3). The Sarasa files are large (CJK coverage); the PDF embeds
only the glyphs used.

## D10. Retention and store location

**Recommendation:**

| Record | Keep at least | Basis (NPAAC *Retention*, 9th ed. 2022) |
|---|---|---|
| Reports, with their snapshot, report model, manifest and authorisation record | 10 years, and for a child until 7 years after they turn 18 if that is longer | Anatomical pathology reports (2.1); somatic genetic reports (6.1) |
| Rules and label map versions in force for any report | As long as the reports that cite them | Methods kept 4 years after superseded with full history (1.4); kept longer here because reports refer to them |
| Raw ROBIN inputs (FASTQ, BAM) | 4 years from the report | 6.7 |
| VCF and other variant files | 10 years | 6.7 |
| QC records, request forms | 4 years | 1.2, 1.5 |

CNS tumours are common in children, so the paediatric rule matters. batman's store never
deletes; disposal follows the laboratory's records policy. `lab.toml` refuses a
`retention_years` below 10 in the AU profile. Store location: a laboratory-controlled network
share with backups, not the sequencing workstation.

## D11. Multi-panel extension

**Recommendation:** not before v1 is validated and in clinical service. The seam is now the
assay profile (architecture §5.9): the acute leukaemia profile with MARLIN is built and tested on
synthetic data, at the laboratory's request, but needs MARLIN's real output format, a label map
from MARLIN's classes and its own validation before clinical use.

## D12. Thresholds and data gates

The example `rules.toml` carries placeholder data gates (`min_probes = 0`), which
`config-check` flags. The laboratory sets `tier_high`, `tier_medium`, `min_probes` and the
stability rule from `batman validate` (a replay of its retrospective cohort at the D5 replay
points against the known diagnoses, with a threshold sweep against its acceptance criteria),
signs the validation report, and approves the file (`approved_by`). Non-draft reports need approved rules.

The final report adds the molecular thresholds: `[mgmt]` (`cutoff_pct`, `grey_zone_pct`,
`min_sites`), `[cnv]` (arm `gain`, `loss` and `min_arm_fraction`, the focal thresholds and the
genes, `max_bin_width`), `[fusion] min_reads` and `[final]` (`settle_minutes`,
`min_target_depth`, the accepted `robin_versions`). The test rules start from ROBIN 0.6.0's own
values (MGMT 25 %, arm median ±0.3 over 40 % of bins, 4 supporting reads); the laboratory
confirms or replaces them against its reference methods (pyrosequencing or array MGMT, array copy
number, RNA fusion panel) and records them in the same validation report.

The MGMT promoter figure takes its window and numbered CpGs from `[mgmt] region` and `sites`. The
example values are ROBIN 0.6.0's own report window (`chr10:129,466,536–129,467,536`, hg38) and
the four CpGs its GUI labels; the laboratory confirms them against its reference assembly and its
MGMT assay (for example the pyrosequencing CpGs) before the figure is used. The figure is
descriptive and plays no part in the MGMT call.

## D13. System tests with simulated runs

**Question:** how to test batman end to end on real ROBIN output before live use, without
waiting for live cases.

**Decision:** replay finished runs in real time into the laboratory's ROBIN fork with
`robin-runner` (`systest/`). The replay starts the run now (`DT` and read times moved, a new
sample ID in `LB`), so ROBIN's files and timestamps fall where a live run's would. batman's time
points then apply unchanged, and `batman validate` scores the result against the known diagnosis.
The tool is test tooling, kept in this repository so that it is versioned with the batman build
it tests. It runs in ROBIN's environment and does not affect the device software.

**Consequences:** time-to-call and threshold evidence come from real-time replays only; faster
replays are rehearsals. The first live runs are still verified separately, because MinKNOW's
chunking, adaptive sampling and machine load are not simulated.

## Sources

- NPAAC, [Pathology standards](https://www.safetyandquality.gov.au/pathology) (current and
  upcoming editions).
- NPAAC, [Requirements for Information Communication and Reporting, 6th ed.
  2026](https://www.safetyandquality.gov.au/sites/default/files/2026-08/Requirements-for-Information-Communication-and-Reporting-sixth-edition-2026.pdf).
- NPAAC, [Requirements for the Retention of Laboratory Records and Diagnostic Material, 9th ed.
  2022](https://www.safetyandquality.gov.au/sites/default/files/2022-04/retention_standard_ninth_edition_2022.pdf).
- NPAAC, [Requirements for Medical Pathology Services, 3rd ed.
  2018](https://www.safetyandquality.gov.au/sites/default/files/2026-08/requirements-for-medical-pathology-services-third-edition-2018.PDF)
  (the report and not-fully-validated clauses should be checked against the PDF before they are
  cited in the validation plan).
- TGA, [Regulatory requirements for in-house IVDs, v3.0
  (2024)](https://www.tga.gov.au/sites/default/files/regulatory-requirements-in-house-ivds.pdf).
- ICCR, [CNS molecular information dataset, 2nd ed.
  v2.1](https://www.iccr-cancer.org/wp-content/uploads/2026/03/ICCR-CNS-Molecular-Information-2nd-ed-v2.1-hyperlink.pdf)
  (structured reporting reference used by the RCPA).
- [Sarasa Gothic specimen](https://picaq.github.io/sarasa/) and
  [repository](https://github.com/be5invis/Sarasa-Gothic).
