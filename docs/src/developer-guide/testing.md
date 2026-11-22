# Testing and traceability

| Command | Runs |
|---|---|
| `cargo xtask test unit` | Unit tests in `src/` (nextest profile `unit`) |
| `cargo xtask test integration` | Integration tests in `tests/` (nextest profile `integration`) |
| `cargo xtask test doc` | Documentation examples |
| `cargo xtask test` | All of the above |
| `cargo xtask coverage --fail-under 80` | Line coverage (cargo-llvm-cov) |
| `cargo nextest run -E 'binary(verify_decision) \| binary(verify_scenarios) \| binary(verify_charts)'` | The verification suites for the result selection and the plots ([Verification](verification.md)) |
| `python3 tools/fault_injection.py --out faults.md` | Fault injection against those suites (about an hour) |
| `cd systest && uv run pytest` | Tests of `robin-runner`, the system test tool ([System tests](system-tests.md)) |
| `cargo xtask trace --junit target/nextest/unit/junit.xml --junit target/nextest/integration/junit.xml --strict` | Traceability matrix in `target/traceability.md` |

Golden files: `tests/fixtures/golden/draft_2h.json` (provisional report model),
`tests/fixtures/golden/final_24h.json` (final report model),
`tests/fixtures/golden/validation.json` (validation report model of a synthetic cohort) and
`tests/fixtures/robin/TEST001/batman_export.json` (the exporter's output on the synthetic ROBIN
files written by `tests/fixtures/robin/make_molecular.py`). After a deliberate change, rerun the
test with `BATMAN_UPDATE_GOLDEN=1` and review the diff.

## Tagging tests

Every test names the requirement(s) it verifies in a doc comment directly above it:

```rust
/// Verifies: SRS-CLI-001
#[test]
fn help_and_version_are_available() { /* ... */ }
```

Requirements are items of the medtrace register in `compliance/requirements/`, listed in
[requirements.md](../requirements.md). `cargo xtask trace --strict`
fails when a test has no tag, a tag names an unknown requirement, a requirement has no test, or
a tagged test failed or did not run. CI runs it on every pull request and the release attaches
the matrix.

## System tests

The system test layer replays finished runs in real time into the laboratory's ROBIN fork and
scores batman's calls on ROBIN's live-like output with `batman validate`. It uses `robin-runner`
in `systest/` and runs on a machine with ROBIN, its models and the reference, not in CI. The
system verification protocol (SVT-01 to SVT-11) runs it on ONT's reference runs, and
`robin-runner report` writes the verification report. See [System tests](system-tests.md).

