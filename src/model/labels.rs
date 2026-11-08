// SPDX-License-Identifier: AGPL-3.0-or-later
//! Label map (`labels.csv`): harmonises each classifier's raw class label to a WHO CNS5 family
//! and type. Owned and versioned by a neuropathologist.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::ingest::fsutil::read_stable;
use crate::model::ClassifierId;
use crate::model::rules::Loaded;

/// Columns `labels.csv` must have, in any order.
pub const COLUMNS: [&str; 5] = [
    "classifier",
    "raw_label",
    "cns5_family",
    "cns5_type",
    "display_name",
];

/// The CNS5 mapping of one raw label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// WHO CNS5 family, e.g. `Adult-type diffuse glioma`.
    pub cns5_family: String,
    /// WHO CNS5 type, e.g. `Glioblastoma, IDH-wildtype`.
    pub cns5_type: String,
    /// Name printed in the headline, e.g. `Glioblastoma, IDH-wildtype`.
    pub display_name: String,
}

/// Raw label → CNS5 mapping per classifier.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelMap {
    entries: BTreeMap<(ClassifierId, String), Label>,
}

#[derive(Debug, Deserialize)]
struct Row {
    classifier: String,
    raw_label: String,
    cns5_family: String,
    cns5_type: String,
    display_name: String,
}

impl LabelMap {
    /// Reads and validates `labels.csv`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Config`] for a missing column, an
    /// unknown classifier, an empty field or a duplicate `(classifier, raw_label)`.
    ///
    /// Implements: SRS-CFG-002
    pub fn load(path: &Path) -> Result<Loaded<Self>> {
        let (bytes, source) = read_stable(path)?;
        let value = Self::parse(path, &bytes)?;
        Ok(Loaded { value, source })
    }

    pub(crate) fn parse(path: &Path, bytes: &[u8]) -> Result<Self> {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(bytes);
        let headers = reader
            .headers()
            .map_err(|e| Error::config(path, e.to_string()))?
            .clone();
        for column in COLUMNS {
            if !headers.iter().any(|h| h == column) {
                return Err(Error::config(path, format!("missing column {column:?}")));
            }
        }
        let mut entries = BTreeMap::new();
        for (index, row) in reader.deserialize::<Row>().enumerate() {
            let line = index + 2;
            let row = row.map_err(|e| Error::config(path, format!("line {line}: {e}")))?;
            let classifier: ClassifierId = row
                .classifier
                .parse()
                .map_err(|e| Error::config(path, format!("line {line}: {e}")))?;
            if [
                &row.raw_label,
                &row.cns5_family,
                &row.cns5_type,
                &row.display_name,
            ]
            .iter()
            .any(|f| f.is_empty())
            {
                return Err(Error::config(path, format!("line {line}: empty field")));
            }
            let label = Label {
                cns5_family: row.cns5_family,
                cns5_type: row.cns5_type,
                display_name: row.display_name,
            };
            if entries
                .insert((classifier, row.raw_label.clone()), label)
                .is_some()
            {
                return Err(Error::config(
                    path,
                    format!(
                        "line {line}: duplicate label {:?} for {classifier}",
                        row.raw_label
                    ),
                ));
            }
        }
        Ok(Self { entries })
    }

    /// The mapping of `raw_label` for `classifier`, if any.
    #[must_use]
    pub fn get(&self, classifier: ClassifierId, raw_label: &str) -> Option<&Label> {
        self.entries.get(&(classifier, raw_label.to_owned()))
    }

    /// Number of mapped labels.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use super::LabelMap;
    use crate::model::ClassifierId;

    pub(crate) const LABELS: &str = "\
classifier,raw_label,cns5_family,cns5_type,display_name
sturgeon,GBM_IDHwt,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",\"Glioblastoma, IDH-wildtype\"
sturgeon,A_IDH,Adult-type diffuse glioma,\"Astrocytoma, IDH-mutant\",\"Astrocytoma, IDH-mutant\"
sturgeon,MB_SHH,Embryonal tumour,\"Medulloblastoma, SHH-activated\",\"Medulloblastoma, SHH-activated\"
nanodx,GBM_RTK_II,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",\"Glioblastoma, IDH-wildtype, RTK II\"
nanodx,A_IDH,Adult-type diffuse glioma,\"Astrocytoma, IDH-mutant\",\"Astrocytoma, IDH-mutant\"
nanodx,MB_SHH,Embryonal tumour,\"Medulloblastoma, SHH-activated\",\"Medulloblastoma, SHH-activated\"
pannanodx,GBM,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",Glioblastoma
pannanodx,A_IDH,Adult-type diffuse glioma,\"Astrocytoma, IDH-mutant\",\"Astrocytoma, IDH-mutant\"
pannanodx,MB_SHH,Embryonal tumour,\"Medulloblastoma, SHH-activated\",\"Medulloblastoma, SHH-activated\"
random_forest,GBM,Adult-type diffuse glioma,\"Glioblastoma, IDH-wildtype\",Glioblastoma
random_forest,A_IDH,Adult-type diffuse glioma,\"Astrocytoma, IDH-mutant\",\"Astrocytoma, IDH-mutant\"
random_forest,MB,Embryonal tumour,Medulloblastoma,Medulloblastoma
";

    pub(crate) fn labels() -> LabelMap {
        LabelMap::parse(Path::new("labels.csv"), LABELS.as_bytes()).unwrap()
    }

    /// Verifies: SRS-CFG-002
    #[test]
    fn labels_map_raw_labels_to_cns5() {
        let map = labels();
        assert_eq!(map.len(), 12);
        let label = map.get(ClassifierId::Nanodx, "GBM_RTK_II").unwrap();
        assert_eq!(label.cns5_family, "Adult-type diffuse glioma");
        assert_eq!(label.cns5_type, "Glioblastoma, IDH-wildtype");
        assert!(map.get(ClassifierId::Sturgeon, "GBM_RTK_II").is_none());
    }

    /// Verifies: SRS-CFG-002
    #[test]
    fn duplicates_unknown_classifiers_and_missing_columns_are_rejected() {
        let path = Path::new("labels.csv");
        let dup = format!("{LABELS}sturgeon,A_IDH,X,Y,Z\n");
        let err = LabelMap::parse(path, dup.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("duplicate"), "{err}");

        let unknown = format!("{LABELS}marlin,A_IDH,X,Y,Z\n");
        let err = LabelMap::parse(path, unknown.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("unknown classifier"), "{err}");

        let err =
            LabelMap::parse(path, b"classifier,raw_label,cns5_family\nsturgeon,A,B\n").unwrap_err();
        assert!(err.to_string().contains("missing column"), "{err}");

        let empty = format!("{LABELS}sturgeon,O_IDH,,Y,Z\n");
        let err = LabelMap::parse(path, empty.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("empty field"), "{err}");
    }
}
