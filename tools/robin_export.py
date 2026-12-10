# SPDX-License-Identifier: AGPL-3.0-or-later
"""Export ROBIN's pickled and NumPy outputs of one sample to JSON for batman.

batman reads ROBIN's CSV files natively. Copy number and fusion results are only in NumPy and
pickle files, which need ROBIN's Python environment, so this script reads them there and writes
`batman_export.json` (schema `batman.robin-export/1`). batman freezes that JSON into the
snapshot together with the SHA-256 of every file the script read.

The script decides nothing: it writes the per-bin copy number values, the chromosome arm
boundaries, the fusion candidates with their read support, the ROBIN version and the asset
hashes. batman applies the laboratory's rules to them.

Run it in the ROBIN environment, on ROBIN's own output only (loading a pickle runs code):

    conda run -n robin python -I robin_export.py <sample_dir> --out <sample_dir>/batman_export.json

Write the script from the batman build that will read its output with
`batman exporter -o robin_export.py`: batman checks the SHA-256 the script records of itself
against the copy built into batman and refuses to issue a final report from another version.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import math
import os
import pickle
import sys
from pathlib import Path

SCHEMA = "batman.robin-export/1"
EXPORTER_VERSION = "1.1.0"

#: ROBIN's normalised copy number track (sample minus reference, moving average), per chromosome.
CNV_FILE = "CNV3.npy"
#: ROBIN's absolute copy number (ploidy) per bin of the sample, per chromosome. ROBIN 0.6 calls
#: arm-level changes on log2(ploidy / expected copy number) from this track.
PLOIDY_FILE = "CNV.npy"
#: ROBIN's reference copy number per bin; bins at or below 0 are not mappable.
REFERENCE_FILE = "CNV2.npy"
#: Bin width and variance of the copy number analysis.
CNV_DICT_FILE = "CNV_dict.npy"
#: Sex estimate from the copy number analysis.
SEX_FILE = "XYestimate.pkl"
#: Fusion candidates in panel genes and genome-wide, after ROBIN's processing.
FUSION_FILES = {
    "panel": "fusion_candidates_master_processed.pkl",
    "genome_wide": "fusion_candidates_all_processed.pkl",
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def utc(ts: float) -> str:
    return dt.datetime.fromtimestamp(ts, dt.timezone.utc).isoformat().replace("+00:00", "Z")


def record(path: Path) -> dict:
    """Path, size, modification time and SHA-256, unchanged across the read."""
    before = path.stat()
    sha = sha256_file(path)
    after = path.stat()
    if (before.st_size, before.st_mtime_ns) != (after.st_size, after.st_mtime_ns):
        raise SystemExit(f"robin_export: {path} changed while it was read; run again")
    return {
        "name": path.name,
        "path": str(path),
        "size": after.st_size,
        "modified": utc(after.st_mtime),
        "sha256": sha,
    }


def finite_or_none(v) -> float | None:
    v = float(v)
    return v if math.isfinite(v) else None


def chrom_key(name: str):
    n = name[3:] if name.lower().startswith("chr") else name
    return (0, int(n), "") if n.isdigit() else (1, 0, n)


def load_npy_dict(path: Path):
    import numpy as np

    value = np.load(path, allow_pickle=True)
    if getattr(value, "shape", None) == ():
        value = value.item()
    return value


def read_arms(path: Path) -> list[dict]:
    """Arm spans from a UCSC cytoBand file: the p and q bands of each chromosome."""
    spans: dict[tuple[str, str], list[int]] = {}
    with path.open() as f:
        for line in f:
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 4 or not parts[3]:
                continue
            chrom, start, end, name = parts[0], int(parts[1]), int(parts[2]), parts[3]
            if "_" in chrom or chrom in ("chrM", "chrMT"):
                continue
            arm = name[0].lower()
            if arm not in ("p", "q"):
                continue
            span = spans.setdefault((chrom, arm), [start, end])
            span[0] = min(span[0], start)
            span[1] = max(span[1], end)
    return [
        {"chrom": c, "arm": a, "start": s, "end": e}
        for (c, a), (s, e) in sorted(spans.items(), key=lambda kv: (chrom_key(kv[0][0]), kv[0][1]))
    ]


def per_chromosome(track) -> dict:
    """Per-bin values of each chromosome but the mitochondrion, `None` where not finite."""
    return {
        str(c): [finite_or_none(v) for v in list(track[c])]
        for c in sorted(track.keys(), key=lambda c: chrom_key(str(c)))
        if str(c) not in ("chrM", "chrMT")
    }


def read_bands(path: Path) -> list[dict]:
    """Every band of a UCSC cytoBand file, in file order (ROBIN's regional analysis)."""
    out = []
    with path.open() as f:
        for line in f:
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 4 or not parts[3]:
                continue
            chrom = parts[0]
            if "_" in chrom or chrom in ("chrM", "chrMT"):
                continue
            out.append({"chrom": chrom, "start": int(parts[1]), "end": int(parts[2]), "name": parts[3]})
    return out


def read_centromeres(path: Path) -> list[dict]:
    """The first region of each chromosome in ROBIN's cenSatRegions.bed, as ROBIN's report uses."""
    out: dict[str, dict] = {}
    with path.open() as f:
        for line in f:
            parts = line.split()
            if len(parts) < 3 or parts[0] in out:
                continue
            out[parts[0]] = {"chrom": parts[0], "start": int(parts[1]), "end": int(parts[2])}
    return list(out.values())


def export_cnv(
    sample: Path, cytobands: Path | None, centromeres: Path | None, sources: list
) -> dict | None:
    cnv_path = sample / CNV_FILE
    dict_path = sample / CNV_DICT_FILE
    if not cnv_path.exists() or not dict_path.exists():
        return None
    if cytobands is None or not cytobands.exists():
        raise SystemExit("robin_export: CNV results found but no cytoBand file (--cytobands)")
    sources.append(record(cnv_path))
    sources.append(record(dict_path))
    track = load_npy_dict(cnv_path)
    meta = load_npy_dict(dict_path)
    sex = "unknown"
    sex_path = sample / SEX_FILE
    if sex_path.exists():
        sources.append(record(sex_path))
        with sex_path.open("rb") as f:
            sex = str(pickle.load(f))
    sources.append(record(cytobands))
    chromosomes = per_chromosome(track)
    optional = {}
    for key, name in (("ploidy", PLOIDY_FILE), ("reference", REFERENCE_FILE)):
        path = sample / name
        optional[key] = None
        if path.exists():
            sources.append(record(path))
            optional[key] = per_chromosome(load_npy_dict(path))
    cen = None
    if centromeres is not None and centromeres.exists():
        sources.append(record(centromeres))
        cen = read_centromeres(centromeres)
    return {
        "source": CNV_FILE,
        "bin_width": int(meta["bin_width"]),
        "variance": finite_or_none(meta.get("variance", float("nan"))),
        "sex_estimate": sex,
        "arms": read_arms(cytobands),
        "chromosomes": chromosomes,
        "ploidy": optional["ploidy"],
        "reference": optional["reference"],
        "bands": read_bands(cytobands),
        "centromeres": cen,
    }


def candidates_robin(data):
    """Fusion pairs as ROBIN's own report validates them (breakpoint clustering)."""
    from robin.gui.components.fusion import _validate_fusion_breakpoints

    validated = _validate_fusion_breakpoints(data, min_read_support=1, max_breakpoint_distance=100)
    out = []
    for _, row in validated.iterrows():
        out.append(
            {
                "gene1": str(row["gene1"]),
                "gene2": str(row["gene2"]),
                "chrom1": str(row["gene1_chr"]),
                "chrom2": str(row["gene2_chr"]),
                "start1": int(row["gene1_start"]),
                "end1": int(row["gene1_end"]),
                "start2": int(row["gene2_start"]),
                "end2": int(row["gene2_end"]),
                "reads": int(row["supporting_reads"]),
            }
        )
    return out


def candidates_grouped(data):
    """Fusion pairs by read: a read aligned to two genes supports that pair (ROBIN's fallback)."""
    pairs: dict[tuple[str, str], dict] = {}
    for _, group in data.groupby("read_id", observed=True):
        genes = sorted({str(g) for g in group["col4"].unique()})
        if len(genes) < 2:
            continue
        g1, g2 = genes[0], genes[1]
        rows1 = group[group["col4"] == g1]
        rows2 = group[group["col4"] == g2]
        p = pairs.setdefault(
            (g1, g2),
            {
                "gene1": g1,
                "gene2": g2,
                "chrom1": str(rows1["reference_id"].iloc[0]),
                "chrom2": str(rows2["reference_id"].iloc[0]),
                "start1": int(rows1["reference_start"].min()),
                "end1": int(rows1["reference_end"].max()),
                "start2": int(rows2["reference_start"].min()),
                "end2": int(rows2["reference_end"].max()),
                "reads": 0,
            },
        )
        p["start1"] = min(p["start1"], int(rows1["reference_start"].min()))
        p["end1"] = max(p["end1"], int(rows1["reference_end"].max()))
        p["start2"] = min(p["start2"], int(rows2["reference_start"].min()))
        p["end2"] = max(p["end2"], int(rows2["reference_end"].max()))
        p["reads"] += 1
    return sorted(pairs.values(), key=lambda p: (-p["reads"], p["gene1"], p["gene2"]))


def export_fusions(sample: Path, sources: list) -> dict | None:
    found = {k: sample / v for k, v in FUSION_FILES.items() if (sample / v).exists()}
    if not found:
        return None
    try:
        import robin.gui.components.fusion  # noqa: F401

        method, find = "robin-breakpoint-validation", candidates_robin
    except Exception:  # ROBIN's GUI module is not importable outside a full install
        method, find = "read-grouping", candidates_grouped
    out = {"method": method, "panel": None, "genome_wide": None}
    for scope, path in found.items():
        sources.append(record(path))
        with path.open("rb") as f:
            processed = pickle.load(f)
        data = processed.get("annotated_data")
        good = processed.get("goodpairs")
        if data is None or len(data) == 0:
            out[scope] = []
            continue
        if good is not None and len(good) > 0:
            data = data[good]
        out[scope] = find(data)
    return out


def robin_version() -> str | None:
    try:
        from importlib.metadata import version

        return version("robin")
    except Exception:
        pass
    try:
        import robin

        return str(robin.__version__)
    except Exception:
        return None


def default_resource(name: str) -> Path | None:
    try:
        from importlib.resources import files

        p = Path(str(files("robin") / "resources" / name))
        return p if p.exists() else None
    except Exception:
        return None


def default_models_dir() -> Path | None:
    try:
        from robin import models

        return Path(models.DIR)
    except Exception:
        return None


def export_assets(assets_json: Path | None, models_dir: Path | None, check: bool, sources: list):
    if assets_json is None or not assets_json.exists():
        return {"manifest": None, "checked": False, "assets": []}
    sources.append(record(assets_json))
    manifest = json.loads(assets_json.read_text())
    rows = []
    for key, a in sorted(manifest.get("assets", {}).items()):
        row = {
            "key": key,
            "name": a.get("name", ""),
            "version": str(a.get("version", "")),
            "expected_sha256": str(a.get("sha256", "")).lower(),
            "sha256": None,
            "status": "not_checked",
        }
        if check:
            path = (models_dir / row["name"]) if models_dir else None
            if path is None or not path.exists():
                row["status"] = "missing"
            else:
                row["sha256"] = sha256_file(path)
                row["status"] = "ok" if row["sha256"] == row["expected_sha256"] else "mismatch"
        rows.append(row)
    return {"manifest": str(manifest.get("version", "")), "checked": check, "assets": rows}


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("sample_dir", type=Path)
    ap.add_argument("--out", type=Path, required=True, help="where to write the JSON (new file)")
    ap.add_argument("--cytobands", type=Path, help="UCSC cytoBand file (default: ROBIN's)")
    ap.add_argument(
        "--centromeres", type=Path, help="centromere regions BED (default: ROBIN's cenSatRegions.bed)"
    )
    ap.add_argument("--assets-json", type=Path, help="ROBIN assets.json (default: ROBIN's)")
    ap.add_argument("--models-dir", type=Path, help="ROBIN model directory (default: ROBIN's)")
    ap.add_argument(
        "--no-asset-hashes",
        action="store_true",
        help="do not hash the model files (drafts only: batman will not issue a final report)",
    )
    ap.add_argument("--now", help=argparse.SUPPRESS)  # fixed export time, for tests
    args = ap.parse_args(argv)

    sample = args.sample_dir
    if not sample.is_dir():
        print(f"robin_export: {sample} is not a directory", file=sys.stderr)
        return 2
    if args.out.exists():
        print(f"robin_export: {args.out} exists; batman never overwrites an export", file=sys.stderr)
        return 2
    cytobands = args.cytobands or default_resource("cytoBand.txt")
    centromeres = args.centromeres or default_resource("cenSatRegions.bed")
    assets_json = args.assets_json or default_resource("assets.json")
    models_dir = args.models_dir or default_models_dir()

    sources: list = []
    out = {
        "schema": SCHEMA,
        "exporter_version": EXPORTER_VERSION,
        "exporter_sha256": sha256_file(Path(__file__)),
        "exported_at": args.now or utc(dt.datetime.now(dt.timezone.utc).timestamp()),
        "sample_id": sample.resolve().name,
        "python": sys.version.split()[0],
        "robin": {"version": robin_version()},
        "cnv": export_cnv(sample, cytobands, centromeres, sources),
        "fusions": export_fusions(sample, sources),
    }
    out["robin"]["assets"] = export_assets(
        assets_json, models_dir, not args.no_asset_hashes, sources
    )
    out["sources"] = sources
    text = json.dumps(out, indent=1, sort_keys=False, allow_nan=False) + "\n"
    with args.out.open("x") as f:
        f.write(text)
    os.chmod(args.out, 0o444)
    return 0


if __name__ == "__main__":
    sys.exit(main())
