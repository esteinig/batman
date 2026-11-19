# SPDX-License-Identifier: AGPL-3.0-or-later
"""Write synthetic ROBIN copy number and fusion outputs into a sample directory, for tests.

The values are made up: a glioblastoma-like profile (+7, -10, focal EGFR gain, focal CDKN2A
loss), male, 1 Mb bins, one well-supported panel fusion and one with too few reads. The files
have ROBIN's names and structures (CNV3.npy, CNV_dict.npy, XYestimate.pkl and the processed
fusion pickles) and are dated `--mtime` (seconds since the epoch).

    python -I make_molecular.py <sample_dir> --cytobands <cytoBand file> --mtime <epoch seconds>
"""

import argparse
import os
import pickle
from pathlib import Path

import numpy as np
import pandas as pd

BIN = 1_000_000
ACROCENTRIC = {"chr13", "chr14", "chr15", "chr21", "chr22"}


def lengths(cytobands: Path) -> dict:
    out = {}
    for line in cytobands.read_text().splitlines():
        c, _, e, *_ = line.split("\t")
        out[c] = max(out.get(c, 0), int(e))
    return out


def arm_start(cytobands: Path, chrom: str, arm: str) -> int:
    for line in cytobands.read_text().splitlines():
        c, s, _, name, *_ = line.split("\t")
        if c == chrom and name.startswith(arm):
            return int(s)
    raise KeyError(chrom)


def cnv(cytobands: Path) -> dict:
    rng = np.random.default_rng(20261103)
    track = {}
    for chrom, length in lengths(cytobands).items():
        n = length // BIN + 1
        v = rng.normal(0.0, 0.05, n)
        if chrom == "chr7":
            v += 0.85
            v[54:57] = [2.4, 2.9, 2.6]  # EGFR at 55.0-55.2 Mb
        if chrom == "chr10":
            v -= 0.9
        if chrom == "chr9":
            v[21:23] = [-1.4, -1.2]  # CDKN2A/B at 21.97 Mb
        if chrom == "chrY":
            v[:] = rng.normal(0.0, 0.05, n)
        if chrom in ACROCENTRIC:
            q = arm_start(cytobands, chrom, "q") // BIN
            v[:q] = np.nan  # short arms are not mappable
        track[chrom] = v
    return track


def fusion_reads(pair, n, chrom1, pos1, chrom2, pos2, prefix):
    rows = []
    for i in range(n):
        rid = f"{prefix}{i:03d}"
        rows.append((rid, pair[0], chrom1, pos1 + 10 * i, pos1 + 10 * i + 900, "+", 60))
        rows.append((rid, pair[1], chrom2, pos2 + 7 * i, pos2 + 7 * i + 1100, "-", 60))
    return rows


def fusions() -> dict:
    rows = fusion_reads(("FGFR3", "TACC3"), 7, "chr4", 1806000, "chr4", 1739000, "r")
    rows += fusion_reads(("EGFR", "SEPTIN14"), 2, "chr7", 55200000, "chr7", 55800000, "s")
    data = pd.DataFrame(
        rows,
        columns=[
            "read_id",
            "col4",
            "reference_id",
            "reference_start",
            "reference_end",
            "strand",
            "mapping_quality",
        ],
    )
    return {"annotated_data": data, "goodpairs": pd.Series([True] * len(data), index=data.index)}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("sample_dir", type=Path)
    ap.add_argument("--cytobands", type=Path, required=True)
    ap.add_argument("--mtime", type=float, required=True)
    a = ap.parse_args()
    d = a.sample_dir
    d.mkdir(parents=True, exist_ok=True)
    written = [d / "CNV3.npy", d / "CNV_dict.npy", d / "XYestimate.pkl"]
    np.save(written[0], cnv(a.cytobands), allow_pickle=True)
    np.save(written[1], {"bin_width": BIN, "variance": 0.0025, "analysis_counter": 42})
    with written[2].open("wb") as f:
        pickle.dump("XY", f)
    for name in ("fusion_candidates_master_processed.pkl", "fusion_candidates_all_processed.pkl"):
        with (d / name).open("wb") as f:
            pickle.dump(fusions(), f)
        written.append(d / name)
    for p in written:
        os.utime(p, (a.mtime, a.mtime))


if __name__ == "__main__":
    main()
