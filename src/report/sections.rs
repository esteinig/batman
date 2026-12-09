// SPDX-License-Identifier: AGPL-3.0-or-later
//! The section registry (plan §4.4) per assay profile, and the fixed texts of the CNS final
//! report. The other fixed texts come from the profile.

use serde::Serialize;

use crate::model::profile::Profile;
use crate::report::status::ReportKind;

/// Whether a section is printed in a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Inclusion {
    /// Printed.
    Included,
    /// Printed as a heading with a statement that the content is not reported yet.
    Gated,
}

/// One section of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Section {
    /// Template dispatch key.
    pub id: &'static str,
    /// Section number.
    pub number: u8,
    /// Heading.
    pub title: &'static str,
    /// Printed or gated.
    pub inclusion: Inclusion,
    /// Statement printed for a gated section.
    pub note: &'static str,
}

/// The sections of a report of `profile` and `kind`, in order and numbered from 1. The
/// supplementary molecular section exists only in profiles that have one (CNS) and follows the
/// classifier timelines on page 2, before the evidence by classifier. Sample and sequencing
/// quality is part of the summary on page 1.
///
/// Implements: SRS-RPT-009, SRS-PRF-001
#[must_use]
pub fn sections(profile: Profile, kind: ReportKind) -> Vec<Section> {
    let gated_molecular = match kind {
        ReportKind::Provisional | ReportKind::Interim => Inclusion::Gated,
        ReportKind::Final => Inclusion::Included,
    };
    let all = [
        ("summary", "Result summary", Inclusion::Included, ""),
        ("timelines", "Classifier timelines", Inclusion::Included, ""),
        (
            "molecular",
            "Supplementary genomic and molecular analysis",
            gated_molecular,
            "MGMT promoter methylation, copy number, fusions and target coverage are not reported at this time point. They follow in the final report.",
        ),
        (
            "classification",
            "Evidence by classifier",
            Inclusion::Included,
            "",
        ),
        (
            "method",
            "Method, decision values and limitations",
            Inclusion::Included,
            "",
        ),
        ("history", "Report history", Inclusion::Included, ""),
        ("provenance", "Data and provenance", Inclusion::Included, ""),
        ("glossary", "Notes and glossary", Inclusion::Included, ""),
    ];
    all.into_iter()
        .filter(|(id, ..)| *id != "molecular" || profile.has_molecular())
        .zip(1..)
        .map(|((id, title, inclusion, note), number)| section(number, id, title, inclusion, note))
        .collect()
}

/// Number of section `id` in a report of `profile` and `kind`, for cross-references in the
/// text; 0 if the report has no such section.
#[must_use]
pub fn number(profile: Profile, kind: ReportKind, id: &str) -> u8 {
    sections(profile, kind)
        .iter()
        .find(|s| s.id == id)
        .map_or(0, |s| s.number)
}

/// The CNS methylation sections for a report kind, in order.
///
/// Implements: SRS-RPT-009
#[must_use]
pub fn cns_sections(kind: ReportKind) -> Vec<Section> {
    sections(Profile::CnsMethylation, kind)
}

fn section(
    number: u8,
    id: &'static str,
    title: &'static str,
    inclusion: Inclusion,
    note: &'static str,
) -> Section {
    Section {
        id,
        number,
        title,
        inclusion,
        note,
    }
}

/// Method of the final report's molecular findings, which are in section `molecular`.
#[must_use]
pub fn method_final(molecular: u8) -> String {
    format!(
        "For the final report batman also reads ROBIN's MGMT promoter result, its copy number tracks and fusion candidates (exported from ROBIN's own files by the exporter built into batman) and its target coverage, taken as at the data cut-off. batman calls MGMT status, arm-level and gene copy number changes over the panel BED, reportable fusions and targets with unexpected coverage itself with the laboratory's rules in section {molecular}; ROBIN's own MGMT status is shown beside batman's."
    )
}

/// Further limitations of the final report.
pub const LIMITATIONS_FINAL: [&str; 3] = [
    "Copy number is estimated from low-depth nanopore reads in bins of the stated width; focal changes, and deep losses in particular, need confirmation by another method before treatment decisions.",
    "MGMT promoter status near the cut-off is reported as borderline; ROBIN's model was trained on a defined set of promoter CpG sites.",
    "Fusion partners are named in the order ROBIN gives, which does not establish the 5′ and 3′ partners; fusions with few reads are not reported.",
];

#[cfg(test)]
mod tests {
    use super::{Inclusion, cns_sections, method_final, number, sections};
    use crate::model::profile::Profile;
    use crate::report::status::ReportKind;

    /// Verifies: SRS-RPT-009
    #[test]
    fn provisional_reports_gate_molecular_findings_and_final_reports_print_them() {
        let sections = cns_sections(ReportKind::Provisional);
        assert_eq!(sections.len(), 8);
        assert_eq!(
            sections.iter().map(|s| s.number).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            sections.iter().map(|s| s.id).collect::<Vec<_>>(),
            [
                "summary",
                "timelines",
                "molecular",
                "classification",
                "method",
                "history",
                "provenance",
                "glossary"
            ]
        );
        let molecular = &sections[2];
        assert_eq!(molecular.id, "molecular");
        assert_eq!(molecular.inclusion, Inclusion::Gated);
        assert!(molecular.note.contains("final report"));
        assert!(
            sections
                .iter()
                .filter(|s| s.id != "molecular")
                .all(|s| s.inclusion == Inclusion::Included)
        );
        let final_ = cns_sections(ReportKind::Final);
        assert!(final_.iter().all(|s| s.inclusion == Inclusion::Included));
        assert_eq!(
            number(Profile::CnsMethylation, ReportKind::Final, "history"),
            6
        );
        assert_eq!(
            number(Profile::CnsMethylation, ReportKind::Final, "quality"),
            0
        );
        assert!(method_final(3).contains("section 3"));
    }

    /// Verifies: SRS-PRF-001
    #[test]
    fn the_leukaemia_profile_has_no_molecular_section() {
        let s = sections(Profile::AcuteLeukaemiaMethylation, ReportKind::Provisional);
        assert_eq!(s.len(), 7);
        assert!(s.iter().all(|x| x.id != "molecular"));
        assert_eq!(s[1].id, "timelines");
        assert_eq!(s[3].id, "method");
        assert_eq!(s[3].number, 4);
        assert_eq!(s[6].number, 7);
    }
}
