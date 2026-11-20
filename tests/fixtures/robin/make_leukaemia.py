# SPDX-License-Identifier: AGPL-3.0-or-later
"""Write the synthetic acute leukaemia run LEUK001 for tests: master.csv and marlin_scores.csv.

The scores are made up and the class names are synthetic (`SYN_` prefix): they are not MARLIN's
classes. marlin_scores.csv has the ASSUMED format batman reads for MARLIN until it is checked
against MARLIN's own output: a ROBIN-style score file with a millisecond `timestamp`, one column
per class with scores from 0 to 1 that sum to 1, and `number_probes`. The run starts at
2026-11-03T12:31:02Z; MARLIN updates every 10 minutes from 20 minutes after the start. The
NPM1-like class becomes high and stable just before 2 h.

    python -I make_leukaemia.py <sample_dir>
"""

import sys
from datetime import datetime, timezone
from pathlib import Path

T0 = datetime(2026, 11, 3, 12, 31, 2, tzinfo=timezone.utc)
CLASSES = [
    "SYN_AML_NPM1",
    "SYN_AML_KMT2A",
    "SYN_AML_CBFB_MYH11",
    "SYN_BALL_ETV6_RUNX1",
    "SYN_TALL",
    "SYN_CTRL_BLOOD",
]


def scores(i: int) -> list[float]:
    """Scores of update `i` (0 = 20 min after T0)."""
    npm1 = min(0.30 + 0.07 * i, 0.93)
    kmt2a = max(0.30 - 0.03 * i, 0.02)
    cbfb = 0.06 if i < 8 else 0.01
    ball = 0.05 if i < 8 else 0.01
    tall = 0.03 if i < 8 else 0.01
    rest = 1.0 - npm1 - kmt2a - cbfb - ball - tall
    return [npm1, kmt2a, cbfb, ball, tall, max(rest, 0.0)]


def main(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    (out / "master.csv").write_text(
        "sample_id,run_time,analysis_panel,devices,flowcell_ids,basecall_models,bam_count\n"
        f"\"LEUK001\",\"['{T0.isoformat()}']\",\"['AML']\",\"['P2S-01234-B']\","
        "\"['PBA54321']\",\"['dna_r10.4.1_e8.2_400bps_hac@v5.0.0']\",36\n"
    )
    lines = ["timestamp," + ",".join(CLASSES) + ",number_probes"]
    start = int(T0.timestamp()) + 20 * 60
    for i in range(30):
        s = scores(i)
        total = sum(s)
        s = [round(v / total, 4) for v in s]
        s[-1] = round(1.0 - sum(s[:-1]), 4)
        ts = (start + i * 600) * 1000
        lines.append(f"{ts}," + ",".join(f"{v:.4f}" for v in s) + f",{900 + 700 * i}")
    (out / "marlin_scores.csv").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
