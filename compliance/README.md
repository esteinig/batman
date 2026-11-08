# Compliance register

The medtrace register for batman: one TOML file per item, reviewed through pull requests like
code. Item IDs are stable; never reuse one.

| Directory | Kind | ID | Content |
|---|---|---|---|
| `requirements/` | `srs` | `SRS-<AREA>-<nnn>` | Software requirements, each allocated to a software item |
| `architecture/` | `swi` | `SWI-<NAME>` | Software items with their IEC 62304 safety class and source `paths` |
| `risk/` | `haz`, `hs`, `rcm` | `HAZ-nnn`, `HS-nnn`, `RCM-nnn` | Hazards (plan §10), hazardous situations with harm, severity and probability, and risk control measures |
| `soup/` | `soup` | `SOUP-<crate>` | Software of unknown provenance, generated from `Cargo.lock` and `rust-toolchain.toml` |

## Item format

Every item has `id`, `kind`, `title` and `status`. Links are in a `[links]` table:

| Kind | Links |
|---|---|
| `srs` | `allocated-to` → SWI |
| `haz` | `leads-to` → HS, `affects` → SWI |
| `hs` | `controlled-by` → RCM |
| `rcm` | `implemented-by` → SRS |

`status` moves `draft` → `reviewed` → `approved` (`medtrace item status <ID> approved --by
<name>`). SOUP items start `unreviewed` and are reviewed with `medtrace soup review`. An RCM
records how far it is built in `implementation` (`implemented`, `partial`, `planned`).

The files use a plain TOML subset (strings, triple-quoted strings, string arrays, tables) so
that the dependency-free `cargo xtask` can read them.

## Gates

`cargo xtask trace --strict` (every pull request) fails when a test is untagged, a tag names an
unknown item, a requirement has no implementing code or no passing test, a requirement is not
allocated to a software item, or a source file under `src/` belongs to no software item.
`cargo xtask trace --strict --release` (release into `main`) also needs every item `approved`
and every SOUP item reviewed. It fails until the register has been reviewed.

## Adding items

```sh
medtrace item new srs --area DEC --title "..."      # or copy a file and take the next number
medtrace item link SRS-DEC-008 allocated-to SWI-DECIDE
cargo xtask register                                # regenerate docs/src/requirements.md and risk.md
cargo xtask soup --write                            # after a dependency change
```
