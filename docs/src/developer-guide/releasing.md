# Releasing

Releases are cut from `main` by the **Release** workflow (Actions, Run workflow). It:

1. Runs CI on `main`.
2. Runs the medtrace release gate and `medtrace release prepare`: every register item approved,
   every SOUP item reviewed, a baseline of the register and the lifecycle records.
3. Runs `cog bump` (automatic, or the patch/minor/major you choose), which computes the next
   version from the Conventional Commits since the last tag, runs `cargo xtask set-version`,
   updates `CHANGELOG.md`, and creates the version commit and `vX.Y.Z` tag.
4. Builds release binaries for Linux (x86_64, aarch64), macOS (x86_64, aarch64) and Windows
   (x86_64).
5. Publishes a GitHub release with the archives, `SHA256SUMS`, a CycloneDX SBOM, the
   traceability matrix, the medtrace records and release notes from the changelog.
6. Opens a pull request merging `main` back into `dev`.

The documentation site is rebuilt and deployed to GitHub Pages on every push to `main`.
