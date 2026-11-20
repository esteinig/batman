#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draft, review, authorise and amend a provisional report, then authorise the final report, from
# the synthetic fixtures into a scratch store, as the account running the script. For CI
# (veraPDF on issued reports) and for examples; the fixtures are synthetic and the rules are
# approved here only for this demonstration.
#
# Usage: .github/scripts/issue-example.sh <output dir> [batman binary]
set -euo pipefail
out=${1:?output directory}
bin=${2:-target/debug/batman}
F=tests/fixtures
mkdir -p "$out"
sed -e 's/^version = "2026.1-draft"/version = "2026.1-example"/' \
    -e 's/^approved_by = ""/approved_by = "Example only (synthetic fixtures)"/' \
    -e 's/^max_age_minutes = 60/max_age_minutes = 4000000000/' \
    "$F/config/rules.toml" > "$out/rules.toml"
account=$(id -un)
{
  cat "$F/config/lab.toml"
  printf '\n[report]\nfonts = "embedded"\n\n[store]\npath = "store"\n\n'
  printf '[[staff]]\naccount = "%s"\nname = "Dr A Pathologist"\nrole = "Neuropathologist"\n' "$account"
  printf 'registration = "MED0000000001"\nreport = true\nauthorise = true\nauthorise_final = true\n'
} > "$out/lab.toml"
"$bin" -q snapshot "$F/robin/TEST001" --at 2h --rules "$out/rules.toml" \
  --panel-bed "$F/robin/resources/rCNS2_panel_name_uniq.bed" -o "$out/snap_2h.json"
cutoff=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["cutoff"])' "$out/snap_2h.json")
cat > "$out/review.toml" <<TOML
reported_by = "$account"
comment = "The methylation class supports the frozen-section impression. Correlate with the final histology."

[[verbal]]
given_by = "$account"
given_to = "Dr A Surgeon, neurosurgeon, theatre 3"
at = "$(python3 -c 'import datetime,sys; t=datetime.datetime.fromisoformat(sys.argv[1].replace("Z","+00:00")); print((t+datetime.timedelta(minutes=12)).isoformat())' "$cutoff")"
read_back = true
note = "Provisional methylation class: glioblastoma, IDH-wildtype."
TOML
sed -e 's/^comment = .*/comment = "Tumour content reassessed on the permanent sections."/' "$out/review.toml" > "$out/review-amended.toml"
printf '\n[result]\nconfidence = "caution"\nreason = "Tumour content about 30 %% on the permanent sections."\n' >> "$out/review-amended.toml"
args=(--snapshot "$out/snap_2h.json" --request "$F/config/request.json" --lab "$out/lab.toml"
      --rules "$out/rules.toml" --labels "$F/config/labels.csv")
"$bin" -q store-init --lab "$out/lab.toml"
"$bin" -q review "${args[@]}" --review "$out/review.toml" -o "$out/reviewed-draft.pdf"
"$bin" -q authorise "${args[@]}" --review "$out/review.toml" -o "$out/issued.pdf" | tee "$out/authorise.txt"
id=$(awk '{print $1}' "$out/authorise.txt")
"$bin" -q amend --report "$id" --reason "Confidence lowered after review of the permanent sections" \
  "${args[@]}" --review "$out/review-amended.toml" -o "$out/amended.pdf"
cp "$out/store/reports/$id/v1/report-superseded.pdf" "$out/superseded.pdf"

# The final report at 24 h. The MGMT and coverage files are dated 4 h 30 min after T0, as ROBIN
# would have written them (a checkout dates them now, after every cut-off).
cp -R "$F/robin/TEST001" "$out/TEST001"
t0=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["t0"])' "$out/snap_2h.json")
written=$(python3 -c 'import datetime,sys; t=datetime.datetime.fromisoformat(sys.argv[1].replace("Z","+00:00")); print((t+datetime.timedelta(minutes=270)).strftime("%Y%m%d%H%M.%S"))' "$t0")
for f in 1_mgmt.csv 1_mgmt.bed 2_mgmt.csv 2_mgmt.bed target_coverage.csv coverage_main.csv; do
  TZ=UTC touch -t "$written" "$out/TEST001/$f"
done
"$bin" -q snapshot "$out/TEST001" --at 24h --rules "$out/rules.toml" \
  --panel-bed "$F/robin/resources/rCNS2_panel_name_uniq.bed" -o "$out/snap_24h.json"
cat > "$out/review-final.toml" <<TOML
reported_by = "$account"
comment = "Integrated with the permanent sections and the immunohistochemistry."
cnv_reviewed = true

[integrated]
diagnosis = "Glioblastoma, IDH-wildtype"
histology = "Glioblastoma"
grade = "CNS WHO grade 4"
molecular = "IDH wild type; MGMT promoter methylated; +7/-10; EGFR amplification; FGFR3::TACC3"
TOML
final=(--snapshot "$out/snap_24h.json" --request "$F/config/request.json" --lab "$out/lab.toml"
       --rules "$out/rules.toml" --labels "$F/config/labels.csv" --type final)
"$bin" -q review "${final[@]}" --review "$out/review-final.toml" -o "$out/final-draft.pdf"
"$bin" -q authorise "${final[@]}" --review "$out/review-final.toml" -o "$out/final.pdf" | tee "$out/authorise-final.txt"
"$bin" -q verify --store "$out/store" | tee "$out/verify.txt"

# The acute leukaemia profile: MARLIN on the synthetic run LEUK001 (synthetic classes; MARLIN's
# score format is assumed), issued at 2 h, plus a draft with a low blast percentage. A separate
# laboratory file and store, with a haematopathologist on the roster.
L="$out/leukaemia"
mkdir -p "$L"
sed -e 's/^version = "2026.1-draft"/version = "2026.1-example"/' \
    -e 's/^approved_by = ""/approved_by = "Example only (synthetic fixtures)"/' \
    -e 's/^max_age_minutes = 60/max_age_minutes = 4000000000/' \
    "$F/config/rules_leukaemia.toml" > "$L/rules.toml"
{
  sed -e 's/^name = "Test Neuropathology Laboratory"/name = "Test Haematopathology Laboratory"/' "$F/config/lab.toml"
  printf '\n[report]\nfonts = "embedded"\n\n[store]\npath = "store"\n\n'
  printf '[[staff]]\naccount = "%s"\nname = "Dr C Haematopathologist"\nrole = "Haematopathologist"\n' "$account"
  printf 'registration = "MED0000000002"\nreport = true\nauthorise = true\nauthorise_final = true\n'
} > "$L/lab.toml"
"$bin" -q snapshot "$F/robin/LEUK001" --at 2h --rules "$L/rules.toml" \
  --panel-bed "$F/robin/resources/AML_panel_name_uniq.bed" -o "$L/snap_2h.json"
cat > "$L/review.toml" <<TOML
reported_by = "$account"
comment = "Methylation class consistent with the blast morphology. NPM1 mutation analysis to follow."
TOML
largs=(--snapshot "$L/snap_2h.json" --request "$F/config/request_leukaemia.json" --lab "$L/lab.toml"
       --rules "$L/rules.toml" --labels "$F/config/labels_leukaemia.csv")
"$bin" -q store-init --lab "$L/lab.toml"
"$bin" -q review "${largs[@]}" --review "$L/review.toml" -o "$out/leukaemia-draft.pdf"
"$bin" -q authorise "${largs[@]}" --review "$L/review.toml" -o "$out/leukaemia-issued.pdf" > "$L/authorise.txt"
python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); r["specimen"]["blast_pct"]=12; json.dump(r,open(sys.argv[2],"w"),indent=2)' \
  "$F/config/request_leukaemia.json" "$L/request-low-blasts.json"
"$bin" -q render --snapshot "$L/snap_2h.json" --request "$L/request-low-blasts.json" --lab "$L/lab.toml" \
  --rules "$L/rules.toml" --labels "$F/config/labels_leukaemia.csv" -o "$out/leukaemia-low-blasts.pdf"
