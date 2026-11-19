#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Validate a synthetic cohort made from the TEST001 fixture: the same run under four known
# diagnoses (correct, type wrong, wrong family) and a run cut short, with a small threshold
# sweep. For CI (veraPDF on the validation report) and for examples; the results describe the
# fixture, not ROBIN.
#
# Usage: .github/scripts/validate-example.sh <output dir> [batman binary]
set -euo pipefail
out=${1:?output directory}
bin=${2:-target/debug/batman}
F=tests/fixtures
mkdir -p "$out/runs"
for r in RUN_A RUN_B RUN_C RUN_D; do
  cp -R "$F/robin/TEST001" "$out/runs/$r"
  chmod -R u+w "$out/runs/$r"
  sed -i.bak "s/\"TEST001\"/\"$r\"/" "$out/runs/$r/master.csv"
  sed -i.bak "s/\"sample_id\": \"TEST001\"/\"sample_id\": \"$r\"/" "$out/runs/$r/batman_export.json"
  rm -f "$out/runs/$r"/*.bak
  # Molecular files written 4 h 30 min after T0 (2026-11-03T12:31:02Z), as ROBIN would.
  for f in 1_mgmt.csv 1_mgmt.bed 2_mgmt.csv 2_mgmt.bed target_coverage.csv coverage_main.csv; do
    TZ=UTC touch -t 202611031701.02 "$out/runs/$r/$f"
  done
done
for f in sturgeon_scores.csv nanodx_scores.csv PanNanoDX_scores.csv random_forest_scores.csv; do
  head -n 3 "$out/runs/RUN_D/$f" > "$out/runs/RUN_D/$f.tmp"
  mv "$out/runs/RUN_D/$f.tmp" "$out/runs/RUN_D/$f"
done
cat > "$out/cohort.csv" <<'CSV'
run_id,sample_dir,family,type,mgmt
RUN_A,runs/RUN_A,Adult-type diffuse glioma,"Glioblastoma, IDH-wildtype",methylated
RUN_B,runs/RUN_B,Adult-type diffuse glioma,"Astrocytoma, IDH-mutant",unmethylated
RUN_C,runs/RUN_C,Embryonal tumour,"Medulloblastoma, SHH-activated",
RUN_D,runs/RUN_D,Adult-type diffuse glioma,,
CSV
cat > "$out/sweep.toml" <<'TOML'
[grid]
"classifier.*.min_probes" = [1000, 5000, 20000]
"integrate.concordant_min_high" = [1, 2]
"mgmt.cutoff_pct" = [25.0, 35.0]

[acceptance]
max_wrong_pct = 30.0
min_call_pct = { "2h" = 50.0 }
min_mgmt_agreement_pct = 50.0
TOML
{
  cat "$F/config/lab.toml"
  printf '\n[report]\nfonts = "embedded"\n'
} > "$out/lab.toml"
"$bin" -q validate --cohort "$out/cohort.csv" --rules "$F/config/rules.toml" \
  --labels "$F/config/labels.csv" --panel-bed "$F/robin/resources/rCNS2_panel_name_uniq.bed" \
  --lab "$out/lab.toml" --sweep "$out/sweep.toml" -o "$out/validation"
