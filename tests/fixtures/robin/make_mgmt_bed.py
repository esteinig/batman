# SPDX-License-Identifier: AGPL-3.0-or-later
"""Write synthetic MGMT per-cytosine pileups (`<n>_mgmt.bed`) in ROBIN 0.6.0's form.

ROBIN's matkit writes bedMethyl (18 columns, one row per cytosine and strand, code `m`) and
joins column 10 (valid coverage) and column 11 (% modified) into one space-separated column for
its R script. The CpG positions here are made up (with the four CpGs ROBIN labels kept); the
values give a partly methylated promoter, more so in the upper half of the window.

    python -I make_mgmt_bed.py <sample_dir>
"""

import random
import sys
from pathlib import Path

START, END = 129_466_536, 129_467_536
LABELLED = [129_467_255, 129_467_258, 129_467_262, 129_467_272]


def cpgs(rng):
    out = set(LABELLED)
    pos = START + 6
    while pos < END - 2:
        pos += rng.choice([4, 6, 8, 9, 11, 14, 17, 23])
        if pos < END - 1:
            out.add(pos)
    return sorted(out)


def row(pos0, strand, cov, pct):
    nmod = round(cov * pct / 100)
    joined = f"{cov} {pct:.2f}"
    return "\t".join(
        ["chr10", str(pos0), str(pos0 + 1), "m", str(cov), strand, str(pos0), str(pos0 + 1),
         "255,0,0", joined, f"{pct:.2f}", str(nmod), str(cov - nmod), "0", "0", "0", "0", "0"]
    )


def write(path, depth, rng):
    lines = []
    mid = (START + END) // 2
    for c in cpgs(random.Random(7)):
        base = 0.42 if c >= mid else 0.14
        for strand, pos1 in (("+", c), ("-", c + 1)):
            cov = max(1, int(rng.gauss(depth, depth / 3)))
            hits = sum(rng.random() < base + rng.uniform(-0.08, 0.08) for _ in range(cov))
            lines.append(row(pos1 - 1, strand, cov, 100 * hits / cov))
    path.write_text("\n".join(lines) + "\n")


def main():
    sample = Path(sys.argv[1])
    write(sample / "1_mgmt.bed", 6, random.Random(1))
    write(sample / "2_mgmt.bed", 14, random.Random(2))


if __name__ == "__main__":
    main()
