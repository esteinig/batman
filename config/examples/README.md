# Example laboratory configuration

These files show the format batman reads. They are **not** validated configuration and must
not be used for patient reports.

| File | Owner | Content |
|---|---|---|
| `rules.toml` | Validation lead | Expected panel and BED hash, time points, data gates, tier thresholds, stability, concordance, `auto_tier` |
| `lab.toml` | Laboratory director | Name, address, jurisdiction (AU, UK, US, EU), time zone, report ID prefix, retention, accreditation, regulatory statement and TGA class, date style, paper, font set (`source`, `sarasa` or `embedded`), report store and the roster of who may report and authorise; see [Decisions](../../docs/src/developer-guide/decisions.md) |
| `request.json` | Laboratory information system or manual entry | Patient (names, identifier, date of birth, sex), specimen (number, ROBIN sample ID, type, site, collection and receipt times with offsets), requester, clinical details. Synthetic example only |
| `review.toml` | Reporting pathologist, per report | Reporter (roster account), comment, verbal communications, optional override of the proposed confidence with a reason |
| `labels.csv` | Neuropathologist | `classifier,raw_label,cns5_family,cns5_type,display_name`; the rows here are synthetic labels matching the test fixtures, not ROBIN's real class names |
| `labels.robin-full.csv` | Neuropathologist and haematopathologist | Every class of Sturgeon, NanoDX, PanNanoDX, the random forest and MARLIN under ROBIN's real class names (493 rows), with WHO CNS5 or WHO-HAEM5 family and type, the ICC term and lineage for MARLIN, and provenance columns. Written by `tools/labels/make_labels.py`; for testing, not validated (see `tools/labels/README.md`) |

Check a configuration with:

```sh
batman config-check --rules rules.toml --labels labels.csv --lab lab.toml --sample <robin_work_dir>/<sample_id>
```

Render a draft with `batman render`, check a review with `batman review`, and issue with
`batman authorise` (see the usage guide).
