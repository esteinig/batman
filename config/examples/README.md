# Example laboratory configuration

These files show the format batman reads. They are **not** validated configuration and must
not be used for patient reports.

| File | Owner | Content |
|---|---|---|
| `rules.toml` | Validation lead | Expected panel and BED hash, time points, data gates, tier thresholds, stability, concordance, `auto_tier` |
| `lab.toml` | Laboratory director | Name, address, jurisdiction (AU, UK, US, EU), time zone, report ID prefix, retention, accreditation, regulatory statement and TGA class, date style, paper, font set (`source` or `sarasa`); see [Decisions](../../docs/src/developer-guide/decisions.md) |
| `labels.csv` | Neuropathologist | `classifier,raw_label,cns5_family,cns5_type,display_name`; the rows here are synthetic labels matching the test fixtures, not ROBIN's real class names |

Check a configuration with:

```sh
batman config-check --rules rules.toml --labels labels.csv --lab lab.toml --sample <robin_work_dir>/<sample_id>
```

`request.json` and `review.toml` arrive with report rendering and the report
lifecycle (roadmap phases 2 and 3).
