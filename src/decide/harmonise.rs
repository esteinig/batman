// SPDX-License-Identifier: AGPL-3.0-or-later
//! Label harmonisation: raw classifier label → WHO CNS5 family and type.

use crate::model::ClassifierId;
use crate::model::labels::{Label, LabelMap};
use crate::model::rules::CompareLevel;

/// The CNS5 mapping of a classifier's top class, or `None` if `labels.csv` has no entry.
///
/// An unmapped label never contributes to the integrated result; `decide` records a warning.
///
/// Implements: SRS-DEC-004
#[must_use]
pub fn harmonise<'a>(
    labels: &'a LabelMap,
    classifier: ClassifierId,
    raw: &str,
) -> Option<&'a Label> {
    labels.get(classifier, raw)
}

/// The value calls are compared on at `level`.
#[must_use]
pub fn compare_key(label: &Label, level: CompareLevel) -> &str {
    match level {
        CompareLevel::Family => &label.cns5_family,
        CompareLevel::Type => &label.cns5_type,
    }
}

#[cfg(test)]
mod tests {
    use super::{compare_key, harmonise};
    use crate::model::ClassifierId;
    use crate::model::labels::tests::labels;
    use crate::model::rules::CompareLevel;

    /// Verifies: SRS-DEC-004
    #[test]
    fn raw_labels_from_different_classifiers_meet_at_family_level() {
        let labels = labels();
        let s = harmonise(&labels, ClassifierId::Sturgeon, "GBM_IDHwt").unwrap();
        let n = harmonise(&labels, ClassifierId::Nanodx, "GBM_RTK_II").unwrap();
        assert_eq!(
            compare_key(s, CompareLevel::Family),
            compare_key(n, CompareLevel::Family)
        );
        assert_eq!(
            compare_key(s, CompareLevel::Type),
            "Glioblastoma, IDH-wildtype"
        );
        assert!(harmonise(&labels, ClassifierId::Nanodx, "GBM_IDHwt").is_none());
    }
}
