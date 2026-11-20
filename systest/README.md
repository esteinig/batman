# robin-runner

Replays a finished nanopore run in real time into a running ROBIN (for example the laboratory's
ROBIN fork), so that ROBIN analyses it as if it were live, and writes a cohort file for
`batman validate`. It is the system test layer of batman and is test tooling, not device
software.

```sh
robin-runner plan RUN_DIR [-o plan.json]                  # when each BAM chunk was due
robin-runner replay RUN_DIR|plan.json WATCH_DIR --sample-id ID [--speed N]
robin-runner run RUN_DIR|plan.json OUT_DIR --sample-id ID [--robin CMD] [--export robin_export.py] [--family ...]
robin-runner suite suite.toml OUT_DIR                     # several cases; OUT_DIR/cohort.csv
robin-runner fetch s3://BUCKET/RUN/ OUT_DIR --hours 2     # the first hours of a public run only
robin-runner cohort OUT_DIR... -o cohort.csv              # one cohort for batman validate
robin-runner report OUT_DIR... --validation DIR -o REPORT_DIR   # the verification report
```

`run` and `suite` also profile ROBIN's analyses (CPU, memory, I/O per process group) against the
rest of the machine's load: `profile.csv`, `profile_groups.csv` and a summary in `runner.json`.

Install it in ROBIN's environment (`pip install ./systest`). See
[System tests](../docs/src/developer-guide/system-tests.md) for set-up, the suite file, what
`runner.json` records and the limits of a simulated run.

Development: `uv run pytest`, `uv run ruff check .`, `uv run ruff format --check .`, `uv run mypy`.
