# SPDX-License-Identifier: AGPL-3.0-or-later
"""Write synthetic ROBIN copy number and fusion outputs into a sample directory, for tests.

The values are made up: a glioblastoma-like profile (+7, -10, focal EGFR gain, focal CDKN2A
loss), male, 1 Mb bins, one well-supported panel fusion and one with too few reads, and two
genome-wide candidates outside the panel. Two traps for arm calling are built in: a low-level
shift of 19q (2.35 copies: past +0.3 on the CNV3 difference track, not on ROBIN's log2 track)
and four residual mappable bins at +0.45 on the otherwise unmappable 21p. The files have ROBIN's
names and structures (CNV.npy, CNV2.npy, CNV3.npy, CNV_dict.npy, XYestimate.pkl and the
processed fusion pickles) and are dated `--mtime` (seconds since the epoch).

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


def cnv(cytobands: Path) -> tuple[dict, dict, dict]:
    """Ploidy (CNV.npy), reference (CNV2.npy) and their difference (CNV3.npy)."""
    rng = np.random.default_rng(20261103)
    ploidy, reference, difference = {}, {}, {}
    for chrom, length in lengths(cytobands).items():
        n = length // BIN + 1
        base = 1.0 if chrom in ("chrX", "chrY") else 2.0
        cn = np.full(n, base)
        if chrom == "chr7":
            cn[:] = 3.0
            cn[54:57] = [11.0, 13.0, 12.0]  # EGFR at 55.0-55.2 Mb
        if chrom == "chr10":
            cn[:] = 1.0
        if chrom == "chr9":
            cn[21:23] = [0.2, 0.3]  # CDKN2A/B at 21.97 Mb
        if chrom == "chr19":
            cn[arm_start(cytobands, chrom, "q") // BIN :] = 2.35  # low-level, subclonal
        ref = np.full(n, base)
        sample = cn + rng.normal(0.0, 0.05, n)
        if chrom in ACROCENTRIC:
            q = arm_start(cytobands, chrom, "q") // BIN
            ref[:q] = 0.0  # short arms are not mappable
            sample[:q] = 0.0
            if chrom == "chr21":
                ref[2:6] = 2.0  # four residual mappable bins, noisy high
                sample[2:6] = 2.45 + rng.normal(0.0, 0.02, 4)
        diff = sample - ref
        if chrom in ACROCENTRIC:
            q = arm_start(cytobands, chrom, "q") // BIN
            unmapped = ref[:q] <= 0
            diff[:q][unmapped] = np.nan
        ploidy[chrom], reference[chrom], difference[chrom] = sample, ref, diff
    return ploidy, reference, difference


def fusion_reads(pair, n, chrom1, pos1, chrom2, pos2, prefix):
    rows = []
    for i in range(n):
        rid = f"{prefix}{i:03d}"
        rows.append((rid, pair[0], chrom1, pos1 + 10 * i, pos1 + 10 * i + 900, "+", 60))
        rows.append((rid, pair[1], chrom2, pos2 + 7 * i, pos2 + 7 * i + 1100, "-", 60))
    return rows


def fusions(genome_wide: bool) -> dict:
    rows = fusion_reads(("FGFR3", "TACC3"), 7, "chr4", 1806000, "chr4", 1739000, "r")
    rows += fusion_reads(("EGFR", "SEPTIN14"), 2, "chr7", 55200000, "chr7", 55800000, "s")
    if genome_wide:
        rows += fusion_reads(("ETV6", "NTRK3"), 6, "chr12", 11869000, "chr15", 87940000, "t")
        rows += fusion_reads(("MET", "PTPRZ1"), 5, "chr7", 116700000, "chr7", 121950000, "u")
        rows += fusion_reads(("NTRK2", "QKI"), 2, "chr9", 84670000, "chr6", 163570000, "v")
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
    written = [
        d / "CNV.npy",
        d / "CNV2.npy",
        d / "CNV3.npy",
        d / "CNV_dict.npy",
        d / "XYestimate.pkl",
    ]
    for path, track in zip(written, cnv(a.cytobands)):
        np.save(path, track, allow_pickle=True)
    np.save(written[3], {"bin_width": BIN, "variance": 0.0025, "analysis_counter": 42})
    with written[4].open("wb") as f:
        pickle.dump("XY", f)
    for name, genome_wide in (
        ("fusion_candidates_master_processed.pkl", False),
        ("fusion_candidates_all_processed.pkl", True),
    ):
        with (d / name).open("wb") as f:
            pickle.dump(fusions(genome_wide), f)
        written.append(d / name)
    for p in written:
        os.utime(p, (a.mtime, a.mtime))


if __name__ == "__main__":
    main()
