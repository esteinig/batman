# Setup

| Tool | Version | Needed for |
|---|---|---|
| rustup, Rust | 1.97.0 pinned in `rust-toolchain.toml`; MSRV 1.92 | Everything (`rustup show` installs the pinned toolchain) |
| git | any recent | Everything |
| medtrace | 0.6 or later | `cargo xtask trace` with the same gate as CI, `medtrace item`, `medtrace soup review`, lifecycle documents |
| cargo-nextest | 0.9.148 | JUnit reports for the traceability gate (`cargo xtask test` falls back to `cargo test`) |
| cargo-llvm-cov | 0.9.1 | `cargo xtask coverage` |
| cargo-deny | 0.20 | `cargo xtask deny` |
| cargo-cyclonedx | 0.5.9 | `cargo xtask sbom` |
| cocogitto (`cog`) | 7.0.0 | Commit checks, git hooks, releases |
| mdBook | 0.5.4 | `mdbook serve docs` |
| Python 3 with NumPy and pandas | CI uses Python 3.13, NumPy 2.5.3, pandas 3.0.5 | The exporter test (`tests/export.rs`); `BATMAN_PYTHON` names the interpreter, `BATMAN_SKIP_PYTHON=1` skips it locally |

```sh
rustup show
cargo install --locked cargo-nextest cargo-llvm-cov cargo-deny cargo-cyclonedx cocogitto mdbook
cargo install --locked --git https://github.com/esteinig/medtrace --tag v0.6.0   # or a release binary
cog install-hook --all
cargo xtask ci
```

`cargo xtask trace` finds medtrace on `PATH`, or at the path in `MEDTRACE`. CI installs the
release pinned in `.github/actions/setup-medtrace/action.yml` and checks its SHA-256 against the
release's `SHA256SUMS`.

## Repository layout

| Path | Role |
|---|---|
| `src/` | The crate: library modules, `main.rs`, `cli.rs`, `error.rs`, `logging.rs` |
| `tests/cli.rs`, `tests/fixtures/` | Integration tests and synthetic ROBIN fixtures (no patient data) |
| `config/examples/` | Example laboratory configuration (not validated) |
| `compliance/` | medtrace register: requirements, software items, risk, SOUP |
| `medtrace.toml` | medtrace configuration: scheme, scan, checks, results, risk matrix, gates |
| `xtask/` | `cargo xtask` (standard library only) |
| `docs/` | This book |
| `.github/` | CI, Docs and Release workflows, `setup-medtrace` action, rulesets, templates |
