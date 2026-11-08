<!--
Title: a Conventional Commit subject, e.g. "feat(cli): add --log-rotate option".
Target `dev` (topic branches) or `main` (release PR from dev, or hotfix/*).
-->

## Summary

<!-- What changes and why, in two or three sentences. -->

## Type of change

- [ ] `feat` new behaviour (minor)
- [ ] `fix` / `perf` (patch)
- [ ] Breaking change (`!` or `BREAKING CHANGE:` footer)
- [ ] `docs` / `refactor` / `test` / `build` / `ci` / `chore` (no release)

## Checklist

- [ ] `cargo xtask ci` passes locally
- [ ] Tests added or updated, each tagged `/// Verifies: <requirement ID>`; code tagged `/// Implements: <requirement ID>`
- [ ] Register updated in `compliance/` if behaviour changed (requirement allocated to a software item), and `cargo xtask register` run
- [ ] Safety impact assessed; hazards and risk controls in `compliance/risk/` updated if needed
- [ ] New dependencies recorded as SOUP (`cargo xtask soup --write`)
- [ ] New dependencies pass `cargo xtask deny` (licence and advisories)
- [ ] Commits follow Conventional Commits and carry `Refs: #<issue>`

Refs: #
