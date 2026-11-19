// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rendering: the report model is typeset by the embedded Typst templates in a closed world
//! ([`world::ReportWorld`]) and exported as PDF/A-2a with PDF/UA-1.
//!
//! The same model, fonts and templates always give the same bytes: the document date is the
//! data cut-off, the PDF identifier is derived from the report ID, and no clock, system font or
//! host file is read.

pub mod fonts;
pub mod world;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use typst::diag::{Severity, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Smart};
use typst::layout::Frame;
use typst::layout::FrameItem;
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards};

use crate::error::{Error, Result};
use crate::ingest::fsutil::{read_stable, sha256_hex};
use crate::model::lab::Lab;
use crate::model::rules::Loaded;
use crate::render::fonts::FontStore;
use crate::render::world::ReportWorld;
use crate::report::{Environment, FileRow, ReportModel, to_json};

/// The embedded template set: virtual path and source.
pub const TEMPLATES: [(&str, &str); 6] = [
    ("/report.typ", include_str!("../../templates/report.typ")),
    (
        "/lib/frame.typ",
        include_str!("../../templates/lib/frame.typ"),
    ),
    (
        "/lib/callbox.typ",
        include_str!("../../templates/lib/callbox.typ"),
    ),
    (
        "/lib/charts.typ",
        include_str!("../../templates/lib/charts.typ"),
    ),
    (
        "/lib/tables.typ",
        include_str!("../../templates/lib/tables.typ"),
    ),
    (
        "/lib/sections.typ",
        include_str!("../../templates/lib/sections.typ"),
    ),
];

/// The validation report template, served at this path beside [`TEMPLATES`].
pub const VALIDATION_TEMPLATE: (&str, &str) = (
    "/validation.typ",
    include_str!("../../templates/validation.typ"),
);

fn hash_templates<'a>(set: impl Iterator<Item = &'a (&'a str, &'a str)>) -> String {
    let mut all = Vec::new();
    for (path, text) in set {
        all.extend_from_slice(format!("{path}\n{}\n", text.len()).as_bytes());
        all.extend_from_slice(text.as_bytes());
    }
    sha256_hex(&all)
}

/// SHA-256 over the template set (path, length and content of each file, in order).
#[must_use]
pub fn template_sha256() -> String {
    hash_templates(TEMPLATES.iter())
}

/// SHA-256 over the validation report's template set: [`TEMPLATES`], then
/// [`VALIDATION_TEMPLATE`].
#[must_use]
pub fn validation_template_sha256() -> String {
    hash_templates(
        TEMPLATES
            .iter()
            .chain(std::iter::once(&VALIDATION_TEMPLATE)),
    )
}

/// The laboratory's fonts and logo, resolved and hashed.
#[derive(Debug, Clone)]
pub struct Assets {
    /// Loaded fonts.
    pub fonts: FontStore,
    /// Logo: virtual path and bytes.
    pub logo: Option<(String, Vec<u8>)>,
    /// What the report model records about them.
    pub environment: Environment,
}

/// Resolves `path` relative to the directory of `lab.toml`.
fn beside(lab: &Loaded<Lab>, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        Path::new(&lab.source.path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(path)
    }
}

/// Loads the laboratory's fonts (`[report] fonts_dir`) and logo (`[report] logo`).
///
/// # Errors
///
/// If the font directory or the logo cannot be read, a font file is invalid, the logo is not
/// PNG, JPEG or SVG, or a required glyph is in no font.
///
/// Implements: SRS-RND-001
pub fn assets(lab: &Loaded<Lab>) -> Result<Assets> {
    let style = &lab.value.report;
    let dir = style.fonts_dir.as_deref().map(|d| beside(lab, d));
    let fonts = fonts::load(dir.as_deref(), &lab.value.fonts())?;
    let mut records: Vec<FileRow> = fonts.records.clone();
    let logo = match &style.logo {
        None => None,
        Some(path) => {
            let path = beside(lab, path);
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "svg") {
                return Err(Error::config(
                    &lab.source.path,
                    "[report] logo must be a PNG, JPEG or SVG file",
                ));
            }
            let (bytes, file) = read_stable(&path)?;
            records.push(FileRow::new("logo", &file));
            Some((format!("/assets/logo.{ext}"), bytes))
        }
    };
    let environment = Environment {
        template_sha256: template_sha256(),
        fonts: records,
        font_choice: fonts.choice.clone(),
        notes: fonts.notes.clone(),
        logo: logo.as_ref().map(|(p, _)| p.clone()),
    };
    Ok(Assets {
        fonts,
        logo,
        environment,
    })
}

/// A rendered report.
#[derive(Debug, Clone)]
pub struct Rendered {
    /// The PDF.
    pub pdf: Vec<u8>,
    /// The report model as served to the templates.
    pub model_json: Vec<u8>,
    /// SHA-256 of `model_json`, printed in the provenance appendix.
    pub model_sha256: String,
    /// Text of each page, in reading order of the layout (for checks and tests).
    pub pages: Vec<String>,
}

/// Typesets `model` and exports PDF/A-2a with PDF/UA-1.
///
/// `date` is the document date (the data cut-off for a draft).
///
/// # Errors
///
/// [`Error::Render`] with the compiler's messages if the templates fail, report a warning, or
/// the PDF does not meet the standards.
///
/// Implements: SRS-RND-001, SRS-RND-002
pub fn render(model: &ReportModel, assets: &Assets, date: jiff::Timestamp) -> Result<Rendered> {
    let model_json = to_json(model)?;
    let ident = format!("{}/{}", model.report.id, model.report.version);
    render_json(model_json, &ident, assets, date)
}

/// Typesets a report model given as JSON (e.g. a stored `model.json`) and exports PDF/A-2a with
/// PDF/UA-1; `ident` is the PDF identifier.
///
/// # Errors
///
/// As [`render`].
///
/// Implements: SRS-RND-001, SRS-RND-002
pub fn render_json(
    model_json: Vec<u8>,
    ident: &str,
    assets: &Assets,
    date: jiff::Timestamp,
) -> Result<Rendered> {
    compile(
        world::MAIN,
        model_json,
        &assets.environment.template_sha256,
        ident,
        assets,
        date,
    )
}

/// Typesets a validation report model and exports PDF/A-2a with PDF/UA-1, dated `date`.
///
/// # Errors
///
/// As [`render`].
///
/// Implements: SRS-VAL-005, SRS-RND-002
pub fn render_validation(
    model: &crate::validate::report::ValidationModel,
    assets: &Assets,
    date: jiff::Timestamp,
) -> Result<Rendered> {
    let model_json = serde_json::to_vec_pretty(model).map_err(|e| Error::Render {
        message: format!("cannot serialise the validation model: {e}"),
    })?;
    compile(
        VALIDATION_TEMPLATE.0,
        model_json,
        &validation_template_sha256(),
        &model.id,
        assets,
        date,
    )
}

fn compile(
    main: &str,
    model_json: Vec<u8>,
    template_sha256: &str,
    ident: &str,
    assets: &Assets,
    date: jiff::Timestamp,
) -> Result<Rendered> {
    let model_sha256 = sha256_hex(&model_json);
    let meta = serde_json::json!({
        "model_sha256": model_sha256,
        "template_sha256": template_sha256,
    });
    let validation = (main == VALIDATION_TEMPLATE.0).then_some(&VALIDATION_TEMPLATE);
    let mut files: BTreeMap<String, Bytes> = TEMPLATES
        .iter()
        .chain(validation)
        .map(|(p, t)| ((*p).to_owned(), Bytes::from_string(*t)))
        .collect();
    files.insert("/data/report.json".into(), Bytes::new(model_json.clone()));
    files.insert(
        "/data/meta.json".into(),
        Bytes::new(meta.to_string().into_bytes()),
    );
    if let Some((path, bytes)) = &assets.logo {
        files.insert(path.clone(), Bytes::new(bytes.clone()));
    }
    let utc = date.to_zoned(jiff::tz::TimeZone::UTC);
    let datetime = datetime(&utc)?;
    let world = ReportWorld::new(files, assets.fonts.fonts.clone(), datetime).with_main(main);
    let warned = typst::compile::<PagedDocument>(&world);
    let document = warned
        .output
        .map_err(|errors| render_error(&world, &errors))?;
    if !warned.warnings.is_empty() {
        return Err(render_error(&world, &warned.warnings));
    }
    let standards =
        PdfStandards::new(&[PdfStandard::A_2a, PdfStandard::Ua_1]).map_err(|e| Error::Render {
            message: e.message().to_string(),
        })?;
    let options = PdfOptions {
        ident: Smart::Custom(ident.to_owned()),
        creator: Smart::Custom(Some(format!("batman {}", env!("CARGO_PKG_VERSION")))),
        timestamp: Some(typst_pdf::Timestamp::new_utc(datetime)),
        page_ranges: None,
        standards,
        tagged: true,
        pretty: false,
    };
    let pdf = typst_pdf::pdf(&document, &options).map_err(|e| render_error(&world, &e))?;
    let pages = document
        .pages()
        .iter()
        .map(|p| {
            let mut text = String::new();
            collect_text(&p.frame, &mut text);
            text
        })
        .collect();
    Ok(Rendered {
        pdf,
        model_json,
        model_sha256,
        pages,
    })
}

fn datetime(t: &jiff::Zoned) -> Result<Datetime> {
    let narrow = |v: i8| u8::try_from(v).unwrap_or(0);
    Datetime::from_ymd_hms(
        i32::from(t.year()),
        narrow(t.month()),
        narrow(t.day()),
        narrow(t.hour()),
        narrow(t.minute()),
        narrow(t.second()),
    )
    .ok_or_else(|| Error::Render {
        message: format!("date {t} cannot be represented in the PDF"),
    })
}

pub(crate) fn collect_text(frame: &Frame, out: &mut String) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => collect_text(&group.frame, out),
            FrameItem::Text(text) => {
                out.push_str(&text.text);
                out.push(' ');
            }
            _ => {}
        }
    }
}

fn render_error(world: &ReportWorld, diagnostics: &[SourceDiagnostic]) -> Error {
    let message = diagnostics
        .iter()
        .map(|d| {
            let place = d
                .span
                .id()
                .map(|id| id.get().vpath().get_with_slash().to_owned())
                .unwrap_or_default();
            let _ = world;
            let level = match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            let hints: Vec<String> = d.hints.iter().map(|h| h.v.to_string()).collect();
            if hints.is_empty() {
                format!("{level} in {place}: {}", d.message)
            } else {
                format!(
                    "{level} in {place}: {} (hint: {})",
                    d.message,
                    hints.join("; ")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    Error::Render { message }
}

/// Inputs of [`draft`].
#[derive(Debug, Clone, Copy)]
pub struct DraftRequest<'a> {
    /// Snapshot file.
    pub snapshot: &'a Path,
    /// `request.json`.
    pub request: &'a Path,
    /// `lab.toml`.
    pub lab: &'a Path,
    /// `rules.toml`.
    pub rules: &'a Path,
    /// `labels.csv`.
    pub labels: &'a Path,
    /// Earlier snapshots of the same run.
    pub history: &'a [PathBuf],
    /// Report kind.
    pub kind: crate::report::status::ReportKind,
    /// `review.toml`, for a reviewed draft.
    pub review: Option<&'a Path>,
    /// Current time: the latest a verbal communication in the review may be.
    pub now: jiff::Timestamp,
}

/// A rendered draft and its model.
#[derive(Debug, Clone)]
pub struct Draft {
    /// The report model.
    pub model: ReportModel,
    /// The rendered PDF.
    pub rendered: Rendered,
}

/// Every input of a report, loaded and decided.
#[derive(Debug, Clone)]
pub struct Prepared {
    /// Rules.
    pub rules: Loaded<crate::model::rules::Rules>,
    /// Label map.
    pub labels: Loaded<crate::model::labels::LabelMap>,
    /// Laboratory.
    pub lab: Loaded<Lab>,
    /// Request.
    pub request: Loaded<crate::model::request::Request>,
    /// The snapshot file as read, with its bytes.
    pub snapshot_bytes: Vec<u8>,
    /// The snapshot file record.
    pub snapshot_file: crate::model::provenance::InputFile,
    /// The snapshot.
    pub snapshot: crate::model::snapshot::Snapshot,
    /// The proposal.
    pub proposal: crate::decide::ProposedResult,
    /// Earlier snapshots with their proposals, and their file bytes and records.
    pub history: Vec<(
        crate::model::snapshot::Snapshot,
        crate::decide::ProposedResult,
    )>,
    /// Bytes and records of the earlier snapshot files.
    pub history_files: Vec<(Vec<u8>, crate::model::provenance::InputFile)>,
    /// The checked review.
    pub review: Option<crate::audit::review::Reviewed>,
    /// Fonts and logo.
    pub assets: Assets,
    /// Report kind.
    pub kind: crate::report::status::ReportKind,
    /// Issued provisional and interim reports of the specimen (final reports).
    pub earlier_reports: Vec<crate::report::molecular::EarlierReport>,
    /// Why they could not be read, if they could not.
    pub earlier_note: Option<String>,
}

/// Loads every input, decides the snapshot (with the panel check), checks the request is for
/// the snapshot's sample, checks the review, and loads the fonts and logo.
///
/// # Errors
///
/// Any error of loading or deciding; a sample mismatch, panel mismatch or a person not on the
/// roster refuses (exit code 4).
///
/// Implements: SRS-RND-003, SRS-REQ-002
pub fn prepare(req: &DraftRequest<'_>) -> Result<Prepared> {
    use crate::model::labels::LabelMap;
    use crate::model::request::Request;
    use crate::model::rules::Rules;

    let rules = Rules::load(req.rules)?;
    let labels = LabelMap::load(req.labels)?;
    let lab = Lab::load(req.lab)?;
    let request = Request::load(req.request)?;
    let (snapshot_bytes, snapshot_file) = read_stable(req.snapshot)?;
    let snapshot = crate::snapshot::freeze::read(req.snapshot)?;
    // Refuse before anything else is built from the request (RCM-002).
    request.value.check_sample(&snapshot)?;
    let proposal = crate::decide::decide(&snapshot, &rules, &labels)?;
    let mut history = Vec::new();
    let mut history_files = Vec::new();
    for path in req.history {
        history_files.push(read_stable(path)?);
        let earlier = crate::snapshot::freeze::read(path)?;
        let decided = crate::decide::decide(&earlier, &rules, &labels)?;
        history.push((earlier, decided));
    }
    let (earlier_reports, earlier_note) = if req.kind == crate::report::status::ReportKind::Final {
        final_history(
            &lab,
            &request.value,
            &snapshot,
            req,
            &rules,
            &labels,
            &mut history,
            &mut history_files,
        )
    } else {
        (Vec::new(), None)
    };
    let review = match req.review {
        None => None,
        Some(path) => {
            let loaded = crate::model::review::Review::load(path)?;
            Some(crate::audit::review::check(
                &loaded, &lab.value, &proposal, req.now,
            )?)
        }
    };
    let assets = assets(&lab)?;
    Ok(Prepared {
        rules,
        labels,
        lab,
        request,
        snapshot_bytes,
        snapshot_file,
        snapshot,
        proposal,
        history,
        history_files,
        review,
        assets,
        kind: req.kind,
        earlier_reports,
        earlier_note,
    })
}

/// For a final report: the issued provisional and interim reports of the specimen from the
/// store, for the agreement table, and (when no `--history` is given) their stored snapshots
/// as the earlier time points of the ladder (decision D13). Returns the reports and, if the
/// store could not be read, why.
///
/// Implements: SRS-AUD-008
#[expect(
    clippy::too_many_arguments,
    reason = "fills the history of prepare in place"
)]
fn final_history(
    lab: &Loaded<Lab>,
    request: &crate::model::request::Request,
    snapshot: &crate::model::snapshot::Snapshot,
    req: &DraftRequest<'_>,
    rules: &Loaded<crate::model::rules::Rules>,
    labels: &Loaded<crate::model::labels::LabelMap>,
    history: &mut Vec<(
        crate::model::snapshot::Snapshot,
        crate::decide::ProposedResult,
    )>,
    history_files: &mut Vec<(Vec<u8>, crate::model::provenance::InputFile)>,
) -> (Vec<crate::report::molecular::EarlierReport>, Option<String>) {
    let store = match crate::audit::lifecycle::lab_store(lab) {
        Ok(Some(store)) => store,
        Ok(None) => {
            return (
                Vec::new(),
                Some("no report store is configured ([store] in lab.toml)".into()),
            );
        }
        Err(e) => return (Vec::new(), Some(e.to_string())),
    };
    let list = match crate::audit::lifecycle::earlier_issued(&store, &request.specimen.id) {
        Ok(list) => list,
        Err(e) => return (Vec::new(), Some(e.to_string())),
    };
    if req.history.is_empty() {
        // The latest issued report at each earlier time point of the same run.
        for e in list.iter().rev() {
            let s = &e.snapshot;
            let same_run = s.sample_id == snapshot.sample_id && s.t0 == snapshot.t0;
            let earlier = s.timepoint.minutes() < snapshot.timepoint.minutes();
            let taken = history.iter().any(|(h, _)| h.timepoint == s.timepoint);
            if !(same_run && earlier) || taken {
                continue;
            }
            match crate::decide::decide(s, rules, labels) {
                Ok(decided) => {
                    history.push((s.clone(), decided));
                    history_files.push(e.file.clone());
                }
                Err(err) => {
                    return (Vec::new(), Some(format!("{}: {err}", e.report.report_id)));
                }
            }
        }
    }
    (list.into_iter().map(|e| e.report).collect(), None)
}

impl Prepared {
    /// Builds the report model for `release`.
    ///
    /// # Errors
    ///
    /// As [`crate::report::build`].
    pub fn model(&self, release: &crate::report::Release) -> Result<ReportModel> {
        crate::report::build(&crate::report::Inputs {
            snapshot: &self.snapshot,
            snapshot_file: &self.snapshot_file,
            proposal: &self.proposal,
            rules: &self.rules,
            labels: &self.labels,
            request: &self.request,
            lab: &self.lab,
            history: &self.history,
            kind: self.kind,
            environment: &self.assets.environment,
            review: self.review.as_ref(),
            release,
            earlier_reports: &self.earlier_reports,
            earlier_note: self.earlier_note.as_deref(),
        })
    }
}

/// Loads every input, builds the report model and renders it as a draft, dated at the data
/// cut-off so the same inputs give the same bytes.
///
/// # Errors
///
/// Any error of [`prepare`], building or rendering.
///
/// Implements: SRS-RND-003, SRS-REQ-002, SRS-LOG-003
pub fn draft(req: &DraftRequest<'_>) -> Result<Draft> {
    let prepared = prepare(req)?;
    let model = prepared.model(&crate::report::Release::Draft)?;
    // Logs name the sample and the report ID only, never patient data (RCM-015).
    for note in &model.notes {
        log::warn!("{}: {note}", model.report.id);
    }
    let rendered = render(&model, &prepared.assets, prepared.snapshot.cutoff)?;
    log::debug!(
        "{}: report model SHA-256 {}, {} pages",
        model.report.id,
        rendered.model_sha256,
        rendered.pages.len()
    );
    Ok(Draft { model, rendered })
}
