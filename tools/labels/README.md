# Full ROBIN label map

`make_labels.py` writes `config/examples/labels.robin-full.csv`, a label map with a row for
every class of every methylation classifier ROBIN runs and batman reads:

| Classifier | Classes | Raw labels as ROBIN writes them | Read from |
|---|---|---|---|
| Sturgeon | 91 | `Glioblastoma - GBM - RTK II` | `decoding.json` in `general.zip` (ROBIN release v0.5 asset `general_model`, sha256 `706e043f…bbe26`) |
| NanoDX | 91 | `GBM, RTK II` | `LabelEncoder.classes_` in `Capper_et_al_NN_v2.pkl` (ROBIN release v0.5 asset `capper_model`, sha256 `00b05dc5…cbbd5`) |
| PanNanoDX | 178 | `GBM, RTK II` | `LabelEncoder.classes_` in `pancan_devel_v5i_NN_v2.pkl` (ROBIN release v0.5 asset `pancan_model`, sha256 `4d4193ff…36806`) |
| Random forest | 91 | `GBM_RTK_II` | levels of `Dx` in `bin/capper_top_100k_betas_binarised.Rdata` of the `hv_rapidCNS2` submodule (mattloose/hv_rapidCNS2_mod) |
| MARLIN | 42 | `HOX Grp 4` | `class_name_current` in `src/robin/resources/marlin/marlin_v1.class_annotations.xlsx` of ROBIN, the names ROBIN's MARLIN predictor writes |

The class lists are in `classes/`, exactly as read (ROBIN at commit `ae176a7`, 2026-11-17).
`classes/heidelberg_dictionary.json` holds the methylation class names and families of the
Heidelberg classes, from `static/Capper_et_al_dictionary.txt` and
`static/pancan_devel_v5i_dictionary.txt` of nanoDx (gitlab.com/pesk/nanoDx). Sturgeon, NanoDX
and the random forest share the 91 classes of the Heidelberg CNS reference (Capper et al.
2018, v11b4) under three spellings. PanNanoDX has 88 of them, replaces `LYMPHO`, `SFT HMPC` and
`CHORDM` with `DLBCL`, `SFT` and `CHORD`, and adds sarcoma (Koelsche et al. 2021), TCGA and
other extracranial classes.

Columns:

- `cns5_family`, `cns5_type`: WHO CNS5 family and type for the CNS classifiers, WHO-HAEM5
  family and type for MARLIN. The same Heidelberg class maps to the same family and type from
  every classifier (`tests/labels_full.rs`). Extracranial carcinomas map to `Metastasis to the
  CNS`, bone and soft tissue tumours to `Mesenchymal, non-meningothelial tumour`, and the control
  classes to `Non-neoplastic control tissue` (CNS) or `Non-leukaemic control` (MARLIN).
  Olfactory neuroblastoma and retinoblastoma are not CNS5 entities and say so in their family.
- `icc_term`, `lineage`: MARLIN only. The lineage follows MARLIN's lineage groups (AML →
  Myeloid, B-ALL → B-lymphoid, T-ALL → T-lymphoid, ALAL → Ambiguous lineage, Controls →
  Control). The ICC term is left empty where the International Consensus Classification has no
  matching entity.
- `methylation_class`, `methylation_class_family`, `source`: provenance for the reviewer. batman
  ignores them.

The mapping is for testing. It is not validated: before clinical use a neuropathologist (CNS)
and a haematopathologist (MARLIN) review and sign every row, as `config/examples/README.md`
requires of any label map.

ROBIN also runs Lamprey, Tucan and MNP-Flex, which batman does not read; they have no rows.
