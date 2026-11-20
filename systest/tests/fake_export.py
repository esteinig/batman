# SPDX-License-Identifier: AGPL-3.0-or-later
"""Stand-in for batman's robin_export.py: `fake_export.py <sample_dir> --out <file>`.

It writes the parts of `batman_export.json` that the verification report checks: the schema,
ROBIN's version, one hashed model asset and the SHA-256 of `master.csv`, the file it "read".
"""

import hashlib
import json
import sys
from pathlib import Path

sample, out = Path(sys.argv[1]), Path(sys.argv[sys.argv.index("--out") + 1])
master = sample / "master.csv"
digest = hashlib.sha256(master.read_bytes()).hexdigest()
out.write_text(
    json.dumps(
        {
            "schema": "batman.robin-export/1",
            "exporter_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "sample_id": sample.name,
            "robin": {
                "version": "0.6.0-fake",
                "assets": {
                    "manifest": "1",
                    "checked": True,
                    "assets": [{"key": "model", "status": "ok"}],
                },
            },
            "sources": [{"name": "master.csv", "path": str(master.resolve()), "sha256": digest}],
        }
    )
)
