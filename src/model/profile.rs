// SPDX-License-Identifier: AGPL-3.0-or-later
//! Assay profiles: which test a report is for. A profile fixes the classifiers that count
//! towards the call, the classification the labels map to, the specimens it accepts, and the
//! fixed texts of the report. The laboratory selects it in `rules.toml` (`profile = ...`); one
//! report has one profile.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::model::ClassifierId;

/// The assay a report is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// CNS tumour methylation classification with ROBIN's four classifiers (the default).
    #[default]
    CnsMethylation,
    /// Acute leukaemia methylation classification with MARLIN.
    AcuteLeukaemiaMethylation,
}

impl Profile {
    /// Key in `rules.toml`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::CnsMethylation => "cns_methylation",
            Self::AcuteLeukaemiaMethylation => "acute_leukaemia_methylation",
        }
    }

    /// Assay ID printed in the provenance and the report model.
    #[must_use]
    pub fn assay_id(self) -> &'static str {
        match self {
            Self::CnsMethylation => "cns-methylation",
            Self::AcuteLeukaemiaMethylation => "acute-leukaemia-methylation",
        }
    }

    /// Report title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::CnsMethylation => "Nanopore DNA methylation classification of CNS tumour",
            Self::AcuteLeukaemiaMethylation => {
                "Nanopore DNA methylation classification of acute leukaemia"
            }
        }
    }

    /// Short name of the classification the labels map to, e.g. in "Call (CNS5 family)".
    #[must_use]
    pub fn classification(self) -> &'static str {
        match self {
            Self::CnsMethylation => "CNS5",
            Self::AcuteLeukaemiaMethylation => "WHO-HAEM5",
        }
    }

    /// Full name of the classification, for the glossary.
    #[must_use]
    pub fn classification_name(self) -> &'static str {
        match self {
            Self::CnsMethylation => {
                "WHO Classification of Tumours of the Central Nervous System, 5th edition (2021)."
            }
            Self::AcuteLeukaemiaMethylation => {
                "WHO Classification of Haematolymphoid Tumours, 5th edition (2022). The International Consensus Classification (ICC, 2022) term is given beside it."
            }
        }
    }

    /// Classifiers that must be configured and that count towards the call, in report order.
    #[must_use]
    pub fn counted(self) -> &'static [ClassifierId] {
        match self {
            Self::CnsMethylation => &ClassifierId::ALL,
            Self::AcuteLeukaemiaMethylation => &[ClassifierId::Marlin],
        }
    }

    /// Whether `id` counts towards the call in this profile.
    #[must_use]
    pub fn counts(self, id: ClassifierId) -> bool {
        self.counted().contains(&id)
    }

    /// Whether `id` may be configured at all: counted, or shown for information only.
    ///
    /// The CNS profile may show MARLIN for information; the leukaemia profile has MARLIN
    /// only, because the CNS classifiers have no leukaemia classes.
    #[must_use]
    pub fn allows(self, id: ClassifierId) -> bool {
        match self {
            Self::CnsMethylation => true,
            Self::AcuteLeukaemiaMethylation => id == ClassifierId::Marlin,
        }
    }

    /// Whether the profile has a single counted classifier: its high, stable call is then
    /// reported as high confidence, not as agreement between classifiers.
    #[must_use]
    pub fn single_evidence(self) -> bool {
        self.counted().len() == 1
    }

    /// Whether the labels carry a lineage and an ICC term (leukaemia).
    #[must_use]
    pub fn has_lineage(self) -> bool {
        matches!(self, Self::AcuteLeukaemiaMethylation)
    }

    /// Whether final reports (MGMT, copy number, fusions) are available for the profile.
    #[must_use]
    pub fn has_final_report(self) -> bool {
        matches!(self, Self::CnsMethylation)
    }

    /// Whether the profile has the supplementary molecular section.
    #[must_use]
    pub fn has_molecular(self) -> bool {
        matches!(self, Self::CnsMethylation)
    }

    /// Specimen kinds the profile accepts (matched case-insensitively, as a prefix of the
    /// request's `specimen.kind`), or `None` for any.
    #[must_use]
    pub fn specimen_kinds(self) -> Option<&'static [&'static str]> {
        match self {
            Self::CnsMethylation => None,
            Self::AcuteLeukaemiaMethylation => Some(&["peripheral blood", "bone marrow"]),
        }
    }

    /// Intended use.
    #[must_use]
    pub fn intended_use(self) -> &'static str {
        match self {
            Self::CnsMethylation => {
                "batman reports DNA methylation-based CNS tumour classification produced by the ROBIN software from nanopore sequencing of tumour tissue, at defined time points after the start of sequencing. Results are for use by qualified neuropathologists as part of an integrated diagnosis and are not to be used as the sole basis for diagnosis."
            }
            Self::AcuteLeukaemiaMethylation => {
                "batman reports DNA methylation-based classification of acute leukaemia produced by the MARLIN classifier from nanopore sequencing of peripheral blood or bone marrow, at defined time points after the start of sequencing. Results are for use by qualified haematopathologists as part of an integrated diagnosis with morphology, immunophenotype, cytogenetics and molecular genetics, and are not to be used as the sole basis for diagnosis."
            }
        }
    }

    /// Method summary.
    #[must_use]
    pub fn method(self) -> &'static str {
        match self {
            Self::CnsMethylation => {
                "Tumour DNA is sequenced on an Oxford Nanopore device with adaptive sampling over the rCNS2 panel. ROBIN calls CpG methylation in real time and classifies it with Sturgeon, NanoDX, PanNanoDX and a random forest. batman freezes the classifier results at the report time point, applies the laboratory's data gates, confidence tiers and stability rules, harmonises the class labels to WHO CNS5, and proposes an integrated result for review by a pathologist."
            }
            Self::AcuteLeukaemiaMethylation => {
                "DNA from peripheral blood or bone marrow is sequenced on an Oxford Nanopore device. CpG methylation is called in real time and classified by MARLIN into acute leukaemia methylation classes. batman freezes the MARLIN result at the report time point, applies the laboratory's data gate, confidence tiers and stability rule, harmonises the class to WHO-HAEM5 with the ICC term and the lineage, and proposes a result for review by a haematopathologist."
            }
        }
    }

    /// Known limitations.
    #[must_use]
    pub fn limitations(self) -> &'static [&'static str] {
        match self {
            Self::CnsMethylation => &[
                "A methylation class supports but does not replace histological and molecular diagnosis.",
                "Low tumour content, necrosis or few CpG sites can give low scores or a wrong class; a no-call is a valid result.",
                "Classes outside the classifiers' reference sets cannot be called and may be reported as the nearest class.",
                "Provisional results can change as more data arrive; the final report is the reference result.",
                "Scores from different classifiers are on different scales and are compared only through their tiers.",
            ],
            Self::AcuteLeukaemiaMethylation => &[
                "A methylation class supports but does not replace morphology, immunophenotyping, cytogenetics and molecular genetics.",
                "A low blast percentage can give a class resembling normal blood or a wrong class; a no-call is a valid result.",
                "Classes outside MARLIN's reference set cannot be called and may be reported as the nearest class.",
                "The methylation class is not a risk classification: no ELN or other risk group is assigned.",
                "Provisional results can change as more data arrive.",
            ],
        }
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

#[cfg(test)]
mod tests {
    use super::Profile;
    use crate::model::ClassifierId;

    /// Verifies: SRS-PRF-001
    #[test]
    fn profiles_fix_the_counted_classifiers_and_the_classification() {
        let cns = Profile::default();
        assert_eq!(cns, Profile::CnsMethylation);
        assert_eq!(cns.counted(), &ClassifierId::ALL);
        assert!(!cns.counts(ClassifierId::Marlin));
        assert!(cns.allows(ClassifierId::Marlin));
        assert_eq!(cns.classification(), "CNS5");
        assert!(cns.has_final_report());

        let aml = Profile::AcuteLeukaemiaMethylation;
        assert_eq!(aml.counted(), &[ClassifierId::Marlin]);
        assert!(aml.single_evidence());
        assert!(!aml.allows(ClassifierId::Sturgeon));
        assert_eq!(aml.classification(), "WHO-HAEM5");
        assert!(aml.has_lineage());
        assert!(!aml.has_final_report());
        assert_eq!(
            aml.specimen_kinds(),
            Some(&["peripheral blood", "bone marrow"][..])
        );
    }
}
