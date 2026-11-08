# Branch rulesets

`dev.json` and `main.json` protect the two long-lived branches: no deletion or force-push,
changes only through reviewed pull requests with all CI checks green. Topic branches merge
into `dev` by squash or rebase; `dev` merges into `main` with a merge commit so every
Conventional Commit reaches the changelog. Repository admins (role id 5) may bypass, which the
Release workflow needs to push the version commit and tag to `main`.

Apply them once (needs admin rights on the repository):

```sh
for f in .github/rulesets/dev.json .github/rulesets/main.json; do
  gh api --method POST repos/esteinig/batman/rulesets --input "$f"
done
```

The `required_status_checks` contexts are the CI job names. If you rename a job, update both.
