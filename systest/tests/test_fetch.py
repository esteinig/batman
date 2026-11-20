# SPDX-License-Identifier: AGPL-3.0-or-later
"""Fetching the first hours of a public run, without the network."""

from __future__ import annotations

import io
import json
from pathlib import Path

import pytest

from robin_runner.errors import RunnerError
from robin_runner.fetch import Listing, Source, download, find_runs, passed_share, select

RUN = "data/set/CASE_A/20260811_1146_X_PBM1_abc/"
THROUGHPUT = (
    "Experiment Time (minutes),Reads,Basecalled Reads Passed,Basecalled Reads Failed\n"
    "0,0,0,0\n60,500,100,5\n120,900,250,9\n600,4000,1000,40\n"
)


def _tree(barcoded: bool = False) -> dict[str, Listing]:
    def bams(folder: str, n: int, size: int = 10) -> list[tuple[str, int]]:
        out = []
        for i in range(n):
            out += [
                (f"{folder}PBM1_pass_abc_{i}.bam", size),
                (f"{folder}PBM1_pass_abc_{i}.bam.bai", 1),
            ]
        return out

    tree: dict[str, Listing] = {
        "data/set/": (["data/set/CASE_A/"], [("data/set/.DS_Store", 1)]),
        "data/set/CASE_A/": ([RUN], []),
        RUN: (
            [RUN + "bam_pass/", RUN + "bam_fail/", RUN + "pod5/"],
            [(RUN + "throughput_PBM1_abc.csv", len(THROUGHPUT)), (RUN + "report_PBM1.md", 3)],
        ),
        RUN + "bam_fail/": ([], bams(RUN + "bam_fail/", 4)),
    }
    if barcoded:
        tree[RUN + "bam_pass/"] = ([RUN + "bam_pass/barcode01/", RUN + "bam_pass/barcode02/"], [])
        tree[RUN + "bam_pass/barcode01/"] = ([], bams(RUN + "bam_pass/barcode01/", 20))
        tree[RUN + "bam_pass/barcode02/"] = ([], bams(RUN + "bam_pass/barcode02/", 10))
    else:
        tree[RUN + "bam_pass/"] = ([], bams(RUN + "bam_pass/", 100))
    return tree


def _ls(tree: dict[str, Listing]):  # type: ignore[no-untyped-def]
    return lambda prefix: tree.get(prefix, ([], []))


def _read(_: str) -> str:
    return THROUGHPUT


def test_sources_are_parsed() -> None:
    assert Source.parse("s3://ont-open-data/a/b") == Source("ont-open-data", "a/b/")
    assert Source.parse("https://ont-open-data.s3.amazonaws.com/a/b/") == Source(
        "ont-open-data", "a/b/"
    )
    assert Source.parse("a/b") == Source("ont-open-data", "a/b/")
    assert Source("b", "a/").url("a/x y.bam") == "https://b.s3.amazonaws.com/a/x%20y.bam"
    with pytest.raises(RunnerError, match="run folder"):
        Source.parse("s3://bucket-only")


def test_runs_are_found_below_a_folder() -> None:
    assert find_runs(_ls(_tree()), "data/set/") == [RUN]
    assert find_runs(_ls(_tree()), RUN) == [RUN]
    assert find_runs(_ls(_tree()), "elsewhere/") == []


def test_the_passed_share_comes_from_the_throughput() -> None:
    assert passed_share(THROUGHPUT, 2) == (0.25, 10.0)
    assert passed_share(THROUGHPUT, 1.5) == (0.1, 10.0)
    with pytest.raises(RunnerError, match="columns"):
        passed_share("a,b\n1,2\n", 1)


def test_the_first_chunks_in_write_order_are_selected() -> None:
    sel = select(_ls(_tree()), RUN, 2, read=_read)
    bams = [k for k, _ in sel.files if k.endswith(".bam")]
    # 25 % of 100 chunks, 10 % margin, one more: 29, in batch order (not name order).
    assert len(bams) == 29
    assert bams[:3] == [f"{RUN}bam_pass/PBM1_pass_abc_{i}.bam" for i in range(3)]
    assert bams[-1].endswith("_28.bam")
    assert not [k for k, _ in sel.files if "bam_fail" in k or k.endswith(".bai")]
    assert {k.rsplit("/", 1)[1] for k, _ in sel.files if not k.endswith(".bam")} == {
        "throughput_PBM1_abc.csv",
        "report_PBM1.md",
    }
    assert (sel.share, sel.run_hours) == (0.25, 10.0)


def test_barcodes_fail_and_indexes_are_optional() -> None:
    sel = select(
        _ls(_tree(barcoded=True)), RUN, 2, margin=0, with_fail=True, with_index=True, read=_read
    )
    keys = [k for k, _ in sel.files]
    assert sum("barcode01/" in k and k.endswith(".bam") for k in keys) == 6
    assert sum("barcode02/" in k and k.endswith(".bam") for k in keys) == 4
    assert sum("bam_fail/" in k and k.endswith(".bam") for k in keys) == 2
    assert sum(k.endswith(".bai") for k in keys) == 12


def test_select_needs_a_throughput_file_and_positive_hours() -> None:
    tree = _tree()
    tree[RUN] = (tree[RUN][0], [])
    with pytest.raises(RunnerError, match="throughput"):
        select(_ls(tree), RUN, 2, read=_read)
    with pytest.raises(RunnerError, match="hours"):
        select(_ls(_tree()), RUN, 0, read=_read)


def test_download_keeps_the_layout_resumes_and_checks_sizes(tmp_path: Path) -> None:
    sel = select(_ls(_tree()), RUN, 1, margin=0, read=_read)
    data = {k: b"x" * s for k, s in sel.files}
    calls: list[str] = []

    def opener(url: str) -> io.BufferedIOBase:
        key = url.split(".amazonaws.com/", 1)[1]
        calls.append(key)
        return io.BytesIO(data[key])

    src = Source("ont-open-data", RUN)
    got = download(src, sel, tmp_path, opener=opener)
    assert got == sel.size
    assert (tmp_path / "bam_pass" / "PBM1_pass_abc_0.bam").read_bytes() == b"x" * 10
    assert json.loads((tmp_path / "fetch.json").read_text())["hours"] == 1
    calls.clear()
    assert download(src, sel, tmp_path, opener=opener) == 0
    assert calls == []
    (tmp_path / "bam_pass" / "PBM1_pass_abc_0.bam").write_bytes(b"short")
    data[RUN + "bam_pass/PBM1_pass_abc_0.bam"] = b"y" * 3
    with pytest.raises(RunnerError, match="expected 10"):
        download(src, sel, tmp_path, opener=opener)
