# batman

[![CI](https://github.com/esteinig/batman/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/esteinig/batman/actions/workflows/ci.yml)
[![Docs](https://github.com/esteinig/batman/actions/workflows/docs.yml/badge.svg?branch=main)](https://esteinig.github.io/batman/)
[![License: AGPL v3+](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue.svg)](LICENSE)

Clinical reporting for ROBIN nanopore methylation classification of CNS tumours.

batman turns [ROBIN](https://github.com/LooseLab/ROBIN)'s live output for one sample into a
frozen, time-pointed **snapshot**, applies laboratory-validated decision rules to it and
proposes a result for human review, and renders it as a PDF report (Typst, PDF/A-2a +
PDF/UA-1). A pathologist on the laboratory's roster reviews the draft and authorises it;
issued and amended reports are kept in an append-only store with manifests that `batman verify`
checks. The final report adds MGMT promoter methylation, copy number, fusions and coverage,
read from ROBIN's Python outputs by a small exporter built into batman, with the pathologist's
integrated diagnosis and its agreement with each issued provisional report. An acute leukaemia
profile (in development, synthetic data only) reports the MARLIN classifier against WHO-HAEM5
with the ICC term and the lineage. See the
[architecture](docs/src/developer-guide/architecture.md) for the roadmap.

> **Status: pre-release, not for clinical use.** ROBIN is research-use-only software. Reporting
> its output clinically needs local validation by the laboratory as an LDT or in-house device;
> batman supports that validation but does not replace it.

## Installation

Download a binary for Linux, macOS or Windows from the
[latest release](https://github.com/esteinig/batman/releases/latest), or build
from source (Rust 1.92 or newer):

```sh
cargo install --locked --git https://github.com/esteinig/batman
```

## Usage

```sh
# check the laboratory configuration
batman config-check --rules rules.toml --labels labels.csv --lab lab.toml --sample <robin_work_dir>/<sample_id>

# freeze a time point (T0 from master.csv) and decide on it
batman snapshot <robin_work_dir>/<sample_id> --at 2h --rules rules.toml \
    --panel-bed <robin>/resources/rCNS2_panel_name_uniq.bed -o snap_2h.json
batman decide --snapshot snap_2h.json --rules rules.toml --labels labels.csv

# render a DRAFT report for review (earlier snapshots make the time-point ladder)
batman render --snapshot snap_2h.json --history snap_1h.json --request request.json \
    --lab lab.toml --rules rules.toml --labels labels.csv -o draft_2h.pdf

# the pathologist's review, then issue into the store as the signed-in account
batman review --snapshot snap_2h.json --request request.json --lab lab.toml --rules rules.toml \
    --labels labels.csv --review review.toml -o reviewed_2h.pdf
batman store-init --lab lab.toml          # once
batman authorise --snapshot snap_2h.json --request request.json --lab lab.toml --rules rules.toml \
    --labels labels.csv --review review.toml
batman verify --store <store>

# the final report at 24 h: export ROBIN's copy number and fusion results in ROBIN's Python
batman exporter -o robin_export.py
conda run -n robin python -I robin_export.py <robin_work_dir>/<sample_id> \
    --out <robin_work_dir>/<sample_id>/batman_export.json
batman snapshot <robin_work_dir>/<sample_id> --at 24h --rules rules.toml \
    --panel-bed <robin>/resources/rCNS2_panel_name_uniq.bed -o snap_24h.json
batman authorise --type final --snapshot snap_24h.json --request request.json --lab lab.toml \
    --rules rules.toml --labels labels.csv --review review_final.toml

# validation: replay a finished run at fixed time points
batman replay <robin_work_dir>/<sample_id> --at 1h,2h,4h,8h,24h --rules rules.toml \
    --labels labels.csv --panel-bed <robin>/resources/rCNS2_panel_name_uniq.bed -o replay.csv

# validation: a cohort with known diagnoses, a threshold sweep, and the validation report
batman validate --cohort cohort.csv --rules rules.toml --labels labels.csv \
    --panel-bed <robin>/resources/rCNS2_panel_name_uniq.bed --lab lab.toml \
    --sweep sweep.toml -o validation/

batman --help
```

Full documentation: <https://esteinig.github.io/batman/>

## Development

```sh
cog install-hook --all     # commit-msg, pre-commit and pre-push hooks
cargo xtask lint           # rustfmt, clippy, rustdoc
cargo xtask test           # unit, integration and doc tests
cargo xtask trace --strict # medtrace traceability gate against compliance/
cargo xtask ci             # everything CI runs
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the branching model, commit conventions and the
tools to install.

## License

Copyright (C) 2026 esteinig

This program is free software: you can redistribute it and/or modify it under the terms of the
GNU Affero General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. See [LICENSE](LICENSE).
