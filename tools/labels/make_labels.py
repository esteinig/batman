#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Writes a label map that covers every class of every ROBIN methylation classifier.

The class lists in `classes/` were read from the models ROBIN runs (see `README.md` in this
folder for where each came from). This script joins them with the harmonisation tables below
and writes `config/examples/labels.robin-full.csv`:

    python3 tools/labels/make_labels.py

The mapping is a starting point for testing. It is not validated: before clinical use a
neuropathologist (CNS) and a haematopathologist (MARLIN) review and sign every row.
"""

from __future__ import annotations

import csv
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CLASSES = HERE / "classes"
DEFAULT_OUT = HERE.parent.parent / "config" / "examples" / "labels.robin-full.csv"

COLUMNS = [
    "classifier",
    "raw_label",
    "cns5_family",
    "cns5_type",
    "display_name",
    "icc_term",
    "lineage",
    "methylation_class",
    "methylation_class_family",
    "source",
]

# WHO CNS5 (2021) families, in the singular form batman's examples use.
ADULT = "Adult-type diffuse glioma"
PLGG = "Paediatric-type diffuse low-grade glioma"
PHGG = "Paediatric-type diffuse high-grade glioma"
CIRC = "Circumscribed astrocytic glioma"
GNT = "Glioneuronal and neuronal tumour"
EPN = "Ependymal tumour"
PLEX = "Choroid plexus tumour"
EMB = "Embryonal tumour"
PIN = "Pineal tumour"
NERVE = "Cranial and paraspinal nerve tumour"
MNG = "Meningioma"
MES = "Mesenchymal, non-meningothelial tumour"
MEL = "Melanocytic tumour"
HAEM = "Haematolymphoid tumour"
GCT = "Germ cell tumour"
SELLA = "Tumour of the sellar region"
MET = "Metastasis to the CNS"
CTRL = "Non-neoplastic control tissue"
# Not CNS5 families: tumours of neighbouring sites that the Heidelberg reference includes.
SINONASAL = "Sinonasal tumour (not a CNS5 family)"
EYE = "Eye tumour (not a CNS5 family)"

PHGG_WT = "Diffuse paediatric-type high-grade glioma, H3-wildtype and IDH-wildtype"
GBM = "Glioblastoma, IDH-wildtype"
PA = "Pilocytic astrocytoma"
MB_SHH = "Medulloblastoma, SHH-activated"
MB_NON = "Medulloblastoma, non-WNT/non-SHH"
ATRT = "Atypical teratoid/rhabdoid tumour"
SUBEPN = "Subependymoma"
PLEX_T = "Choroid plexus papilloma, atypical papilloma or carcinoma"
PB = "Pineoblastoma"
PTPR = "Papillary tumour of the pineal region"
PIT = "Pituitary adenoma/PitNET"
CPH = "Craniopharyngioma"
ENB = "Olfactory neuroblastoma"
DLBCL = "Diffuse large B-cell lymphoma"

# Heidelberg CNS classes (Capper et al. 2018, v11b4), keyed by the NanoDX spelling:
# (CNS5 family, CNS5 type, display name).
CNS: dict[str, tuple[str, str, str]] = {
    "A IDH": (ADULT, "Astrocytoma, IDH-mutant", "Astrocytoma, IDH-mutant"),
    "A IDH, HG": (ADULT, "Astrocytoma, IDH-mutant", "Astrocytoma, IDH-mutant, high grade"),
    "O IDH": (
        ADULT,
        "Oligodendroglioma, IDH-mutant and 1p/19q-codeleted",
        "Oligodendroglioma, IDH-mutant and 1p/19q-codeleted",
    ),
    "GBM, RTK I": (ADULT, GBM, "Glioblastoma, IDH-wildtype, RTK I"),
    "GBM, RTK II": (ADULT, GBM, "Glioblastoma, IDH-wildtype, RTK II"),
    "GBM, RTK III": (ADULT, GBM, "Glioblastoma, IDH-wildtype, RTK III"),
    "GBM, MES": (ADULT, GBM, "Glioblastoma, IDH-wildtype, mesenchymal"),
    "GBM, MID": (PHGG, PHGG_WT, "Diffuse paediatric-type high-grade glioma, H3-/IDH-wildtype, midline"),
    "GBM, MYCN": (PHGG, PHGG_WT, "Diffuse paediatric-type high-grade glioma, H3-/IDH-wildtype, MYCN"),
    "GBM, G34": (PHGG, "Diffuse hemispheric glioma, H3 G34-mutant", "Diffuse hemispheric glioma, H3 G34-mutant"),
    "DMG, K27": (PHGG, "Diffuse midline glioma, H3 K27-altered", "Diffuse midline glioma, H3 K27-altered"),
    "IHG": (PHGG, "Infant-type hemispheric glioma", "Infant-type hemispheric glioma"),
    "LGG, MYB": (
        PLGG,
        "Diffuse astrocytoma, MYB- or MYBL1-altered",
        "Diffuse astrocytoma, MYB- or MYBL1-altered",
    ),
    "LGG, PA PF": (CIRC, PA, "Pilocytic astrocytoma, posterior fossa"),
    "LGG, PA MID": (CIRC, PA, "Pilocytic astrocytoma, midline"),
    "LGG, PA/GG ST": (CIRC, PA, "Pilocytic astrocytoma or ganglioglioma, hemispheric"),
    "ANA PA": (
        CIRC,
        "High-grade astrocytoma with piloid features",
        "High-grade astrocytoma with piloid features",
    ),
    "PXA": (CIRC, "Pleomorphic xanthoastrocytoma", "Pleomorphic xanthoastrocytoma"),
    "LGG, SEGA": (CIRC, "Subependymal giant cell astrocytoma", "Subependymal giant cell astrocytoma"),
    "CHGL": (CIRC, "Chordoid glioma", "Chordoid glioma"),
    "HGNET, MN1": (CIRC, "Astroblastoma, MN1-altered", "Astroblastoma, MN1-altered"),
    "LGG, GG": (GNT, "Ganglioglioma", "Ganglioglioma"),
    "LGG, DIG/DIA": (
        GNT,
        "Desmoplastic infantile ganglioglioma/desmoplastic infantile astrocytoma",
        "Desmoplastic infantile ganglioglioma/desmoplastic infantile astrocytoma",
    ),
    "LGG, DNT": (GNT, "Dysembryoplastic neuroepithelial tumour", "Dysembryoplastic neuroepithelial tumour"),
    "LGG, RGNT": (GNT, "Rosette-forming glioneuronal tumour", "Rosette-forming glioneuronal tumour"),
    "DLGNT": (GNT, "Diffuse leptomeningeal glioneuronal tumour", "Diffuse leptomeningeal glioneuronal tumour"),
    "CN": (GNT, "Central neurocytoma", "Central neurocytoma"),
    "LIPN": (GNT, "Cerebellar liponeurocytoma", "Cerebellar liponeurocytoma"),
    "EPN, RELA": (
        EPN,
        "Supratentorial ependymoma, ZFTA fusion-positive",
        "Supratentorial ependymoma, ZFTA fusion-positive",
    ),
    "EPN, YAP": (
        EPN,
        "Supratentorial ependymoma, YAP1 fusion-positive",
        "Supratentorial ependymoma, YAP1 fusion-positive",
    ),
    "EPN, PF A": (EPN, "Posterior fossa group A (PFA) ependymoma", "Posterior fossa group A (PFA) ependymoma"),
    "EPN, PF B": (EPN, "Posterior fossa group B (PFB) ependymoma", "Posterior fossa group B (PFB) ependymoma"),
    "EPN, SPINE": (EPN, "Spinal ependymoma", "Spinal ependymoma"),
    "EPN, MPE": (EPN, "Myxopapillary ependymoma", "Myxopapillary ependymoma"),
    "SUBEPN, PF": (EPN, SUBEPN, "Subependymoma, posterior fossa"),
    "SUBEPN, ST": (EPN, SUBEPN, "Subependymoma, supratentorial"),
    "SUBEPN, SPINE": (EPN, SUBEPN, "Subependymoma, spinal"),
    "PLEX, AD": (PLEX, PLEX_T, "Choroid plexus tumour, adult"),
    "PLEX, PED A": (PLEX, PLEX_T, "Choroid plexus tumour, paediatric A"),
    "PLEX, PED B": (PLEX, PLEX_T, "Choroid plexus tumour, paediatric B"),
    "MB, WNT": (EMB, "Medulloblastoma, WNT-activated", "Medulloblastoma, WNT-activated"),
    "MB, SHH CHL AD": (EMB, MB_SHH, "Medulloblastoma, SHH-activated, child and adult"),
    "MB, SHH INF": (EMB, MB_SHH, "Medulloblastoma, SHH-activated, infant"),
    "MB, G3": (EMB, MB_NON, "Medulloblastoma, non-WNT/non-SHH, group 3"),
    "MB, G4": (EMB, MB_NON, "Medulloblastoma, non-WNT/non-SHH, group 4"),
    "ATRT, MYC": (EMB, ATRT, "Atypical teratoid/rhabdoid tumour, MYC"),
    "ATRT, SHH": (EMB, ATRT, "Atypical teratoid/rhabdoid tumour, SHH"),
    "ATRT, TYR": (EMB, ATRT, "Atypical teratoid/rhabdoid tumour, TYR"),
    "ETMR": (EMB, "Embryonal tumour with multilayered rosettes", "Embryonal tumour with multilayered rosettes"),
    "CNS NB, FOXR2": (EMB, "CNS neuroblastoma, FOXR2-activated", "CNS neuroblastoma, FOXR2-activated"),
    "HGNET, BCOR": (
        EMB,
        "CNS tumour with BCOR internal tandem duplication",
        "CNS tumour with BCOR internal tandem duplication",
    ),
    "PIN T,  PB A": (PIN, PB, "Pineoblastoma, group A, or intracranial retinoblastoma"),
    "PIN T,  PB B": (PIN, PB, "Pineoblastoma, group B"),
    "PIN T, PPT": (
        PIN,
        "Pineal parenchymal tumour of intermediate differentiation",
        "Pineal parenchymal tumour",
    ),
    "PTPR, A": (PIN, PTPR, "Papillary tumour of the pineal region, group A"),
    "PTPR, B": (PIN, PTPR, "Papillary tumour of the pineal region, group B"),
    "SCHW": (NERVE, "Schwannoma", "Schwannoma"),
    "SCHW, MEL": (NERVE, "Malignant melanotic nerve sheath tumour", "Malignant melanotic nerve sheath tumour"),
    "PGG, nC": (NERVE, "Paraganglioma", "Paraganglioma, spinal, non-CIMP"),
    "MNG": (MNG, "Meningioma", "Meningioma"),
    "SFT HMPC": (MES, "Solitary fibrous tumour", "Solitary fibrous tumour"),
    "HMB": (MES, "Haemangioblastoma", "Haemangioblastoma"),
    "EWS": (MES, "Ewing sarcoma", "Ewing sarcoma"),
    "EFT, CIC": (MES, "CIC-rearranged sarcoma", "CIC-rearranged sarcoma"),
    "CHORDM": (MES, "Chordoma", "Chordoma"),
    "MELAN": (MEL, "Melanoma", "Melanoma"),
    "MELCYT": (MEL, "Meningeal melanocytoma", "Meningeal melanocytoma"),
    "LYMPHO": (HAEM, DLBCL, "Diffuse large B-cell lymphoma of the CNS"),
    "PLASMA": (HAEM, "Plasmacytoma", "Plasmacytoma"),
    "CPH, ADM": (SELLA, "Adamantinomatous craniopharyngioma", "Adamantinomatous craniopharyngioma"),
    "CPH, PAP": (SELLA, "Papillary craniopharyngioma", "Papillary craniopharyngioma"),
    "PITAD, ACTH": (SELLA, PIT, "Pituitary adenoma/PitNET, corticotroph (ACTH)"),
    "PITAD, FSH LH": (SELLA, PIT, "Pituitary adenoma/PitNET, gonadotroph (FSH/LH)"),
    "PITAD, PRL": (SELLA, PIT, "Pituitary adenoma/PitNET, lactotroph (PRL)"),
    "PITAD, STH DNS A": (SELLA, PIT, "Pituitary adenoma/PitNET, somatotroph, densely granulated A"),
    "PITAD, STH DNS B": (SELLA, PIT, "Pituitary adenoma/PitNET, somatotroph, densely granulated B"),
    "PITAD, STH SPA": (SELLA, PIT, "Pituitary adenoma/PitNET, somatotroph, sparsely granulated"),
    "PITAD, TSH": (SELLA, PIT, "Pituitary adenoma/PitNET, thyrotroph (TSH)"),
    "PITUI": (
        SELLA,
        "Pituicytoma, granular cell tumour of the sellar region and spindle cell oncocytoma",
        "Pituicytoma, granular cell tumour or spindle cell oncocytoma",
    ),
    "ENB, A": (SINONASAL, ENB, "Olfactory neuroblastoma, A"),
    "ENB, B": (SINONASAL, ENB, "Olfactory neuroblastoma, B"),
    "RETB": (EYE, "Retinoblastoma", "Retinoblastoma"),
    "CONTR, ADENOPIT": (CTRL, "Control tissue, anterior pituitary", "Control tissue, anterior pituitary"),
    "CONTR, CEBM": (CTRL, "Control tissue, cerebellar hemisphere", "Control tissue, cerebellar hemisphere"),
    "CONTR, HEMI": (CTRL, "Control tissue, hemispheric cortex", "Control tissue, hemispheric cortex"),
    "CONTR, HYPTHAL": (CTRL, "Control tissue, hypothalamus", "Control tissue, hypothalamus"),
    "CONTR, INFLAM": (
        CTRL,
        "Control tissue, inflammatory tumour microenvironment",
        "Control tissue, inflammatory tumour microenvironment",
    ),
    "CONTR, PINEAL": (CTRL, "Control tissue, pineal gland", "Control tissue, pineal gland"),
    "CONTR, PONS": (CTRL, "Control tissue, pons", "Control tissue, pons"),
    "CONTR, REACT": (
        CTRL,
        "Control tissue, reactive tumour microenvironment",
        "Control tissue, reactive tumour microenvironment",
    ),
    "CONTR, WM": (CTRL, "Control tissue, white matter", "Control tissue, white matter"),
}


def _same(family: str, name: str) -> tuple[str, str, str]:
    return (family, name, name)


# Classes PanNanoDX adds to the CNS classes (sarcoma classifier and TCGA reference). The three
# that replace CNS classes (DLBCL, SFT, CHORD) get the family and type of the class they replace.
PAN: dict[str, tuple[str, str, str]] = {
    "DLBCL": (HAEM, DLBCL, DLBCL),
    "SFT": _same(MES, "Solitary fibrous tumour"),
    "CHORD": _same(MES, "Chordoma"),
    "CHORD (DD)": (MES, "Chordoma", "Chordoma, dedifferentiated"),
    "LCH": _same(HAEM, "Langerhans cell histiocytosis"),
    "iGCT-G": _same(GCT, "Germinoma"),
    "MPNST": _same(NERVE, "Malignant peripheral nerve sheath tumour"),
    "NFB": _same(NERVE, "Neurofibroma"),
    "NFB (PLEX)": (NERVE, "Neurofibroma", "Neurofibroma, plexiform"),
    "PCPG": (NERVE, "Paraganglioma", "Phaeochromocytoma or paraganglioma"),
    "UVM": (MEL, "Melanoma", "Uveal melanoma"),
    "CTRL (BLOOD)": _same(CTRL, "Control tissue, blood"),
    "CTRL (MUS)": _same(CTRL, "Control tissue, skeletal muscle"),
    "CTRL (REA)": _same(CTRL, "Control tissue, reactive tissue"),
    # Bone and soft tissue (Koelsche et al. 2021 sarcoma classifier).
    "ALMO/MPC": _same(MES, "Angioleiomyoma or myopericytoma"),
    "AFH": _same(MES, "Angiomatoid fibrous histiocytoma"),
    "AFX/PDS": _same(MES, "Atypical fibroxanthoma or pleomorphic dermal sarcoma"),
    "AS": _same(MES, "Angiosarcoma"),
    "ASPS": _same(MES, "Alveolar soft part sarcoma"),
    "CB": _same(MES, "Chondroblastoma"),
    "CCS": _same(MES, "Clear cell sarcoma of soft tissue"),
    "CCSK": _same(MES, "Clear cell sarcoma of the kidney"),
    "CSA (A)": (MES, "Chondrosarcoma", "Chondrosarcoma, group A"),
    "CSA (B)": (MES, "Chondrosarcoma", "Chondrosarcoma, group B"),
    "CSA (CC)": (MES, "Chondrosarcoma", "Chondrosarcoma, clear cell"),
    "CSA (IDH A)": (MES, "Chondrosarcoma", "Chondrosarcoma, IDH-mutant, group A"),
    "CSA (IDH B)": (MES, "Chondrosarcoma", "Chondrosarcoma, IDH-mutant, group B"),
    "CSA (MES)": _same(MES, "Mesenchymal chondrosarcoma"),
    "DFSP": _same(MES, "Dermatofibrosarcoma protuberans"),
    "DSRCT": _same(MES, "Desmoplastic small round cell tumour"),
    "DTFM": _same(MES, "Desmoid-type fibromatosis"),
    "EHE": _same(MES, "Epithelioid haemangioendothelioma"),
    "EMCS": _same(MES, "Extraskeletal myxoid chondrosarcoma"),
    "ES": _same(MES, "Epithelioid sarcoma"),
    "ESS (HG)": _same(MES, "Endometrial stromal sarcoma, high grade"),
    "ESS (LG)": _same(MES, "Endometrial stromal sarcoma, low grade"),
    "FDY": _same(MES, "Fibrous dysplasia"),
    "GCTB": _same(MES, "Giant cell tumour of bone"),
    "GIST": _same(MES, "Gastrointestinal stromal tumour"),
    "IFS": _same(MES, "Infantile fibrosarcoma"),
    "IMT": _same(MES, "Inflammatory myofibroblastic tumour"),
    "Kaposi": _same(MES, "Kaposi sarcoma"),
    "LGFMS": _same(MES, "Low-grade fibromyxoid sarcoma"),
    "LIPO": _same(MES, "Lipoma"),
    "LMO": _same(MES, "Leiomyoma"),
    "LMS": _same(MES, "Leiomyosarcoma"),
    "MLS": _same(MES, "Myxoid liposarcoma"),
    "MO": _same(MES, "Myositis ossificans"),
    "MP": _same(MES, "Myositis proliferans"),
    "MRT": _same(MES, "Malignant rhabdoid tumour (extracranial)"),
    "NFA": _same(MES, "Nodular fasciitis"),
    "OB": _same(MES, "Osteoblastoma"),
    "OFMT": _same(MES, "Ossifying fibromyxoid tumour"),
    "OS (HG)": _same(MES, "Osteosarcoma, high grade"),
    "RMS (ALV)": (MES, "Rhabdomyosarcoma", "Alveolar rhabdomyosarcoma"),
    "RMS (EMB)": (MES, "Rhabdomyosarcoma", "Embryonal rhabdomyosarcoma"),
    "RMS (MYOD1)": (MES, "Rhabdomyosarcoma", "Spindle cell rhabdomyosarcoma, MYOD1-mutant"),
    "SARC (MPNST-like)": _same(MES, "Sarcoma, MPNST-like"),
    "SARC (RMS-like)": _same(MES, "Sarcoma, rhabdomyosarcoma-like"),
    "SBRCT (BCOR)": _same(MES, "Round cell sarcoma with BCOR alteration"),
    "SBRCT (CIC)": (MES, "CIC-rearranged sarcoma", "Round cell sarcoma with CIC alteration"),
    "SEF": _same(MES, "Sclerosing epithelioid fibrosarcoma"),
    "SYSA": _same(MES, "Synovial sarcoma"),
    "USARC": _same(MES, "Undifferentiated sarcoma"),
    "WDLS/DDLS": _same(MES, "Well-differentiated or dedifferentiated liposarcoma"),
    # Carcinomas and other extracranial tumours (TCGA and others): metastases to the CNS.
    "ACC": _same(MET, "Adrenocortical carcinoma"),
    "BLCA": _same(MET, "Urothelial carcinoma of the bladder"),
    "BRCA": _same(MET, "Breast carcinoma"),
    "CESC": _same(MET, "Cervical squamous cell carcinoma or endocervical adenocarcinoma"),
    "CHOL": _same(MET, "Cholangiocarcinoma"),
    "CO-READ": _same(MET, "Colorectal adenocarcinoma"),
    "HNSC": _same(MET, "Head and neck squamous cell carcinoma"),
    "KICH": (MET, "Renal cell carcinoma", "Chromophobe renal cell carcinoma"),
    "KIRC": (MET, "Renal cell carcinoma", "Clear cell renal cell carcinoma"),
    "KIRP": (MET, "Renal cell carcinoma", "Papillary renal cell carcinoma"),
    "LIHC": _same(MET, "Hepatocellular carcinoma"),
    "LUAD": _same(MET, "Lung adenocarcinoma"),
    "LUSC": _same(MET, "Lung squamous cell carcinoma"),
    "SCLC": _same(MET, "Small cell lung carcinoma"),
    "MESO": _same(MET, "Mesothelioma"),
    "PAAD": _same(MET, "Pancreatic adenocarcinoma"),
    "PanNET": _same(MET, "Pancreatic neuroendocrine tumour"),
    "PRAD": _same(MET, "Prostate adenocarcinoma"),
    "SCC (CUT)": _same(MET, "Cutaneous squamous cell carcinoma"),
    "STAD": _same(MET, "Gastric adenocarcinoma"),
    "THCA": _same(MET, "Thyroid carcinoma"),
    "THYM": _same(MET, "Thymoma"),
    "UCEC": _same(MET, "Endometrial carcinoma"),
    "UCS": _same(MET, "Uterine carcinosarcoma"),
    "NB": _same(MET, "Neuroblastoma (peripheral)"),
}

# MARLIN (v1, 42 classes), keyed by `class_name_current`, the name ROBIN writes:
# (WHO-HAEM5 family, WHO-HAEM5 type, display name, ICC 2022 term, lineage).
AML = "Acute myeloid leukaemia with defining genetic abnormalities"
AML_DIFF = "Acute myeloid leukaemia, defined by differentiation"
AML_OTHER = "Acute myeloid leukaemia with other defined genetic alterations"
AML_NPM1 = "Acute myeloid leukaemia with NPM1 mutation"
AML_KMT2A = "Acute myeloid leukaemia with KMT2A rearrangement"
AML_MR = "Acute myeloid leukaemia, myelodysplasia-related"
ICC_RARE = "AML with other rare recurring translocations"
ICC_KMT2A = "AML with other KMT2A rearrangements"
BALL = "B-lymphoblastic leukaemia/lymphoma"
BALL_OTHER = "B-lymphoblastic leukaemia/lymphoma with other defined genetic abnormalities"
BALL_LIKE = "B-lymphoblastic leukaemia/lymphoma with BCR::ABL1-like features"
TALL = "T-lymphoblastic leukaemia/lymphoma"
TALL_NOS = "T-lymphoblastic leukaemia/lymphoma, NOS"
ALAL = "Acute leukaemia of mixed or ambiguous lineage"
LCTRL = "Non-leukaemic control"
MY, BL, TL, AMB, CT = "Myeloid", "B-lymphoid", "T-lymphoid", "Ambiguous lineage", "Control"

MARLIN: dict[str, tuple[str, str, str, str, str]] = {
    "RUNX1::RUNX1T1": (
        AML, "Acute myeloid leukaemia with RUNX1::RUNX1T1 fusion",
        "Acute myeloid leukaemia with RUNX1::RUNX1T1 fusion",
        "AML with t(8;21)(q22;q22.1)/RUNX1::RUNX1T1", MY,
    ),
    "CBFB::MYH11": (
        AML, "Acute myeloid leukaemia with CBFB::MYH11 fusion",
        "Acute myeloid leukaemia with CBFB::MYH11 fusion",
        "AML with inv(16)(p13.1q22) or t(16;16)(p13.1;q22)/CBFB::MYH11", MY,
    ),
    "PML::RARA": (
        AML, "Acute promyelocytic leukaemia with PML::RARA fusion",
        "Acute promyelocytic leukaemia with PML::RARA fusion",
        "APL with t(15;17)(q24.1;q21.2)/PML::RARA", MY,
    ),
    "CEBPA": (
        AML, "Acute myeloid leukaemia with CEBPA mutation",
        "Acute myeloid leukaemia with CEBPA mutation",
        "AML with in-frame bZIP CEBPA mutations", MY,
    ),
    "FUS_r": (
        AML, AML_OTHER, "Acute myeloid leukaemia with FUS rearrangement",
        "AML with other rare recurring translocations (t(16;21)(p11.2;q22.2)/FUS::ERG)", MY,
    ),
    "ETV6::MNX1": (
        AML, AML_OTHER, "Acute myeloid leukaemia with ETV6::MNX1 fusion",
        "AML with other rare recurring translocations (t(7;12)(q36.3;p13.2)/ETV6::MNX1)", MY,
    ),
    "HNRNPH1::ERG": (
        AML, AML_OTHER, "Acute myeloid leukaemia with HNRNPH1::ERG fusion", ICC_RARE, MY,
    ),
    "CBFA2T3::GLIS2": (
        AML, AML_OTHER, "Acute megakaryoblastic leukaemia with CBFA2T3::GLIS2 fusion",
        "AML with other rare recurring translocations (inv(16)(p13.3q24.3)/CBFA2T3::GLIS2)", MY,
    ),
    "AMKL_mixed": (
        AML_DIFF, "Acute megakaryoblastic leukaemia",
        "Acute megakaryoblastic leukaemia, other genetics", "", MY,
    ),
    "HOX Grp 1": (AML, AML_NPM1, "Acute myeloid leukaemia with NPM1 mutation, with DNMT3A", "AML with mutated NPM1", MY),
    "HOX Grp 2": (AML, AML_NPM1, "Acute myeloid leukaemia with NPM1 mutation, with TET2", "AML with mutated NPM1", MY),
    "HOX Grp 3": (AML, AML_NPM1, "Acute myeloid leukaemia with NPM1 mutation, with IDH1/2", "AML with mutated NPM1", MY),
    "HOX Grp 4": (AML, AML_NPM1, "Acute myeloid leukaemia with NPM1 mutation", "AML with mutated NPM1", MY),
    "HOX Grp 5": (AML, AML_KMT2A, "Acute myeloid leukaemia with KMT2A rearrangement, group B", ICC_KMT2A, MY),
    "HOX Grp 6": (
        AML, AML_OTHER, "Acute myeloid leukaemia with KAT6A rearrangement",
        "AML with other rare recurring translocations (t(8;16)(p11.2;p13.3)/KAT6A::CREBBP)", MY,
    ),
    "HOX Grp 7": (
        AML, AML_KMT2A, "Acute myeloid leukaemia with KMT2A rearrangement, group A",
        "AML with t(9;11)(p21.3;q23.3)/MLLT3::KMT2A or other KMT2A rearrangements", MY,
    ),
    "HOX Grp 8": (AML, AML_KMT2A, "Acute myeloid leukaemia with KMT2A rearrangement, group D", ICC_KMT2A, MY),
    "HOX Grp 9": (AML, AML_KMT2A, "Acute myeloid leukaemia with KMT2A rearrangement, group C", ICC_KMT2A, MY),
    "IDH1_2": (AML, AML_MR, "Acute myeloid leukaemia, myelodysplasia-related, IDH1/2 group", "", MY),
    "TP53_Aneuploidy": (
        AML, AML_MR, "Acute myeloid leukaemia, myelodysplasia-related, TP53/aneuploidy group",
        "AML with mutated TP53", MY,
    ),
    "Chromatin_Splicosome": (
        AML, AML_MR, "Acute myeloid leukaemia, myelodysplasia-related, chromatin/spliceosome group",
        "AML with myelodysplasia-related gene mutations", MY,
    ),
    "BCL11B": (
        ALAL, "Acute leukaemia of ambiguous lineage with BCL11B activation",
        "Acute leukaemia of ambiguous lineage, BCL11B-activated", "", AMB,
    ),
    "DNMT3A/IDH": (TALL, TALL_NOS, "T-lymphoblastic leukaemia/lymphoma, DNMT3A/IDH group", "T-ALL, NOS", TL),
    "HOXA9": (TALL, TALL_NOS, "T-lymphoblastic leukaemia/lymphoma, HOXA group", "T-ALL, HOXA-dysregulated (provisional)", TL),
    "TLX3": (TALL, TALL_NOS, "T-lymphoblastic leukaemia/lymphoma, TLX3 group", "T-ALL, TLX3-altered (provisional)", TL),
    "TLX1": (TALL, TALL_NOS, "T-lymphoblastic leukaemia/lymphoma, TLX1 group", "T-ALL, TLX1-altered (provisional)", TL),
    "TAL1": (TALL, TALL_NOS, "T-lymphoblastic leukaemia/lymphoma, TAL1 group", "T-ALL, TAL1/TAL2-altered (provisional)", TL),
    "KMT2A-r B-ALL": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with KMT2A rearrangement",
        "B-lymphoblastic leukaemia/lymphoma with KMT2A rearrangement",
        "B-ALL with t(v;11q23.3)/KMT2A rearranged", BL,
    ),
    "DUX4-r": (BALL, BALL_OTHER, "B-lymphoblastic leukaemia/lymphoma with DUX4 rearrangement", "B-ALL, DUX4-rearranged", BL),
    "TCF3::PBX1": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with TCF3::PBX1 fusion",
        "B-lymphoblastic leukaemia/lymphoma with TCF3::PBX1 fusion",
        "B-ALL with t(1;19)(q23.3;p13.3)/TCF3::PBX1", BL,
    ),
    "iAMP21": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with iAMP21",
        "B-lymphoblastic leukaemia/lymphoma with iAMP21", "B-ALL with iAMP21", BL,
    ),
    "HeH": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with high hyperdiploidy",
        "B-lymphoblastic leukaemia/lymphoma with high hyperdiploidy", "B-ALL, hyperdiploid", BL,
    ),
    "ETV6::RUNX1": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with ETV6::RUNX1 fusion",
        "B-lymphoblastic leukaemia/lymphoma with ETV6::RUNX1 fusion or ETV6::RUNX1-like features",
        "B-ALL with t(12;21)(p13.2;q22.1)/ETV6::RUNX1 or B-ALL, ETV6::RUNX1-like", BL,
    ),
    "Ph/Ph-like": (
        BALL, "B-lymphoblastic leukaemia/lymphoma with BCR::ABL1 fusion or BCR::ABL1-like features",
        "B-lymphoblastic leukaemia/lymphoma with BCR::ABL1 fusion or BCR::ABL1-like features",
        "B-ALL with t(9;22)(q34.1;q11.2)/BCR::ABL1 or B-ALL, BCR::ABL1-like", BL,
    ),
    "CRLF2-r/Ph-like": (
        BALL, BALL_LIKE, "B-lymphoblastic leukaemia/lymphoma with BCR::ABL1-like features, CRLF2 rearrangement",
        "B-ALL, BCR::ABL1-like, JAK-STAT activated", BL,
    ),
    "Pax5 Grp A": (
        BALL, BALL_OTHER, "B-lymphoblastic leukaemia/lymphoma, PAX5 group A (PAX5alt or PAX5 P80R)",
        "B-ALL with PAX5alt or B-ALL with PAX5 p.P80R", BL,
    ),
    "Pax5 Grp B": (
        BALL, BALL_OTHER, "B-lymphoblastic leukaemia/lymphoma, PAX5 group B (PAX5alt)", "B-ALL with PAX5alt", BL,
    ),
    "ZNF384-r": (BALL, BALL_OTHER, "B-lymphoblastic leukaemia/lymphoma with ZNF384 rearrangement", "B-ALL, ZNF384-rearranged", BL),
    "BM controls": (LCTRL, "Normal bone marrow", "Normal bone marrow (control class)", "", CT),
    "PB controls": (LCTRL, "Normal peripheral blood", "Normal peripheral blood (control class)", "", CT),
    "T-Cells": (LCTRL, "Normal T cells", "Normal T cells (control class)", "", CT),
    "B-Cells": (LCTRL, "Normal B cells", "Normal B cells (control class)", "", CT),
}

SOURCE = {
    "sturgeon": "ROBIN v0.5 general.zip decoding.json (Sturgeon general model)",
    "nanodx": "ROBIN v0.5 Capper_et_al_NN_v2.pkl LabelEncoder (NanoDX, Capper et al. v11b4)",
    "pannanodx": "ROBIN v0.5 pancan_devel_v5i_NN_v2.pkl LabelEncoder (PanNanoDX pancan_devel_v5i)",
    "random_forest": "hv_rapidCNS2_mod capper_top_100k_betas_binarised.Rdata Dx levels",
    "marlin": "ROBIN marlin_v1.class_annotations.xlsx class_name_current (MARLIN v1)",
}


def key(label: str) -> str:
    """Spelling-independent key of a Heidelberg class: letters and digits, upper case."""
    return re.sub(r"[^0-9A-Za-z]", "", label).upper()


# Sturgeon names are "<group> - <class> - <subclass>"; these do not reduce to the NanoDX name.
STURGEON_OVERRIDES = {
    "Embryonal - MB G3G4 - G3": "MB, G3",
    "Embryonal - MB G3G4 - G4": "MB, G4",
    "Sella - PITUI SCO GCT - SCO GCT": "PITUI",
    "Other glioma - LGG PA - PA MID": "LGG, PA MID",
    "Other glioma - LGG PA - PA PF": "LGG, PA PF",
    "Other glioma - LGG PA - PA/GG ST": "LGG, PA/GG ST",
    "Other glioma - LGG SEGA - SEGA": "LGG, SEGA",
    "Other glioma - LGG MYB - MYB": "LGG, MYB",
    "Mesenchymal - CHORDM - CHORDM": "CHORDM",
    "Nerve - SCHW - SCHW MEL": "SCHW, MEL",
}


def heidelberg_name(raw: str, classifier: str, by_key: dict[str, str]) -> str:
    """The NanoDX spelling of a raw Sturgeon, NanoDX, PanNanoDX or random forest label."""
    if classifier == "sturgeon":
        if raw in STURGEON_OVERRIDES:
            return STURGEON_OVERRIDES[raw]
        _, cls, sub = raw.split(" - ")
        candidates = [cls] if cls == sub else [f"{cls} {sub}", cls]
        # "PITAD STH" + "STH DNS A" is "PITAD STH DNS A": drop the words the two share.
        cls_words, sub_words = cls.split(), sub.split()
        for k in range(min(len(cls_words), len(sub_words)), 0, -1):
            if cls_words[-k:] == sub_words[:k]:
                candidates.insert(0, " ".join(cls_words[:-k] + sub_words))
                break
        for candidate in candidates:
            if key(candidate) in by_key:
                return by_key[key(candidate)]
        raise SystemExit(f"sturgeon: no Heidelberg class for {raw!r}")
    if key(raw) not in by_key:
        raise SystemExit(f"{classifier}: no Heidelberg class for {raw!r}")
    return by_key[key(raw)]


def main() -> int:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_OUT
    dictionary = json.loads((CLASSES / "heidelberg_dictionary.json").read_text(encoding="utf-8"))
    table = {**CNS, **PAN}
    by_key = {key(name): name for name in table}
    assert len(by_key) == len(table), "two Heidelberg classes share a key"

    rows: list[dict[str, str]] = []
    for classifier in ("sturgeon", "nanodx", "pannanodx", "random_forest"):
        raws = json.loads((CLASSES / f"{classifier}.json").read_text(encoding="utf-8"))
        seen: dict[str, str] = {}
        for raw in raws:
            name = heidelberg_name(raw, classifier, by_key)
            if name in seen:
                raise SystemExit(f"{classifier}: {raw!r} and {seen[name]!r} both map to {name!r}")
            seen[name] = raw
            family, cns5_type, display = table[name]
            entry = dictionary[name]
            rows.append(
                {
                    "classifier": classifier,
                    "raw_label": raw,
                    "cns5_family": family,
                    "cns5_type": cns5_type,
                    "display_name": display,
                    "icc_term": "",
                    "lineage": "",
                    "methylation_class": entry["methylation_class"],
                    "methylation_class_family": entry["mcf"],
                    "source": SOURCE[classifier],
                }
            )

    marlin = json.loads((CLASSES / "marlin.json").read_text(encoding="utf-8"))
    if {c["class_name_current"] for c in marlin} != set(MARLIN):
        raise SystemExit("marlin: the table does not match the 42 MARLIN classes")
    for c in marlin:
        family, who_type, display, icc, lineage = MARLIN[c["class_name_current"]]
        rows.append(
            {
                "classifier": "marlin",
                "raw_label": c["class_name_current"],
                "cns5_family": family,
                "cns5_type": who_type,
                "display_name": display,
                "icc_term": icc,
                "lineage": lineage,
                "methylation_class": c["class_name_old"],
                "methylation_class_family": f"{c['group']} ({c['lineage']})",
                "source": SOURCE["marlin"],
            }
        )

    for row in rows:
        for column in ("raw_label", "cns5_family", "cns5_type", "display_name"):
            if not row[column]:
                raise SystemExit(f"{row['classifier']} {row['raw_label']!r}: empty {column}")

    with out.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=COLUMNS, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    counts = {c: sum(r["classifier"] == c for r in rows) for c in SOURCE}
    print(f"wrote {len(rows)} labels to {out}: {counts}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
