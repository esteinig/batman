# SPDX-License-Identifier: AGPL-3.0-or-later
"""Stand-in for batman's robin_export.py: `fake_export.py <sample_dir> --out <file>`."""

import json
import sys
from pathlib import Path

sample, out = Path(sys.argv[1]), Path(sys.argv[sys.argv.index("--out") + 1])
out.write_text(json.dumps({"schema": "batman.robin-export/1", "sample": sample.name}))
