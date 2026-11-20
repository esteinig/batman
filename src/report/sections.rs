// SPDX-License-Identifier: AGPL-3.0-or-later
//! The fixed CNS section registry (plan §4.4) and the fixed method texts. The registry is the
//! seam for other assay profiles (plan Appendix A); v1 has only the CNS methylation list.

use serde::Serialize;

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

/// The CNS methylation sections for a report kind, in order.
///
/// Implements: SRS-RPT-009
#[must_use]
pub fn cns_sections(kind: ReportKind) -> Vec<Section> {
    let gated_molecular = match kind {
        ReportKind::Provisional | ReportKind::Interim => Inclusion::Gated,
        ReportKind::Final => Inclusion::Included,
    };
    vec![
        section(1, "summary", "Result summary", Inclusion::Included, ""),
        section(
            2,
            "timelines",
            "Classifier timelines",
            Inclusion::Included,
            "",
        ),
        section(
            3,
            "classification",
            "Evidence by classifier",
            Inclusion::Included,
            "",
        ),
        section(
            4,
            "molecular",
            "Supplementary genomic and molecular analysis",
            gated_molecular,
            "MGMT promoter methylation, copy number, fusions and target coverage are not reported at this time point. They follow in the final report.",
        ),
        section(
            5,
            "quality",
            "Sample and sequencing",
            Inclusion::Included,
            "",
        ),
        section(
            6,
            "method",
            "Method, decision values and limitations",
            Inclusion::Included,
            "",
        ),
        section(7, "history", "Report history", Inclusion::Included, ""),
        section(
            8,
            "provenance",
            "Data and provenance",
            Inclusion::Included,
            "",
        ),
        section(9, "glossary", "Notes and glossary", Inclusion::Included, ""),
    ]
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

/// Intended use (plan §1.2, draft until finalised in the validation file).
pub const INTENDED_USE: &str = "batman reports DNA methylation-based CNS tumour classification produced by the ROBIN software from nanopore sequencing of tumour tissue, at defined time points after the start of sequencing. Results are for use by qualified neuropathologists as part of an integrated diagnosis and are not to be used as the sole basis for diagnosis.";

/// Method summary.
pub const METHOD: &str = "Tumour DNA is sequenced on an Oxford Nanopore device with adaptive sampling over the rCNS2 panel. ROBIN calls CpG methylation in real time and classifies it with Sturgeon, NanoDX, PanNanoDX and a random forest. batman freezes the classifier results at the report time point, applies the laboratory's data gates, confidence tiers and stability rules, harmonises the class labels to WHO CNS5, and proposes an integrated result for review by a pathologist.";

/// Method of the final report's molecular findings.
pub const METHOD_FINAL: &str = "For the final report batman also reads ROBIN's MGMT promoter result, its normalised copy number track and fusion candidates (exported from ROBIN's own files by the exporter built into batman) and its target coverage, taken as at the data cut-off. batman calls MGMT status, arm-level and focal copy number changes and reportable fusions itself with the laboratory's rules in section 4; ROBIN's own MGMT status is shown beside batman's.";

/// Further limitations of the final report.
pub const LIMITATIONS_FINAL: [&str; 3] = [
    "Copy number is estimated from low-depth nanopore reads in bins of the stated width; focal changes, and deep losses in particular, need confirmation by another method before treatment decisions.",
    "MGMT promoter status near the cut-off is reported as borderline; ROBIN's model was trained on a defined set of promoter CpG sites.",
    "Fusion partners are named in the order ROBIN gives, which does not establish the 5′ and 3′ partners; fusions with few reads are not reported.",
];

/// Known limitations.
pub const LIMITATIONS: [&str; 5] = [
    "A methylation class supports but does not replace histological and molecular diagnosis.",
    "Low tumour content, necrosis or few CpG sites can give low scores or a wrong class; a no-call is a valid result.",
    "Classes outside the classifiers' reference sets cannot be called and may be reported as the nearest class.",
    "Provisional results can change as more data arrive; the final report is the reference result.",
    "Scores from different classifiers are on different scales and are compared only through their tiers.",
];

#[cfg(test)]
mod tests {
    use super::{Inclusion, cns_sections};
    use crate::report::status::ReportKind;

    /// Verifies: SRS-RPT-009
    #[test]
    fn provisional_reports_gate_molecular_findings_and_final_reports_print_them() {
        let sections = cns_sections(ReportKind::Provisional);
        assert_eq!(sections.len(), 9);
        assert_eq!(
            sections.iter().map(|s| s.number).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 8, 9]
        );
        assert_eq!(
            sections.iter().map(|s| s.id).collect::<Vec<_>>(),
            [
                "summary",
                "timelines",
                "classification",
                "molecular",
                "quality",
                "method",
                "history",
                "provenance",
                "glossary"
            ]
        );
        let molecular = &sections[3];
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
    }
}
