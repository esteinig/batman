// SPDX-License-Identifier: AGPL-3.0-or-later
//! The report model (`batman.report/1`): everything a template prints, already formatted.
//!
//! [`build`] is the only way to make one, and its only inputs are the frozen snapshot, the
//! proposal decided from it, the configuration files and earlier snapshots of the same run.
//! Templates lay the model out; they compute nothing.

pub mod charts;
pub mod headline;
pub mod molecular;
pub mod sections;
pub mod status;

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::audit::review::Reviewed;
use crate::decide::integrate::IntegratedState;
use crate::decide::{ClassifierDecision, ProposedResult};
use crate::error::{Error, Result};
use crate::ingest::fsutil::sha256_hex;
use crate::model::ClassifierId;
use crate::model::jurisdiction::{DateStyle, Paper, format_civil_date, format_date_time};
use crate::model::lab::{Fonts, Lab, Staff};
use crate::model::labels::LabelMap;
use crate::model::profile::Profile;
use crate::model::provenance::InputFile;
use crate::model::request::Request;
use crate::model::rules::{Loaded, Rules};
use crate::model::snapshot::{ClassifierStatus, Snapshot, T0Source};
use crate::report::charts::{Chart, Stage, TimeAxis, thousands};
use crate::report::headline::Headline;
use crate::report::molecular::{AgreementRow, EarlierReport, IntegratedBlock, MolecularBlock};
use crate::report::sections::Section;
use crate::report::status::{ReportKind, ReportStatus};
use crate::snapshot::timepoint::Timepoint;

/// Schema identifier of the report model.
pub const SCHEMA: &str = "batman.report/1";

/// The report model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportModel {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// Report record.
    pub report: ReportInfo,
    /// Page and type settings.
    pub style: Style,
    /// Issuing laboratory.
    pub lab: LabBlock,
    /// Patient banner.
    pub patient: PatientBlock,
    /// Specimen banner.
    pub specimen: SpecimenBlock,
    /// Requester.
    pub requester: RequesterBlock,
    /// Clinical details from the request.
    pub clinical_details: String,
    /// The assay, from the profile of the rules.
    pub assay: Assay,
    /// Headline call box.
    pub headline: Headline,
    /// Time point and data cut-off line.
    pub timing: Timing,
    /// One row per classifier, in report order.
    pub classifiers: Vec<ClassifierRow>,
    /// Charts.
    pub charts: Charts,
    /// Earlier time points of the same run and this one.
    pub ladder: Vec<LadderStep>,
    /// Section registry.
    pub sections: Vec<Section>,
    /// Final report: the layered integrated diagnosis.
    pub integrated: Option<IntegratedBlock>,
    /// Final report: MGMT, copy number, fusions and coverage (section 4).
    pub molecular: Option<MolecularBlock>,
    /// Final report: agreement with each issued provisional or interim report of the specimen.
    pub agreement: Vec<AgreementRow>,
    /// Final report: statement above the agreement table.
    pub agreement_note: String,
    /// Final report: one line on page 1 summarising the agreement.
    pub agreement_line: String,
    /// Sequencing run facts.
    pub run: RunBlock,
    /// Decision values in force.
    pub method: Method,
    /// Signature slots.
    pub signatures: Vec<SignatureSlot>,
    /// Report comment from the review, or `None (draft)` / `None`.
    pub comment: String,
    /// Statement on page 1 that this version replaces an earlier one, with the reason.
    pub amendment: Option<String>,
    /// Every issued version of this report, oldest first (empty for a draft).
    pub versions: Vec<VersionRow>,
    /// Provenance appendix.
    pub provenance: Provenance,
    /// Notes for the reviewer of a draft (unapproved rules, fallback fonts, decision warnings).
    pub notes: Vec<String>,
}

/// The report record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportInfo {
    /// Report ID; for a draft, `<prefix>-DRAFT-<8 hex digits>`.
    pub id: String,
    /// Version text, `draft` for a draft.
    pub version: String,
    /// Kind.
    pub kind: ReportKind,
    /// Kind badge text.
    pub kind_label: String,
    /// Status.
    pub status: ReportStatus,
    /// Status badge text.
    pub status_label: String,
    /// Badge, e.g. `DRAFT · PROVISIONAL INTRAOPERATIVE`.
    pub badge: String,
    /// Watermark on every page.
    pub watermark: Option<String>,
    /// Title.
    pub title: String,
    /// Issue line of the footer.
    pub issued: String,
    /// Statement under the headline box.
    pub caution: String,
}

/// Page and type settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Style {
    /// Typst paper name.
    pub paper: String,
    /// ISO 639 language.
    pub lang: String,
    /// ISO 3166 region, if any.
    pub region: Option<String>,
    /// Font families with their fallbacks, most preferred first.
    pub fonts: FontChoice,
}

/// Font families with fallbacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FontChoice {
    /// Body text.
    pub text: Vec<String>,
    /// Headings.
    pub heading: Vec<String>,
    /// Identifiers and tables.
    pub mono: Vec<String>,
}

/// Laboratory block of the header and footer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LabBlock {
    /// Name.
    pub name: String,
    /// Address.
    pub address: String,
    /// Phone.
    pub phone: String,
    /// e.g. `NATA accreditation 0000`.
    pub accreditation: String,
    /// The laboratory's regulatory statement, printed in every footer.
    pub statement: String,
    /// Path of the logo inside the rendering world, if any.
    pub logo: Option<String>,
    /// Alternative text of the logo.
    pub logo_alt: String,
}

/// Patient banner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PatientBlock {
    /// `FAMILY, Given`.
    pub name: String,
    /// Label of the identifier (`MRN`, `NHS number`, ...).
    pub id_label: String,
    /// The identifier.
    pub id: String,
    /// Date of birth.
    pub dob: String,
    /// Sex, one letter.
    pub sex: String,
}

/// Specimen banner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecimenBlock {
    /// Laboratory specimen number.
    pub id: String,
    /// ROBIN sample ID (checked against the snapshot).
    pub robin_sample_id: String,
    /// Type.
    pub kind: String,
    /// Site.
    pub site: String,
    /// Collection time, or `not recorded`.
    pub collected: String,
    /// Receipt time, or `not recorded`.
    pub received: String,
    /// Blast percentage, e.g. `12 %`, when the profile uses it (`not recorded` if missing).
    pub blast_pct: Option<String>,
    /// Caution printed on page 1 when the blast percentage is below the rules' minimum or not
    /// recorded.
    pub blast_caution: Option<String>,
}

/// Requester.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequesterBlock {
    /// Name.
    pub name: String,
    /// Location.
    pub location: String,
    /// Contact.
    pub contact: String,
}

/// The assay, from the profile of the rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Assay {
    /// Assay ID of the profile, e.g. `cns-methylation`.
    pub id: &'static str,
    /// The profile.
    pub profile: Profile,
    /// Short name of the classification, e.g. `CNS5` or `WHO-HAEM5`.
    pub classification: &'static str,
    /// Full name of the classification, for the glossary.
    pub classification_name: &'static str,
    /// Whether labels carry a lineage and an ICC term (leukaemia).
    pub lineage: bool,
    /// Whether one classifier counts towards the call.
    pub single_evidence: bool,
    /// Title.
    pub title: &'static str,
    /// Intended use.
    pub intended_use: &'static str,
    /// Method summary.
    pub method: String,
    /// Known limitations.
    pub limitations: Vec<&'static str>,
}

/// Time point and cut-off (plan §3.2 rule 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Timing {
    /// e.g. `T0 + 2 h 00 min`.
    pub timepoint: String,
    /// e.g. `14:32 AEDT 03-Nov-2026`.
    pub cutoff: String,
    /// Sequencing start, local.
    pub t0: String,
    /// Where T0 came from.
    pub t0_source: String,
    /// Combined line, e.g. `T0 + 2 h 00 min · data to 03-Nov-2026 14:32 AEDT`.
    pub line: String,
}

/// One classifier row (page 1 and section 3).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClassifierRow {
    /// Classifier name.
    pub name: String,
    /// Result availability, e.g. `result` or `no result at the cut-off`.
    pub status: String,
    /// Display name of the top class, or `—`.
    pub call: String,
    /// CNS5 family of the top class, or the reason it has none.
    pub family: String,
    /// Raw ROBIN label of the top class (always shown beside the family).
    pub raw_label: String,
    /// Score on the 0–100 scale, one decimal.
    pub score: String,
    /// Tier.
    pub tier: String,
    /// CpG sites, or `n/a`.
    pub cpgs: String,
    /// Data gate result.
    pub gate: String,
    /// Stability, e.g. `✔ 6 updates · 25 min`.
    pub stable: String,
    /// Whether the classifier contributed to the integrated result.
    pub contributes: bool,
    /// Whether the profile counts the classifier towards the call; `false` for a classifier
    /// shown for information only (MARLIN on a CNS report).
    pub counted: bool,
    /// ICC term of the top class, when the label map has one.
    pub icc_term: String,
    /// Lineage of the top class, when the label map has one.
    pub lineage: String,
    /// Scores of the latest update summed by lineage, when the label map has lineages for
    /// the classifier.
    pub lineages: Option<LineageChart>,
    /// Whose labels the raw label is: `ROBIN` or `MARLIN`.
    pub label_source: &'static str,
    /// First time point at which it was reportable.
    pub first_reportable: String,
    /// Latest update time, local.
    pub updated: String,
    /// Top five classes of the latest update.
    pub top5: Vec<TopClass>,
    /// Detail chart.
    pub trend: Chart,
}

/// The latest scores of a classifier summed by lineage (leukaemia).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LineageChart {
    /// Text alternative of the chart.
    pub alt: String,
    /// One bar per lineage, largest first.
    pub bars: Vec<LineageBar>,
}

/// The summed score of one lineage.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LineageBar {
    /// Lineage, e.g. `Myeloid`, or `Not in label map`.
    pub lineage: String,
    /// Summed score, 0–100.
    pub pct: f64,
    /// Bar length, 0–1.
    pub value: f64,
    /// Score text.
    pub score: String,
    /// Number of classes summed.
    pub classes: usize,
}

/// One of the top classes of a classifier.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TopClass {
    /// Raw label.
    pub raw_label: String,
    /// Display name and family, or `not in label map`.
    pub mapped: String,
    /// Score, 0–100.
    pub pct: f64,
    /// Score text.
    pub score: String,
}

/// Charts on page 2 and in section 3.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Charts {
    /// Top-class score of every classifier.
    pub overview: Chart,
    /// CpG sites over time.
    pub depth: Chart,
}

/// One step of the time-point ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LadderStep {
    /// e.g. `T0 + 1 h 00 min`.
    pub timepoint: String,
    /// Short state, e.g. `No call (insufficient data)` or the class.
    pub result: String,
    /// Integrated state.
    pub state: IntegratedState,
    /// Snapshot ID.
    pub snapshot_id: String,
    /// Whether this is the report's own time point.
    pub current: bool,
}

/// Sequencing run facts available at this time point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunBlock {
    /// ROBIN sample ID.
    pub sample_id: String,
    /// Panel.
    pub panel: String,
    /// Sequencing start(s), local.
    pub starts: Vec<String>,
    /// Classifier updates at the cut-off, e.g. `Sturgeon 12`.
    pub updates: Vec<String>,
    /// Sequencing quality from ROBIN's coverage files, when available at the cut-off.
    pub qc: Vec<[String; 2]>,
}

/// Decision values in force (the method section).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Method {
    /// Rules version.
    pub rules_version: String,
    /// Approval line.
    pub approval: String,
    /// Automated tiering on or off.
    pub auto_tier: String,
    /// Integration rule text.
    pub integration: String,
    /// One row per classifier.
    pub thresholds: Vec<ThresholdRow>,
}

/// Decision values of one classifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThresholdRow {
    /// Classifier.
    pub name: String,
    /// High tier at or above.
    pub high: String,
    /// Medium tier at or above.
    pub medium: String,
    /// Minimum CpG sites.
    pub min_cpgs: String,
    /// Stability rule.
    pub stability: String,
}

/// One issued version in the amendment history (plan §9.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionRow {
    /// `v1`.
    pub version: String,
    /// `Issued`, `Amended`, plus `superseded` or `this report`.
    pub status: String,
    /// Authorisation time, local.
    pub issued: String,
    /// Authoriser.
    pub by: String,
    /// `Original report` or the reason for the amendment.
    pub reason: String,
}

/// How a report is released.
#[derive(Debug, Clone)]
pub enum Release {
    /// A draft for review, never released.
    Draft,
    /// An authorised report.
    Issued(Issue),
}

/// An authorised report version.
#[derive(Debug, Clone)]
pub struct Issue {
    /// Report ID from the store, e.g. `BAT-2026-00412`.
    pub id: String,
    /// Version, from 1.
    pub version: u32,
    /// [`ReportStatus::Issued`] for version 1, [`ReportStatus::Amended`] after.
    pub status: ReportStatus,
    /// The authoriser's roster entry.
    pub authorised_by: Staff,
    /// Authorisation time; also the PDF date.
    pub authorised_at: Timestamp,
    /// Earlier versions, oldest first.
    pub earlier: Vec<EarlierVersion>,
    /// Reason for this amendment.
    pub reason: Option<String>,
}

/// An earlier issued version, from its manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierVersion {
    /// Version.
    pub version: u32,
    /// Status it was issued with.
    pub status: ReportStatus,
    /// Authorisation time.
    pub at: Timestamp,
    /// Authoriser, as printed.
    pub by: String,
    /// Reason for its amendment, if it was one.
    pub reason: Option<String>,
}

/// A signature slot (plan §8.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignatureSlot {
    /// `Reported by`, `Authorised by`, `Verbal communication`.
    pub role: String,
    /// What is printed in the slot.
    pub text: String,
}

/// Provenance appendix (plan §4.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Provenance {
    /// `name value` rows of the batman group.
    pub batman: Vec<[String; 2]>,
    /// Configuration files.
    pub config: Vec<FileRow>,
    /// Panel check.
    pub panel: Vec<[String; 2]>,
    /// Snapshot.
    pub snapshot: Vec<[String; 2]>,
    /// ROBIN inputs.
    pub inputs: Vec<FileRow>,
    /// Fonts embedded in the PDF.
    pub fonts: Vec<FileRow>,
}

/// A file with its hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileRow {
    /// What it is.
    pub role: String,
    /// Path.
    pub path: String,
    /// Size in bytes.
    pub size: String,
    /// SHA-256.
    pub sha256: String,
}

impl FileRow {
    /// A row for `file`.
    #[must_use]
    pub fn new(role: impl Into<String>, file: &InputFile) -> Self {
        Self {
            role: role.into(),
            path: file.path.clone(),
            size: thousands(file.size),
            sha256: file.sha256.clone(),
        }
    }
}

/// Facts about the rendering environment that the model records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    /// SHA-256 of the embedded template set.
    pub template_sha256: String,
    /// Fonts available to the renderer.
    pub fonts: Vec<FileRow>,
    /// Font families with fallbacks.
    pub font_choice: FontChoice,
    /// Notes about the environment (e.g. fallback fonts).
    pub notes: Vec<String>,
    /// Path of the logo inside the rendering world, if any.
    pub logo: Option<String>,
}

/// Inputs of [`build`].
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// The frozen snapshot.
    pub snapshot: &'a Snapshot,
    /// The snapshot file as read.
    pub snapshot_file: &'a InputFile,
    /// The proposal decided from it.
    pub proposal: &'a ProposedResult,
    /// Rules.
    pub rules: &'a Loaded<Rules>,
    /// Label map.
    pub labels: &'a Loaded<LabelMap>,
    /// Request.
    pub request: &'a Loaded<Request>,
    /// Laboratory.
    pub lab: &'a Loaded<Lab>,
    /// Earlier snapshots of the same run with their proposals.
    pub history: &'a [(Snapshot, ProposedResult)],
    /// Report kind.
    pub kind: ReportKind,
    /// Rendering environment.
    pub environment: &'a Environment,
    /// The pathologist's review, if any.
    pub review: Option<&'a Reviewed>,
    /// Draft or issued.
    pub release: &'a Release,
    /// Issued provisional and interim reports of the specimen, from the store (final reports).
    pub earlier_reports: &'a [EarlierReport],
    /// Why the store could not be read for them, if it could not.
    pub earlier_note: Option<&'a str>,
}

/// Builds the report model.
///
/// # Errors
///
/// [`Error::SampleMismatch`] if the request is for another sample, [`Error::Config`] if the
/// laboratory's time zone is unknown or an earlier snapshot is not from the same run or not
/// earlier.
///
/// Implements: SRS-RPT-002, SRS-RPT-004, SRS-RPT-005, SRS-RND-003, SRS-RPT-010, SRS-RPT-011
#[expect(
    clippy::too_many_lines,
    reason = "one struct literal that lists every part of the model in order"
)]
pub fn build(inputs: &Inputs<'_>) -> Result<ReportModel> {
    let Inputs {
        snapshot,
        proposal,
        request,
        lab,
        kind,
        ..
    } = *inputs;
    let req = &request.value;
    req.check_sample(snapshot)?;
    let assay_profile = inputs.rules.value.profile;
    check_profile(inputs)?;
    let lab_v = &lab.value;
    let tz = lab_v
        .zone()
        .map_err(|e| Error::config(&lab.source.path, e))?;
    let style = lab_v.date_style();
    let when = |t: Timestamp| format_date_time(t, &tz, style);
    let profile = lab_v.jurisdiction.profile();
    let (id, version, status, issued) = match inputs.release {
        Release::Draft => (
            draft_id(&lab_v.report_id_prefix, snapshot, req, kind),
            "draft".to_owned(),
            ReportStatus::Draft,
            "Not issued (draft for review)".to_owned(),
        ),
        Release::Issued(i) => (
            i.id.clone(),
            format!("v{}", i.version),
            i.status,
            format!("Issued {}", when(i.authorised_at)),
        ),
    };
    let mut ladder = ladder(inputs)?;
    if let Some(r) = inputs.review
        && r.reason.is_some()
        && let Some(step) = ladder.iter_mut().find(|s| s.current)
    {
        step.result = format!(
            "{}; reported as {} on review",
            step.result,
            r.reported.label().to_lowercase()
        );
    }
    let stages = stages(inputs)?;
    let minutes: Vec<u32> = stages.iter().map(|s| s.timepoint.minutes()).collect();
    let axis = TimeAxis::new(&minutes);
    let min_gate = assay_profile
        .counted()
        .iter()
        .filter_map(|id| inputs.rules.value.for_classifier(*id))
        .map(|c| c.min_probes)
        .min()
        .unwrap_or(0);
    let timing = Timing {
        timepoint: snapshot.timepoint.label(),
        cutoff: when(snapshot.cutoff),
        t0: when(snapshot.t0),
        t0_source: match snapshot.t0_source {
            T0Source::MasterCsv => "earliest run_time in master.csv".into(),
            T0Source::CommandLine => "set on the command line (--t0)".into(),
        },
        line: format!(
            "{} · data to {}",
            snapshot.timepoint.label(),
            when(snapshot.cutoff)
        ),
    };
    let mut notes = inputs.environment.notes.clone();
    if !proposal.rules_approved && matches!(inputs.release, Release::Draft) {
        notes.push(format!(
            "Rules {} are not approved: this draft must not be issued.",
            proposal.rules_version
        ));
    }
    notes.extend(proposal.warnings.iter().cloned());
    if kind == ReportKind::Final && matches!(inputs.release, Release::Draft) {
        match &proposal.molecular {
            None => notes.push(
                "No MGMT, copy number, fusion or coverage results in the snapshot: a final report cannot be issued.".into(),
            ),
            Some(m) => notes.extend(
                m.problems
                    .iter()
                    .map(|p| format!("Final report cannot be issued: {p}.")),
            ),
        }
        if let Some(m) = &snapshot.molecular {
            notes.extend(m.excluded.iter().map(|e| format!("Not used: {e}.")));
        }
    }
    let headline = match inputs.review {
        None => headline::headline(proposal, min_gate),
        Some(r) => headline::headline(proposal, min_gate).reviewed(r),
    };
    let final_ = kind == ReportKind::Final;
    let agreement = if final_ {
        molecular::agreement(&headline, inputs.earlier_reports)
    } else {
        Vec::new()
    };
    let agreement_note = match (final_, inputs.earlier_note, agreement.is_empty()) {
        (false, _, _) => String::new(),
        (true, Some(why), _) => format!("Earlier reports could not be read: {why}."),
        (true, None, true) => {
            "No provisional or interim report of this specimen has been issued.".into()
        }
        (true, None, false) => {
            "Agreement of this final result with each issued provisional and interim report of the specimen (plan §3.2 rule 6), compared at the CNS5 family and type."
                .into()
        }
    };
    let differing = agreement.iter().filter(|a| a.differs).count();
    let history = sections::number(assay_profile, kind, "history");
    let agreement_line = match (final_, agreement.len(), differing) {
        (false, _, _) => String::new(),
        (true, 0, _) => agreement_note.clone(),
        (true, n, 0) => format!(
            "Consistent with {} issued earlier report{} of this specimen (section {history}).",
            if n == 1 {
                "the".to_owned()
            } else {
                format!("all {n}")
            },
            if n == 1 { "" } else { "s" }
        ),
        (true, n, d) => format!(
            "DIFFERS from {d} of {n} issued earlier report{} of this specimen (section {history}).",
            if n == 1 { "" } else { "s" }
        ),
    };
    let molecular_block = match (final_, &proposal.molecular, &snapshot.molecular) {
        (true, Some(d), Some(m)) => Some(molecular::block(d, m, inputs.review, &when)),
        _ => None,
    };
    Ok(ReportModel {
        schema: SCHEMA,
        report: ReportInfo {
            id,
            version,
            kind,
            kind_label: kind.label_in(assay_profile).to_uppercase(),
            status,
            status_label: status.label().to_uppercase(),
            badge: status.badge_with(&kind.label_in(assay_profile).to_uppercase()),
            watermark: status.watermark(kind).map(str::to_owned),
            title: assay_profile.title().into(),
            issued,
            caution: caution(assay_profile, kind),
        },
        style: page_style(lab_v, inputs.environment),
        lab: lab_block(lab_v, inputs.environment),
        patient: PatientBlock {
            name: req.display_name(),
            id_label: profile.patient_id_label.into(),
            id: req.patient.mrn.trim().into(),
            dob: format_civil_date(req.patient.date_of_birth, style),
            sex: req.patient.sex.short().into(),
        },
        specimen: SpecimenBlock {
            id: req.specimen.id.trim().into(),
            robin_sample_id: req.specimen.robin_sample_id.trim().into(),
            kind: req.specimen.kind.clone(),
            site: req.specimen.site.clone(),
            collected: req
                .specimen
                .collected
                .map_or_else(|| "not recorded".into(), when),
            received: req
                .specimen
                .received
                .map_or_else(|| "not recorded".into(), when),
            blast_pct: assay_profile.has_lineage().then(|| {
                req.specimen
                    .blast_pct
                    .map_or_else(|| "not recorded".into(), |b| format!("{b} %"))
            }),
            blast_caution: blast_caution(inputs),
        },
        requester: RequesterBlock {
            name: req.requester.name.clone(),
            location: req.requester.location.clone(),
            contact: req.requester.contact.clone(),
        },
        clinical_details: req.clinical_details.clone(),
        assay: Assay {
            id: assay_profile.assay_id(),
            profile: assay_profile,
            classification: assay_profile.classification(),
            classification_name: assay_profile.classification_name(),
            lineage: assay_profile.has_lineage(),
            single_evidence: assay_profile.single_evidence(),
            title: assay_profile.title(),
            intended_use: assay_profile.intended_use(),
            method: if final_ {
                format!(
                    "{} {}",
                    assay_profile.method(),
                    sections::method_final(sections::number(assay_profile, kind, "molecular"))
                )
            } else {
                assay_profile.method().to_owned()
            },
            limitations: if final_ {
                assay_profile
                    .limitations()
                    .iter()
                    .chain(&sections::LIMITATIONS_FINAL)
                    .copied()
                    .collect()
            } else {
                assay_profile.limitations().to_vec()
            },
        },
        headline,
        timing,
        classifiers: classifier_rows(inputs, &stages, &axis, &tz, style),
        charts: Charts {
            overview: match inputs.review {
                Some(r) => {
                    charts::overview(snapshot, &stages, &axis, assay_profile.counted()).reviewed(r)
                }
                None => charts::overview(snapshot, &stages, &axis, assay_profile.counted()),
            },
            depth: charts::data_depth(snapshot, &stages, &axis, &inputs.rules.value),
        },
        ladder,
        sections: sections::sections(assay_profile, kind),
        integrated: final_.then(|| {
            molecular::integrated(
                inputs.review,
                sections::number(assay_profile, kind, "molecular"),
            )
        }),
        molecular: molecular_block,
        agreement,
        agreement_note,
        agreement_line,
        run: RunBlock {
            sample_id: snapshot.sample_id.clone(),
            panel: snapshot.panel.analysis_panel.clone(),
            starts: snapshot.run.run_starts.iter().map(|t| when(*t)).collect(),
            updates: inputs
                .rules
                .value
                .classifier_ids()
                .into_iter()
                .filter_map(|id| {
                    snapshot
                        .classifiers
                        .get(&id)
                        .map(|c| format!("{} {}", id.display_name(), c.n_updates))
                })
                .collect(),
            qc: run_qc(proposal),
        },
        method: method(inputs.rules, proposal),
        signatures: signatures(inputs, &when),
        comment: match (inputs.review, inputs.release) {
            (Some(r), _) if !r.review.value.comment.trim().is_empty() => {
                r.review.value.comment.trim().to_owned()
            }
            (_, Release::Draft) => "None (draft)".into(),
            _ => "None".into(),
        },
        amendment: match inputs.release {
            Release::Issued(Issue {
                version,
                reason: Some(reason),
                ..
            }) => Some(format!(
                "AMENDED REPORT: this version (v{version}) replaces v{}. Reason: {reason}",
                version - 1
            )),
            _ => None,
        },
        versions: versions(inputs.release, &when),
        provenance: provenance(inputs),
        notes,
    })
}

/// Sequencing quality rows for page 1, from the coverage files at the cut-off.
fn run_qc(proposal: &ProposedResult) -> Vec<[String; 2]> {
    let Some(c) = proposal
        .molecular
        .as_ref()
        .and_then(|m| m.coverage.as_ref())
    else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let Some(r) = c.reads {
        rows.push(["Reads mapped".to_owned(), thousands(r)]);
    }
    if let Some(g) = c.genome_depth {
        rows.push(["Mean genome depth".to_owned(), format!("{g:.2}×")]);
    }
    rows.push([
        "Mean panel target depth".to_owned(),
        format!("{:.1}× over {} targets", c.mean_depth, c.targets),
    ]);
    rows.push([
        format!("Targets below {:.1}×", c.min_depth),
        c.low.len().to_string(),
    ]);
    let higher = c
        .outliers
        .iter()
        .filter(|o| o.direction == crate::decide::molecular::Direction::Higher)
        .count();
    rows.push([
        "Coverage outside expected range".to_owned(),
        format!(
            "{higher} target{} higher, {} lower",
            if higher == 1 { "" } else { "s" },
            c.outliers.len() - higher
        ),
    ]);
    rows
}

/// The signature slots: reporter and authoriser with role and registration (decision D4), and
/// every verbal communication.
///
/// Implements: SRS-AUD-005
fn signatures(inputs: &Inputs<'_>, when: &impl Fn(Timestamp) -> String) -> Vec<SignatureSlot> {
    let reported = match inputs.review {
        Some(r) => r.reporter.signature(),
        None => "Not yet reported: draft for review".into(),
    };
    let authorised = match inputs.release {
        Release::Draft => "Not authorised: a draft is never released outside the laboratory".into(),
        Release::Issued(i) => format!(
            "{} · {} · electronic authorisation recorded with the report's SHA-256",
            i.authorised_by.signature(),
            when(i.authorised_at)
        ),
    };
    let verbal = match inputs.review {
        Some(r) if !r.verbal.is_empty() => r
            .verbal
            .iter()
            .map(|(v, giver)| {
                let note = if v.note.trim().is_empty() {
                    String::new()
                } else {
                    format!(": {}", v.note.trim())
                };
                format!(
                    "{} by {} to {}, {}{note}",
                    when(v.at),
                    giver.name,
                    v.given_to.trim(),
                    if v.read_back {
                        "read back"
                    } else {
                        "NOT read back"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => "None recorded".into(),
    };
    vec![
        SignatureSlot {
            role: "Reported by".into(),
            text: reported,
        },
        SignatureSlot {
            role: "Authorised by".into(),
            text: authorised,
        },
        SignatureSlot {
            role: "Verbal communication".into(),
            text: verbal,
        },
    ]
}

/// The amendment history: earlier versions and this one.
///
/// Implements: SRS-AUD-005
fn versions(release: &Release, when: &impl Fn(Timestamp) -> String) -> Vec<VersionRow> {
    let Release::Issued(issue) = release else {
        return Vec::new();
    };
    let reason = |r: &Option<String>| r.clone().unwrap_or_else(|| "Original report".into());
    let mut rows: Vec<VersionRow> = issue
        .earlier
        .iter()
        .map(|e| VersionRow {
            version: format!("v{}", e.version),
            status: format!("{}, superseded", e.status.label()),
            issued: when(e.at),
            by: e.by.clone(),
            reason: reason(&e.reason),
        })
        .collect();
    rows.push(VersionRow {
        version: format!("v{}", issue.version),
        status: format!("{}, this report", issue.status.label()),
        issued: when(issue.authorised_at),
        by: issue.authorised_by.signature(),
        reason: reason(&issue.reason),
    });
    rows
}

/// `<prefix>-DRAFT-<8 hex>` from the snapshot, specimen and kind, so re-rendering the same draft
/// gives the same ID.
fn draft_id(prefix: &str, snapshot: &Snapshot, request: &Request, kind: ReportKind) -> String {
    let key = format!(
        "{}\n{}\n{:?}",
        snapshot.snapshot_id,
        request.specimen.id.trim(),
        kind
    );
    let hash = sha256_hex(key.as_bytes());
    format!("{prefix}-DRAFT-{}", hash[..8].to_ascii_uppercase())
}

/// Page style of the laboratory's reports.
pub(crate) fn page_style(lab: &Lab, environment: &Environment) -> Style {
    let (lang, region) = split_language(lab.jurisdiction.profile().language);
    Style {
        paper: match lab.paper() {
            Paper::A4 => "a4".into(),
            Paper::Letter => "us-letter".into(),
        },
        lang,
        region,
        fonts: environment.font_choice.clone(),
    }
}

/// The laboratory block of the page header.
pub(crate) fn lab_block(lab: &Lab, environment: &Environment) -> LabBlock {
    LabBlock {
        name: lab.name.clone(),
        address: lab.address.clone(),
        phone: lab.phone.clone(),
        accreditation: accreditation(lab),
        statement: lab.regulatory.statement.clone(),
        logo: environment.logo.clone(),
        logo_alt: format!("Logo of {}", lab.name),
    }
}

fn split_language(tag: &str) -> (String, Option<String>) {
    let mut parts = tag.split('-');
    let lang = parts.next().unwrap_or("en").to_owned();
    (lang, parts.next().map(str::to_owned))
}

fn accreditation(lab: &Lab) -> String {
    let body = lab.accreditation_body();
    match (lab.accreditation.number.trim(), lab.identifiers.clia.trim()) {
        ("", "") => String::new(),
        ("", clia) => format!("CLIA {clia}"),
        (number, "") => format!("{body} accreditation {number}"),
        (number, clia) => format!("{body} accreditation {number} · CLIA {clia}"),
    }
}

/// The time points of the timelines: the laboratory's report and replay time points up to the
/// report's own, the earlier snapshots given, and the report's own time point. Each earlier
/// stage is the report's snapshot rewound to that time point and decided again with the same
/// rules and labels, so the timeline shows what each time point would have reported.
///
/// Implements: SRS-RPT-006
fn stages(inputs: &Inputs<'_>) -> Result<Vec<Stage>> {
    let current = inputs.snapshot;
    let tp = &inputs.rules.value.timepoints;
    let now = current.timepoint.minutes();
    let mut minutes: Vec<u32> = tp
        .provisional
        .iter()
        .chain(&tp.interim)
        .chain(std::iter::once(&tp.final_))
        .chain(&tp.replay)
        .filter_map(|t| t.parse::<Timepoint>().ok())
        .map(Timepoint::minutes)
        .chain(inputs.history.iter().map(|(s, _)| s.timepoint.minutes()))
        .filter(|m| *m > 0 && *m < now)
        .collect();
    minutes.sort_unstable();
    minutes.dedup();
    let mut stages = Vec::with_capacity(minutes.len() + 1);
    for m in minutes {
        let timepoint = Timepoint::from_minutes(m).map_err(|e| Error::Render { message: e })?;
        let snapshot = crate::snapshot::asof::rewind_snapshot(current, timepoint);
        let proposal = crate::decide::decide(&snapshot, inputs.rules, inputs.labels)?;
        stages.push(Stage {
            timepoint,
            snapshot,
            proposal,
            current: false,
        });
    }
    stages.push(Stage {
        timepoint: current.timepoint,
        snapshot: current.clone(),
        proposal: inputs.proposal.clone(),
        current: true,
    });
    Ok(stages)
}

fn classifier_rows(
    inputs: &Inputs<'_>,
    stages: &[Stage],
    axis: &TimeAxis,
    tz: &TimeZone,
    style: DateStyle,
) -> Vec<ClassifierRow> {
    let snapshot = inputs.snapshot;
    let labels = &inputs.labels.value;
    let r = &inputs.rules.value;
    r.classifier_ids()
        .iter()
        .filter_map(|id| {
            let snap = snapshot.classifiers.get(id)?;
            let decision = inputs.proposal.classifiers.get(id)?;
            let rules = inputs.rules.value.for_classifier(*id)?;
            let mapped = |raw: &str| {
                labels.get(*id, raw).map_or_else(
                    || format!("{raw} (not in label map)"),
                    |l| l.display_name.clone(),
                )
            };
            let mut top: Vec<(&String, &f64)> = snap.scores_pct.iter().collect();
            top.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
            let top5 = top
                .into_iter()
                .take(5)
                .map(|(raw, pct)| TopClass {
                    raw_label: raw.clone(),
                    mapped: labels.get(*id, raw).map_or_else(
                        || "not in label map".into(),
                        |l| format!("{} ({})", l.display_name, l.cns5_family),
                    ),
                    pct: *pct,
                    score: format!("{pct:.1}"),
                })
                .collect();
            Some(ClassifierRow {
                name: id.display_name().into(),
                status: match snap.status {
                    ClassifierStatus::Ok => "result available".into(),
                    ClassifierStatus::NoResult => "no result at the cut-off".into(),
                    ClassifierStatus::Missing => "score file missing".into(),
                },
                call: decision.label.as_ref().map_or_else(
                    || {
                        decision
                            .top_class
                            .as_deref()
                            .map_or_else(|| "—".into(), mapped)
                    },
                    |l| l.display_name.clone(),
                ),
                family: family_text(decision),
                raw_label: decision.top_class.clone().unwrap_or_else(|| "—".into()),
                score: decision
                    .top_pct
                    .map_or_else(|| "—".into(), |p| format!("{p:.1}")),
                tier: decision
                    .tier
                    .map_or_else(|| "—".into(), |t| capitalise(&t.to_string())),
                cpgs: decision
                    .gate
                    .number_probes
                    .map_or_else(|| "n/a".into(), thousands),
                gate: if decision.gate.passed {
                    "passed".into()
                } else {
                    format!(
                        "not passed (minimum {})",
                        thousands(decision.gate.min_probes)
                    )
                },
                stable: stability_text(decision, snap.stable_s),
                contributes: decision.contributes,
                counted: r.counts(*id),
                icc_term: label_field(decision, |l| &l.icc_term),
                lineage: label_field(decision, |l| &l.lineage),
                lineages: lineages(*id, &snap.scores_pct, labels),
                label_source: if *id == ClassifierId::Marlin {
                    "MARLIN"
                } else {
                    "ROBIN"
                },
                first_reportable: decision
                    .first_reportable
                    .map_or_else(|| "not yet".into(), |t| elapsed(snapshot.t0, t)),
                updated: snap
                    .result_time
                    .map_or_else(|| "—".into(), |t| format_date_time(t, tz, style)),
                top5,
                trend: charts::classifier_timeline(
                    *id,
                    snapshot,
                    stages,
                    axis,
                    (rules.tier_high, rules.tier_medium),
                    |raw| mapped(raw),
                ),
            })
        })
        .collect()
}

/// Scores of `scores_pct` summed by the lineage of each class in the label map, largest first;
/// empty when no class of the classifier has a lineage.
///
/// Implements: SRS-RPT-013
fn lineages(
    id: ClassifierId,
    scores_pct: &BTreeMap<String, f64>,
    labels: &LabelMap,
) -> Option<LineageChart> {
    let mut sums: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    let mut any = false;
    for (raw, pct) in scores_pct {
        let lineage = match labels.get(id, raw) {
            Some(l) if !l.lineage.is_empty() => {
                any = true;
                l.lineage.clone()
            }
            Some(_) => "No lineage".into(),
            None => "Not in label map".into(),
        };
        let e = sums.entry(lineage).or_default();
        e.0 += pct;
        e.1 += 1;
    }
    if !any {
        return None;
    }
    let mut bars: Vec<LineageBar> = sums
        .into_iter()
        .map(|(lineage, (pct, classes))| LineageBar {
            lineage,
            pct,
            value: (pct / 100.0).clamp(0.0, 1.0),
            score: format!("{pct:.1}"),
            classes,
        })
        .collect();
    bars.sort_by(|a, b| {
        b.pct
            .total_cmp(&a.pct)
            .then_with(|| a.lineage.cmp(&b.lineage))
    });
    Some(LineageChart {
        alt: format!(
            "Bar chart of the latest {} scores (0 to 100) summed by lineage: {}.",
            id.display_name(),
            bars.iter()
                .map(|b| format!("{} {}", b.lineage, b.score))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        bars,
    })
}

/// The comparison level of the integration rule, e.g. `CNS5 family`.
fn level(r: &Rules) -> String {
    format!(
        "{} {}",
        r.profile.classification(),
        match r.integrate.level {
            crate::model::rules::CompareLevel::Family => "family",
            crate::model::rules::CompareLevel::Type => "type",
        }
    )
}

/// The statement under the headline box.
fn caution(profile: Profile, kind: ReportKind) -> String {
    if profile.has_final_report() {
        return kind.caution().into();
    }
    let what = match kind {
        ReportKind::Interim => "Interim",
        ReportKind::Provisional | ReportKind::Final => "Provisional",
    };
    format!(
        "{what} result. Must be interpreted together with morphology, immunophenotype, cytogenetics and molecular genetics."
    )
}

/// Refuses a report the profile does not have (a final report of the leukaemia profile) and a
/// specimen kind the profile does not accept.
///
/// Implements: SRS-RPT-014
fn check_profile(inputs: &Inputs<'_>) -> Result<()> {
    let profile = inputs.rules.value.profile;
    if inputs.kind == ReportKind::Final && !profile.has_final_report() {
        return Err(Error::config(
            &inputs.rules.source.path,
            format!("the {profile} profile has no final report"),
        ));
    }
    if let Some(kinds) = profile.specimen_kinds() {
        let kind = inputs.request.value.specimen.kind.trim().to_lowercase();
        if !kinds.iter().any(|k| kind.starts_with(k)) {
            return Err(Error::config(
                &inputs.request.source.path,
                format!(
                    "specimen kind {:?} is not accepted by the {profile} profile (accepted: {})",
                    inputs.request.value.specimen.kind,
                    kinds.join(", ")
                ),
            ));
        }
    }
    Ok(())
}

/// The blast-percentage caution of a lineage profile.
///
/// Implements: SRS-RPT-014
fn blast_caution(inputs: &Inputs<'_>) -> Option<String> {
    let min = inputs.rules.value.specimen.as_ref()?.min_blast_pct;
    match inputs.request.value.specimen.blast_pct {
        None => Some(format!(
            "Blast percentage not recorded in the request: a specimen with fewer than {min} % blasts can give a class resembling normal blood or a wrong class."
        )),
        Some(b) if b < min => Some(format!(
            "LOW BLAST PERCENTAGE ({b} %, below {min} %): the class may reflect normal blood cells rather than the leukaemia. Interpret with caution."
        )),
        Some(_) => None,
    }
}

/// A field of the decision's label, or empty.
fn label_field(
    decision: &ClassifierDecision,
    field: impl Fn(&crate::model::labels::Label) -> &String,
) -> String {
    decision
        .label
        .as_ref()
        .map(field)
        .cloned()
        .unwrap_or_default()
}

fn family_text(decision: &ClassifierDecision) -> String {
    match (&decision.label, &decision.top_class) {
        (Some(l), _) => l.cns5_family.clone(),
        (None, Some(_)) => "not in label map".into(),
        (None, None) => "—".into(),
    }
}

fn stability_text(decision: &ClassifierDecision, stable_s: Option<i64>) -> String {
    if decision.top_class.is_none() {
        return "—".into();
    }
    let minutes = stable_s.map_or(0, |s| s / 60);
    format!(
        "{} {} update{} · {} min",
        if decision.stable { "✔" } else { "✘" },
        decision.stable_updates,
        if decision.stable_updates == 1 {
            ""
        } else {
            "s"
        },
        minutes
    )
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// `T0 + 1 h 12 min`.
fn elapsed(t0: Timestamp, t: Timestamp) -> String {
    let m = t.duration_since(t0).as_secs().max(0) / 60;
    format!("T0 + {} h {:02} min", m / 60, m % 60)
}

/// The time-point ladder: earlier snapshots of the same run, then this one.
///
/// Implements: SRS-RPT-007
fn ladder(inputs: &Inputs<'_>) -> Result<Vec<LadderStep>> {
    let current = inputs.snapshot;
    let mut steps: Vec<(u32, LadderStep)> = Vec::new();
    for (snap, proposal) in inputs.history {
        if snap.sample_id != current.sample_id || snap.t0 != current.t0 {
            return Err(Error::config(
                &inputs.snapshot_file.path,
                format!(
                    "earlier snapshot {} is not from the same run (sample or T0 differs)",
                    snap.snapshot_id
                ),
            ));
        }
        if snap.timepoint.minutes() >= current.timepoint.minutes() {
            return Err(Error::config(
                &inputs.snapshot_file.path,
                format!(
                    "earlier snapshot {} ({}) is not before this report's time point",
                    snap.snapshot_id,
                    snap.timepoint.label()
                ),
            ));
        }
        if steps.iter().any(|(m, _)| *m == snap.timepoint.minutes()) {
            return Err(Error::config(
                &inputs.snapshot_file.path,
                format!("two earlier snapshots at {}", snap.timepoint.label()),
            ));
        }
        steps.push((snap.timepoint.minutes(), step(snap, proposal, false)));
    }
    steps.sort_by_key(|(m, _)| *m);
    steps.push((
        current.timepoint.minutes(),
        step(current, inputs.proposal, true),
    ));
    Ok(steps.into_iter().map(|(_, s)| s).collect())
}

fn step(snapshot: &Snapshot, proposal: &ProposedResult, current: bool) -> LadderStep {
    let i = &proposal.integrated;
    let class = i
        .cns5_type
        .clone()
        .or_else(|| i.family.clone())
        .unwrap_or_default();
    LadderStep {
        timepoint: snapshot.timepoint.label(),
        result: match i.state {
            IntegratedState::Concordant if proposal.profile.single_evidence() => {
                format!("{class} (high confidence)")
            }
            IntegratedState::Concordant => format!("{class} (concordant)"),
            IntegratedState::SingleClassifier if !i.candidates.is_empty() => {
                format!("{class} (majority call)")
            }
            IntegratedState::SingleClassifier => format!("{class} (single classifier)"),
            IntegratedState::Discordant => "Discordant (no class)".into(),
            IntegratedState::Indeterminate => "No call (indeterminate)".into(),
            IntegratedState::InsufficientData => "No call (insufficient data)".into(),
        },
        state: i.state,
        snapshot_id: snapshot.snapshot_id.clone(),
        current,
    }
}

fn method(rules: &Loaded<Rules>, proposal: &ProposedResult) -> Method {
    let r = &rules.value;
    Method {
        rules_version: r.version.clone(),
        approval: if proposal.rules_approved {
            format!("approved by {}", r.approved_by)
        } else {
            "NOT APPROVED (draft rules)".into()
        },
        auto_tier: if r.auto_tier {
            "on: batman proposes the tier, the reviewer accepts or overrides it".into()
        } else {
            "off: the reviewer sets every tier".into()
        },
        integration: if r.profile.single_evidence() {
            format!(
                "Single-classifier assay: high confidence when {} is high and stable in one class, compared at the {} level; otherwise no call.",
                r.profile.counted().first().map_or("", |c| c.display_name()),
                level(r)
            )
        } else {
            format!(
                "Concordant when at least {} contributing classifiers are high and stable in one class and none in another, compared at the {} level.",
                r.integrate.concordant_min_high,
                level(r)
            )
        },
        thresholds: r
            .classifier_ids()
            .into_iter()
            .filter_map(|id| {
                r.for_classifier(id).map(|c| ThresholdRow {
                    name: if r.counts(id) {
                        id.display_name().into()
                    } else {
                        format!("{} (information only)", id.display_name())
                    },
                    high: format!("{:.0}", c.tier_high),
                    medium: format!("{:.0}", c.tier_medium),
                    min_cpgs: thousands(c.min_probes),
                    stability: format!(
                        "{} updates, {} min",
                        c.min_stable_updates, c.min_stable_minutes
                    ),
                })
            })
            .collect(),
    }
}

/// Implements: SRS-RPT-008
fn provenance(inputs: &Inputs<'_>) -> Provenance {
    let s = inputs.snapshot;
    let row = |a: &str, b: String| [a.to_owned(), b];
    Provenance {
        batman: vec![
            row("batman version", env!("CARGO_PKG_VERSION").into()),
            row(
                "git commit",
                option_env!("BATMAN_GIT_COMMIT")
                    .unwrap_or("not recorded in this build")
                    .into(),
            ),
            row(
                "build profile",
                if cfg!(debug_assertions) {
                    "debug".into()
                } else {
                    "release".into()
                },
            ),
            row(
                "template set SHA-256",
                inputs.environment.template_sha256.clone(),
            ),
            row("rules version", inputs.rules.value.version.clone()),
            row(
                "snapshot taken by batman",
                s.provenance.versions.batman.clone(),
            ),
        ],
        config: vec![
            FileRow::new("rules.toml", &inputs.rules.source),
            FileRow::new("labels.csv", &inputs.labels.source),
            FileRow::new("lab.toml", &inputs.lab.source),
            FileRow::new("request.json", &inputs.request.source),
            FileRow::new("rules at snapshot", &s.provenance.rules),
        ]
        .into_iter()
        .chain(
            inputs
                .review
                .map(|r| FileRow::new("review.toml", &r.review.source)),
        )
        .collect(),
        panel: vec![
            row(
                "analysis_panel (master.csv)",
                s.panel.analysis_panel.clone(),
            ),
            row("expected_panel (rules)", s.panel.expected_panel.clone()),
            row("panel BED", s.panel.bed.path.clone()),
            row("panel BED SHA-256", s.panel.bed.sha256.clone()),
            row(
                "BED verified",
                if s.panel
                    .bed
                    .sha256
                    .eq_ignore_ascii_case(&s.panel.expected_bed_sha256)
                {
                    "✔ matches rules".into()
                } else {
                    "✘ differs from rules".into()
                },
            ),
        ],
        snapshot: vec![
            row("snapshot ID", s.snapshot_id.clone()),
            row("schema", s.schema.clone()),
            row(
                "time point",
                format!("{} ({})", s.timepoint.label(), s.timepoint.iso8601()),
            ),
            row("cut-off (UTC)", s.cutoff.to_string()),
            row("T0 (UTC)", s.t0.to_string()),
            row("created (UTC)", s.created_at.to_string()),
            row("snapshot file", inputs.snapshot_file.path.clone()),
            row("snapshot file SHA-256", inputs.snapshot_file.sha256.clone()),
            row(
                "earlier snapshots",
                if inputs.history.is_empty() {
                    "none".into()
                } else {
                    inputs
                        .history
                        .iter()
                        .map(|(h, _)| h.snapshot_id.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            ),
        ],
        inputs: s
            .provenance
            .inputs
            .iter()
            .map(|f| FileRow::new("ROBIN", f))
            .collect(),
        fonts: inputs.environment.fonts.clone(),
    }
}

/// The model as JSON, as written with `--model` and served to the templates.
///
/// # Errors
///
/// If serialisation fails (it does not for a built model).
pub fn to_json(model: &ReportModel) -> Result<Vec<u8>> {
    let mut json = serde_json::to_vec_pretty(model).map_err(|e| Error::Render {
        message: format!("cannot serialise the report model: {e}"),
    })?;
    json.push(b'\n');
    Ok(json)
}

/// Font families with fallbacks for `fonts`, given which families are available.
#[must_use]
pub fn font_choice(fonts: &Fonts) -> FontChoice {
    FontChoice {
        text: vec![fonts.text.clone(), FALLBACK_TEXT.into()],
        heading: vec![fonts.heading.clone(), FALLBACK_TEXT.into()],
        mono: vec![fonts.mono.clone(), FALLBACK_MONO.into()],
    }
}

/// Embedded fallback for text and headings.
pub const FALLBACK_TEXT: &str = "Libertinus Serif";
/// Embedded fallback for identifiers and tables.
pub const FALLBACK_MONO: &str = "DejaVu Sans Mono";
