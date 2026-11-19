#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Draft, review, authorise and amend a report from the synthetic fixtures into a scratch store,
# as the account running the script. For CI (veraPDF on issued reports) and for examples; the
# fixtures are synthetic and the rules are approved here only for this demonstration.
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
  printf 'registration = "MED0000000001"\nreport = true\nauthorise = true\n'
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
"$bin" -q verify --store "$out/store" | tee "$out/verify.txt"
