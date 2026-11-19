# Introduction

Clinical reporting for ROBIN nanopore methylation classification of CNS tumours.

batman turns ROBIN's live output for one sample into a frozen, time-pointed snapshot, applies
laboratory-validated decision rules to it, proposes a result for human review and renders it as
a PDF report, which a pathologist on the laboratory's roster reviews and authorises into an
append-only, verifiable report store. Provisional intraoperative reports give the methylation
class; the final report adds MGMT promoter methylation, copy number, fusions and coverage and
the integrated diagnosis. It is
designed to support ISO 15189:2022 reporting requirements; conformity comes from the
laboratory's validation, procedures and accreditation, not from the software alone.

**Pre-release, not for clinical use.**

This book is the user and developer documentation for `batman`. The API reference is
published alongside it under [`api/`](api/batman/index.html).

The source is at <https://github.com/esteinig/batman>, licensed under the
GNU Affero General Public License v3.0 or later.
