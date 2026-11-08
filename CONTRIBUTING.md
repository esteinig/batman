# Contributing to batman

Thank you for helping. This guide covers the tools, the branching model, commit conventions,
the checks every change must pass, and how releases happen. By contributing you agree that
your contribution is licensed under the GNU Affero General Public License v3.0 or later.

## 1. Set up

Install the pinned toolchain (picked up from `rust-toolchain.toml` automatically by rustup)
and the development tools:

```sh
rustup show                       # installs the pinned toolchain and components
cargo install --locked cocogitto cargo-nextest cargo-llvm-cov cargo-deny cargo-cyclonedx mdbook
# or, faster: cargo binstall cocogitto cargo-nextest cargo-llvm-cov cargo-deny cargo-cyclonedx mdbook
cog install-hook --all            # commit-msg (cog verify), pre-commit (lint), pre-push (unit tests)
```

Install medtrace (0.6 or later) from its releases, or build it with
`cargo install --locked --git https://github.com/esteinig/medtrace --tag v0.6.0`, so that
`cargo xtask trace` runs the same gate as CI. Without it, `cargo xtask trace` applies its
built-in checks of the register; see the [compliance guide](docs/src/developer-guide/compliance.md).

```sh
medtrace --version
```

## 2. Branching model

| Branch | Purpose | Receives changes from |
|---|---|---|
| `main` | Released code. Every release is a tag `vX.Y.Z` on `main`. | `dev` (release PR), `hotfix/*` |
| `dev` | Integration branch; the default branch. | Topic branches |
| `<type>/<short-description>` | One change each. | You |

Topic branches start from `dev` and are named after the Conventional Commit type of the change,
which also decides the version bump:

| Prefix | Use for | Bump |
|---|---|---|
| `feat/` | New user-visible behaviour | minor |
| `fix/` | Bug fixes | patch |
| `perf/` | Performance improvements | patch |
| `refactor/`, `style/`, `test/` | Internal changes with no behaviour change | none |
| `docs/` | Documentation only | none |
| `build/`, `ci/`, `chore/` | Build, CI, dependencies, housekeeping | none |
| `revert/` | Reverting an earlier change | depends |
| `hotfix/` | Urgent fix branched from `main`, PR to `main` | patch |

A breaking change (`feat!:` or a `BREAKING CHANGE:` footer) bumps the major version. While the
version is `0.x`, cocogitto treats it as a minor bump.

Use lower-case kebab case after the slash, for example `feat/log-rotation` or
`fix/12-empty-name`. CI rejects pull requests from branches that do not follow this pattern.

```sh
git switch dev && git pull
git switch -c feat/log-rotation
```

## 3. Commits

Every commit follows [Conventional Commits](https://www.conventionalcommits.org/) and ends with
a `Refs:` trailer naming the issue it belongs to:

```text
feat(cli): add --log-rotate option

Rotate the log file when it exceeds the given size.

Refs: #42
```

- Types: `feat`, `fix`, `perf`, `refactor`, `style`, `test`, `docs`, `build`, `ci`, `chore`,
  `revert`. Scope is optional.
- The commit-msg hook runs `cog verify`. Use `cog commit feat "add --log-rotate option" cli` to
  write one interactively.
- CI runs `cog check` and `cargo xtask check-commits` over the commits in your pull request.
  Merge commits and `chore(version):` release commits are exempt from the trailer.

## 4. Pull requests

1. Open the pull request from your topic branch **into `dev`**. Its title must be a
   Conventional Commit subject (it becomes the squash commit), and the template's `Refs:` line
   keeps the issue link in the squash commit body.
2. Fill in the template, link the issue and make sure CI is green.
3. A code owner reviews. Resolve every conversation before merging.
4. Topic branches are merged into `dev` by **squash or rebase**. Delete the branch afterwards.

Releases go from `dev` to `main` through a **release pull request** (`dev` into `main`,
title `chore(release): merge dev into main`), merged with a **merge commit** so every
Conventional Commit reaches `main` and the changelog. See section 7.

## 5. Checks

Run these before pushing; CI runs the same commands.

| Command | What it checks |
|---|---|
| `cargo xtask fmt` | Formats the code |
| `cargo xtask lint` | `rustfmt --check`, clippy with `-D warnings` (pedantic, no `unwrap`/`expect`/`panic` outside tests), rustdoc with `-D warnings` |
| `cargo xtask test [unit\|integration\|doc]` | Unit tests (`src/`), integration tests (`tests/`), doc tests |
| `cargo xtask coverage --fail-under 80` | Line coverage |
| `cargo xtask deny` | RustSec advisories, licence policy (`deny.toml`), banned crates, sources |
| `cargo xtask trace --junit target/nextest/unit/junit.xml --junit target/nextest/integration/junit.xml --strict` | medtrace gate: every test traces to a requirement, every requirement is implemented, allocated and verified, every source file belongs to a software item |
| `cargo xtask register [--check]` | Regenerates (or checks) `docs/src/requirements.md` and `docs/src/risk.md` from `compliance/` |
| `cargo xtask soup [--write\|--check]` | SOUP register in `compliance/soup/` in sync with `Cargo.lock` |
| `cargo xtask ci` | All of the above except coverage |
| `mdbook serve docs` | Previews the documentation |

Rules that the checks enforce:

- **No unsafe code** (`#![forbid(unsafe_code)]`).
- **Lints are not silenced without a reason**: use `#[expect(lint, reason = "...")]` or
  `#[allow(lint, reason = "...")]`.
- **Every test is tagged** with the requirement it verifies, directly above the test:
  `/// Verifies: SRS-AREA-nnn`, and the code that implements it with
  `/// Implements: SRS-AREA-nnn`.
- **New behaviour needs a requirement** in the medtrace register: a new
  `compliance/requirements/SRS-<AREA>-<nnn>.toml`, allocated to a software item
  (`medtrace item new srs` and `medtrace item link`), then `cargo xtask register`. A new source
  file must fall under the `paths` of a software item in `compliance/architecture/`.
- **Safety impact is assessed**: a change that adds or alters a hazard updates `compliance/risk/`
  (hazard, hazardous situation, risk control) in the same pull request.
- **A new dependency is SOUP**: run `cargo xtask soup --write` and commit the new
  `compliance/soup/` items; a maintainer reviews them (`medtrace soup review`) before release.
- **Dependencies pass `cargo deny`**. A new licence or an advisory exception needs a reason in
  `deny.toml` that names the issue where it was assessed. `Cargo.lock` is committed and builds
  use `--locked`.
- **MSRV is 1.92** (`rust-version` in `Cargo.toml`); CI checks the library and binary
  build with it. The development toolchain is pinned in `rust-toolchain.toml`. Raising either
  is a `build:` change of its own.

## 6. Documentation

User and developer documentation lives in `docs/` (mdBook) and is published to GitHub Pages
with the API reference. Update it in the same pull request as the behaviour it describes.

## 7. Releases

Maintainers release from `main`:

1. Merge the release pull request (`dev` into `main`, merge commit).
   The release gate (`cargo xtask trace --strict --release`) runs on this pull request: every
   register item must be `approved` and every SOUP item reviewed.
2. Run the **Release** workflow on `main` (Actions, Release, Run workflow), choosing `auto` or
   a specific bump.
3. The workflow computes the version with cocogitto, builds binaries for Linux, macOS and
   Windows, commits the version and `CHANGELOG.md`, tags `vX.Y.Z`, publishes the GitHub release
   (archives, `SHA256SUMS`, SBOM, traceability matrix, medtrace lifecycle records, release notes), deploys the docs, and
   opens a pull request merging `main` back into `dev`. Merge that pull request with a merge
   commit.

Never edit `CHANGELOG.md` or version numbers by hand; cocogitto owns them.

## 8. Reporting problems

Use the issue forms for bugs and feature requests. Report security vulnerabilities privately as
described in [SECURITY.md](SECURITY.md).
