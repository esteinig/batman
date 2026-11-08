# Compliance

batman is developed under IEC 62304 (software lifecycle) and ISO 14971 (risk management) with
[medtrace](https://github.com/esteinig/medtrace) keeping the evidence: the register in
`compliance/`, tags in the code, test results, gates on pull requests and releases, and the
lifecycle documents. batman supports a laboratory's ISO 15189 accreditation and in-house device
documentation; it does not replace them.

## The register

| Kind | Where | What |
|---|---|---|
| Software requirement (`srs`) | `compliance/requirements/SRS-<AREA>-<nnn>.toml` | What the software must do, with its source in the reporting plan or a regulation, allocated to a software item |
| Software item (`swi`) | `compliance/architecture/SWI-<NAME>.toml` | A part of the software, its IEC 62304 safety class and the source `paths` it owns |
| Hazard (`haz`) | `compliance/risk/HAZ-nnn.toml` | A hazard and its cause, and the software items it affects |
| Hazardous situation (`hs`) | `compliance/risk/HS-nnn.toml` | The situation, the harm, severity and probability |
| Risk control measure (`rcm`) | `compliance/risk/RCM-nnn.toml` | The control, how far it is built, and the requirements that implement it |
| SOUP (`soup`) | `compliance/soup/<crate>.toml` | Each third-party package and the toolchain, generated from `Cargo.lock` |

The book's [Requirements](../requirements.md) and [Risk register](../risk.md) pages are
generated from the register with `cargo xtask register`; `cargo xtask lint` fails when they are
out of date.

### Software items

| Item | Class | Owns |
|---|---|---|
| SWI-CLI | B | Command line, logging, errors, `config-check` |
| SWI-INGEST | B | ROBIN input and snapshots |
| SWI-DECIDE | C | Decision engine, replay, rules and label map |
| SWI-REPORT | B | Report model and rendering (planned) |
| SWI-AUDIT | B | Report store and integrity (planned) |
| SWI-EXPORT | B | ROBIN Python exporter (planned) |

SWI-DECIDE is class C until the risk analysis decides whether mandatory human review is an
acceptable external risk control (plan §7.3). The final classes come from the ISO 14971
analysis.

## Tags

```rust
/// Applies the data gate.
///
/// Implements: SRS-DEC-001
pub fn gate(/* ... */) {}

/// Verifies: SRS-DEC-001
#[test]
fn gate_passes_at_and_above_the_minimum() {}
```

## Gates

| Gate | Where | Checks |
|---|---|---|
| `pr` | Every pull request (`cargo xtask trace --strict`) | Every test tagged; every tag names a known requirement; every requirement implemented, allocated to a software item and verified by passing tests; every link resolves; every file under `src/` owned by exactly one active software item |
| `release` | Pull requests into `main` and the Release workflow (`--release`) | The `pr` gate, plus every register item `approved` and every SOUP item `reviewed` |

Risk controls that are `partial` or `planned` are listed as warnings in the matrix
(`target/traceability.md`) until the phase that completes them.

`cargo xtask trace` runs medtrace when it is installed. Without medtrace it applies the same
checks itself (`--builtin` forces that), so the gate can be run anywhere; CI runs both.

## Reviewing and approving

```sh
medtrace item status SRS-DEC-005 reviewed --by "<name>"
medtrace item status SRS-DEC-005 approved --by "<name>"
medtrace soup review                     # SOUP items: purpose, risk, reviewer
cargo xtask trace --strict --release     # release gate
```

The first release cannot pass the release gate until every item has been reviewed and
approved by the named people responsible.

## Lifecycle documents

The Docs workflow runs `medtrace doc build all` and publishes the lifecycle documents
(software development plan, requirements specification, architecture, risk management file,
SOUP list, traceability matrix) next to this book. A release attaches the records produced by
`medtrace release prepare`.
