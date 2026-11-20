# SPDX-License-Identifier: AGPL-3.0-or-later
"""Fixtures: a synthetic run folder and the Python running the tests."""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

from support import WriteBam, write_bam


@pytest.fixture
def make_bam() -> WriteBam:
    return write_bam


@pytest.fixture
def run_dir(tmp_path: Path) -> Path:
    """A run with three pass chunks (ending at 10, 30 and 70 min) and one fail chunk (20 min)."""
    root = tmp_path / "run"
    write_bam(root / "bam_pass" / "PAQ_pass_run1_2.bam", read_starts_min=[25, 29.5])
    write_bam(root / "bam_pass" / "PAQ_pass_run1_1.bam", read_starts_min=[1, 9.5])
    write_bam(root / "bam_pass" / "PAQ_pass_run1_3.bam", read_starts_min=[40, 69.5])
    write_bam(root / "bam_fail" / "PAQ_fail_run1_1.bam", read_starts_min=[19.5])
    return root


@pytest.fixture
def python() -> list[str]:
    return [sys.executable]
