// SPDX-License-Identifier: AGPL-3.0-or-later
//! The full label map (`config/examples/labels.robin-full.csv`, written by
//! `tools/labels/make_labels.py`): every class of every ROBIN classifier is mapped, and a
//! Heidelberg class gets the same CNS5 family and type from every classifier that has it.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use batman::model::ClassifierId;
use batman::model::labels::LabelMap;

fn full() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("config/examples/labels.robin-full.csv")
}

fn rows() -> Vec<BTreeMap<String, String>> {
    csv::Reader::from_path(full())
        .unwrap()
        .deserialize()
        .map(Result::unwrap)
        .collect()
}

/// Verifies: SRS-CFG-002
#[test]
fn full_label_map_loads_and_covers_every_robin_class() {
    let map = LabelMap::load(&full()).unwrap().value;
    assert_eq!(map.len(), 493);
    let rows = rows();
    let count = |c: &str| rows.iter().filter(|r| r["classifier"] == c).count();
    assert_eq!(count("sturgeon"), 91);
    assert_eq!(count("nanodx"), 91);
    assert_eq!(count("pannanodx"), 178);
    assert_eq!(count("random_forest"), 91);
    assert_eq!(count("marlin"), 42);
}

/// Verifies: SRS-CFG-002, SRS-DEC-004
#[test]
fn one_heidelberg_class_has_one_family_and_type_across_classifiers() {
    let mut seen: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for row in rows().iter().filter(|r| r["classifier"] != "marlin") {
        let mapped = (row["cns5_family"].clone(), row["cns5_type"].clone());
        let entry = seen
            .entry(row["methylation_class"].clone())
            .or_insert_with(|| {
                (
                    mapped.0.clone(),
                    mapped.1.clone(),
                    row["classifier"].clone(),
                )
            });
        assert_eq!(
            (&entry.0, &entry.1),
            (&mapped.0, &mapped.1),
            "{} maps {:?} differently from {}",
            row["classifier"],
            row["raw_label"],
            entry.2
        );
    }

    let map = LabelMap::load(&full()).unwrap().value;
    let gbm = [
        (ClassifierId::Sturgeon, "Glioblastoma - GBM - RTK II"),
        (ClassifierId::Nanodx, "GBM, RTK II"),
        (ClassifierId::Pannanodx, "GBM, RTK II"),
        (ClassifierId::RandomForest, "GBM_RTK_II"),
    ];
    for (id, raw) in gbm {
        let label = map.get(id, raw).unwrap();
        assert_eq!(label.cns5_family, "Adult-type diffuse glioma");
        assert_eq!(label.cns5_type, "Glioblastoma, IDH-wildtype");
    }
    // NanoDX and PanNanoDX spell the pineoblastoma classes with two spaces.
    assert!(map.get(ClassifierId::Nanodx, "PIN T,  PB A").is_some());
    assert!(map.get(ClassifierId::Nanodx, "PIN T, PB A").is_none());
}

/// Verifies: SRS-CFG-002, SRS-PRF-001
#[test]
fn controls_are_mapped_and_marlin_rows_carry_a_lineage() {
    let rows = rows();
    let controls = |c: &str| {
        rows.iter()
            .filter(|r| r["classifier"] == c && r["cns5_family"].contains("control"))
            .count()
    };
    assert_eq!(controls("sturgeon"), 9);
    assert_eq!(controls("nanodx"), 9);
    assert_eq!(controls("random_forest"), 9);
    assert_eq!(controls("pannanodx"), 12);
    assert_eq!(controls("marlin"), 4);
    for row in rows.iter().filter(|r| r["classifier"] == "marlin") {
        assert!(
            !row["lineage"].is_empty(),
            "{:?} has no lineage",
            row["raw_label"]
        );
    }
    for row in rows.iter().filter(|r| r["classifier"] != "marlin") {
        assert!(row["lineage"].is_empty() && row["icc_term"].is_empty());
    }
}
