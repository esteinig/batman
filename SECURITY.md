# Security policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Do not open a public issue. Report it privately through
[GitHub security advisories](https://github.com/esteinig/batman/security/advisories/new).
Include the affected version, steps to reproduce and the impact you expect. You will get an
acknowledgement within five working days and a fix or mitigation plan once the report is
confirmed.

Dependencies are checked against the RustSec advisory database by `cargo deny` on every pull
request and every night.
