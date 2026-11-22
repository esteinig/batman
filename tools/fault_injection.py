# SPDX-License-Identifier: AGPL-3.0-or-later
"""Fault injection for the verification suites of the decision engine and the plots.

Each fault is a small, deliberate error in batman's source, of the kind a slip in a later change
could make (an inclusive threshold made exclusive, a cut-off that lets one more update in, a
line drawn across a gap). For each fault the script changes the file, runs the verification
suites, records whether they failed, and puts the file back. Every fault must be caught; one
that is not shows a gap in the tests.

    python3 tools/fault_injection.py [--out report.md]

Run from the repository root with a clean working tree; the source is restored after each
fault, also when the run is interrupted.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

SUITES = "binary(verify_decision) | binary(verify_scenarios) | binary(verify_charts)"

# (id, requirement, file, original text, faulty text, what the fault does)
FAULTS = [
    ("F01", "SRS-DEC-002", "src/decide/tiers.rs", "top_pct >= rules.tier_high", "top_pct > rules.tier_high",
     "High tier threshold made exclusive"),
    ("F02", "SRS-DEC-002", "src/decide/tiers.rs", "top_pct >= rules.tier_medium", "top_pct > rules.tier_medium",
     "Medium tier threshold made exclusive"),
    ("F03", "SRS-DEC-001", "src/decide/gates.rs", "Some(n) => n >= rules.min_probes", "Some(n) => n > rules.min_probes",
     "Data gate made exclusive"),
    ("F04", "SRS-DEC-003", "src/decide/stability.rs", "updates >= rules.min_stable_updates",
     "updates > rules.min_stable_updates", "Stability needs one update more"),
    ("F05", "SRS-DEC-003", "src/decide/stability.rs", "seconds >= i64::from(rules.min_stable_minutes) * 60",
     "seconds > i64::from(rules.min_stable_minutes) * 60", "Stability needs a second more"),
    ("F06", "SRS-SNP-002", "src/snapshot/asof.rs", "series.rows.iter().filter(|r| r.time <= cutoff)",
     "series.rows.iter().filter(|r| r.time < cutoff)", "Update exactly at the cut-off left out"),
    ("F07", "SRS-SNP-002", "src/snapshot/asof.rs", "series.rows.iter().filter(|r| r.time <= cutoff)",
     "series.rows.iter().filter(|r| r.time <= cutoff + jiff::SignedDuration::from_secs(60))",
     "Updates up to a minute after the cut-off used"),
    ("F08", "SRS-SNP-003", "src/snapshot/asof.rs", "Ordering::Equal => a.label.cmp(&b.label)",
     "Ordering::Equal => b.label.cmp(&a.label)", "Ties go to the label that sorts last"),
    ("F09", "SRS-DEC-004", "src/decide/mod.rs", "gate.passed && label.is_some()", "gate.passed",
     "Unmapped label contributes"),
    ("F10", "SRS-DEC-001", "src/decide/mod.rs", "gate.passed && label.is_some()", "label.is_some()",
     "Result below the data gate contributes"),
    ("F11", "SRS-DEC-005", "src/decide/integrate.rs", "supporting.len() >= min_high && high.len() == 1",
     "supporting.len() >= min_high", "Majority call reported as concordant"),
    ("F12", "SRS-DEC-005", "src/decide/integrate.rs", "if rules.discordant_if_high_in_other_family {",
     "if !rules.discordant_if_high_in_other_family {", "Discordance rule inverted"),
    ("F13", "SRS-DEC-005", "src/decide/integrate.rs", ".all(|l| Some(&l.cns5_type) == first_type.as_ref())",
     ".any(|l| Some(&l.cns5_type) == first_type.as_ref())", "Type named although supporting types differ"),
    ("F14", "SRS-DEC-005", "src/decide/integrate.rs", "        result.state = IntegratedState::InsufficientData;\n        return result;",
     "        result.state = IntegratedState::Indeterminate;\n        return result;", "No-data state reported as indeterminate"),
    ("F15", "SRS-DEC-007", "src/decide/stability.rs", "&& tier(top.pct, rules) == Tier::High",
     "&& tier(top.pct, rules) >= Tier::Medium", "First reportable time from a medium tier"),
    ("F16", "SRS-ING-002", "src/ingest/robin/scores.rs", "scores_pct.push(to_percent(raw, factor));",
     "scores_pct.push((raw * factor).clamp(0.0, 100.0));", "Scores scaled without rounding"),
    ("F17", "SRS-SNP-005", "src/snapshot/asof.rs", ".filter(|p| p.time <= cutoff)\n        .cloned()",
     ".filter(|p| p.time < cutoff)\n        .cloned()", "Rewound time points leave out the update at their cut-off"),
    ("F18", "SRS-RPT-006", "src/report/charts.rs", "(i as f64 + 0.5) / k", "(i as f64 + 1.0) / k",
     "Time points drawn at the right edge of their columns"),
    ("F19", "SRS-RPT-006", "src/report/charts.rs", "None if !run.is_empty() => segments.push(std::mem::take(&mut run)),",
     "None if !run.is_empty() => {}", "Lines drawn across gaps in the data"),
    ("F20", "SRS-RPT-006", "src/report/charts.rs", "(0..max).map(|i| points[i * last / (max - 1)])",
     "(0..max).map(|i| points[i * last / max])", "Downsampling drops the last update"),
    ("F21", "SRS-RPT-006", "src/report/charts.rs", "strong: stage.proposal.integrated.supporting.contains(&id),",
     "strong: d.stable,", "Overview rings stable points instead of supporting ones"),
    ("F22", "SRS-RPT-006", "src/report/charts.rs", "if d.gate.passed { \"\" } else { \" · below gate\" }",
     "\"\"", "Overview labels omit a failed data gate"),
    ("F23", "SRS-RPT-006", "src/report/charts.rs", "            y: score,\n            color: class_color(top).into(),",
     "            y: snap.top_pct.unwrap_or(score),\n            color: class_color(top).into(),",
     "Classifier markers at the report's own score instead of the time point's"),
    ("F24", "SRS-RPT-006", "src/report/charts.rs", "gates.entry(gate).or_default().push(style(id).2);",
     "gates.entry(5000).or_default().push(style(id).2);", "Gate line not taken from the rules"),
    ("F25", "SRS-RPT-013", "src/report/mod.rs", "        e.0 += pct;", "        e.0 = pct;",
     "Lineage bar shows one class instead of the sum"),
]


def run_suites() -> bool:
    """True when the suites pass."""
    r = subprocess.run(
        ["cargo", "nextest", "run", "--no-fail-fast", "-E", SUITES],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    return r.returncode == 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=None)
    args = ap.parse_args()
    if not run_suites():
        print("the suites fail on the unchanged source: fix that first", file=sys.stderr)
        return 2
    rows = []
    missed = 0
    for fid, req, path, old, new, what in FAULTS:
        f = Path(path)
        text = f.read_text()
        if text.count(old) != 1:
            rows.append((fid, req, what, "NOT APPLIED (source changed)"))
            missed += 1
            continue
        try:
            f.write_text(text.replace(old, new))
            caught = not run_suites()
        finally:
            f.write_text(text)
        rows.append((fid, req, what, "caught" if caught else "MISSED"))
        missed += 0 if caught else 1
        print(f"{fid} {what}: {'caught' if caught else 'MISSED'}", flush=True)
    lines = ["| Fault | Requirement | Injected error | Result |", "|---|---|---|---|"]
    lines += [f"| {a} | {b} | {c} | {d} |" for a, b, c, d in rows]
    report = "\n".join(lines) + "\n"
    if args.out:
        args.out.write_text(report)
    print(report)
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main())
