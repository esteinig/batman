// SPDX-License-Identifier: AGPL-3.0-or-later
//! Issuing, amending and verifying reports (plan §9.2).
//!
//! `authorise` releases version 1 of a new report and `amend` a new version of an issued one.
//! Both take the person from the operating system account and the roster (D3), refuse unless
//! every issue check passes, render the PDF dated at the authorisation time, and store it with
//! its model, snapshot, request, review and a manifest that binds the authorisation to the
//! PDF's SHA-256 (D4). `verify` recomputes every hash.

use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::audit::identity::{Permission, require};
use crate::audit::manifest::{
    Amends, Authorisation, Build, MANIFEST_SCHEMA, Manifest, Person, SUPERSEDED_SCHEMA, SourceFile,
    StoredFile, Superseded, names,
};
use crate::audit::store::{Store, Version, put, put_json};
use crate::error::{Error, Result};
use crate::ingest::fsutil::sha256_hex;
use crate::model::lab::{Lab, Staff};
use crate::model::rules::Loaded;
use crate::render::{DraftRequest, Prepared, Rendered, prepare, render, render_json};
use crate::report::molecular::EarlierReport;
use crate::report::status::{ReportKind, ReportStatus};
use crate::report::{EarlierVersion, Issue, Release, ReportModel};

/// Inputs of [`authorise`] and [`amend`].
#[derive(Debug, Clone, Copy)]
pub struct IssueRequest<'a> {
    /// The report inputs; `review` must be set.
    pub inputs: DraftRequest<'a>,
    /// Operating system account of the person issuing.
    pub account: &'a str,
}

/// An issued report version.
#[derive(Debug, Clone)]
pub struct Issued {
    /// The report model.
    pub model: ReportModel,
    /// The PDF.
    pub rendered: Rendered,
    /// The version directory in the store.
    pub dir: PathBuf,
    /// The manifest written.
    pub manifest: Manifest,
}

/// Opens the store named in `lab.toml`; `Ok(None)` if `[store]` is not set.
///
/// # Errors
///
/// As [`Store::open`].
pub fn lab_store(lab: &Loaded<Lab>) -> Result<Option<Store>> {
    let Some(config) = lab.value.store.as_ref() else {
        return Ok(None);
    };
    let root = if config.path.is_absolute() {
        config.path.clone()
    } else {
        Path::new(&lab.source.path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&config.path)
    };
    Store::open(&root, Some(&lab.value.report_id_prefix)).map(Some)
}

/// Opens the store named in `lab.toml`.
fn open_store(p: &Prepared) -> Result<Store> {
    lab_store(&p.lab)?.ok_or_else(|| {
        Error::config(
            &p.lab.source.path,
            "[store] path is not set: reports cannot be issued",
        )
    })
}

/// An issued provisional or interim report of a specimen, with its stored snapshot.
#[derive(Debug, Clone)]
pub struct EarlierIssued {
    /// What the final report compares with.
    pub report: EarlierReport,
    /// Its stored snapshot.
    pub snapshot: crate::model::snapshot::Snapshot,
    /// The stored snapshot file: bytes and record.
    pub file: (Vec<u8>, crate::model::provenance::InputFile),
}

/// The current version of every issued provisional and interim report of `specimen_id` in
/// the store, oldest time point first (decision D13: the store, not `--history`, is the
/// record of what was reported).
///
/// # Errors
///
/// [`Error::Store`] or [`Error::Integrity`] if a stored record cannot be read.
///
/// Implements: SRS-AUD-008
pub fn earlier_issued(store: &Store, specimen_id: &str) -> Result<Vec<EarlierIssued>> {
    let mut out = Vec::new();
    for id in store.report_ids()? {
        let current = store.current(&id)?;
        let Some(m) = &current.manifest else {
            continue;
        };
        if m.specimen_id != specimen_id.trim() || m.kind == ReportKind::Final {
            continue;
        }
        let model = read_stored_json(&current.dir.join(names::MODEL))?;
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        let h = &model["headline"];
        let path = current.dir.join(names::SNAPSHOT);
        let file = crate::ingest::fsutil::read_stable(&path)?;
        let snapshot = crate::snapshot::freeze::read(&path).map_err(|e| Error::Integrity {
            message: format!("{id} v{}: stored snapshot: {e}", m.version),
        })?;
        out.push(EarlierIssued {
            report: EarlierReport {
                report_id: id.clone(),
                version: m.version,
                kind: m.kind,
                timepoint: text(&model["timing"]["timepoint"]),
                issued: m.authorisation.at,
                is_call: h["is_call"].as_bool().unwrap_or(false),
                headline: text(&h["headline"]),
                family: h["family"].as_str().map(str::to_owned),
            },
            snapshot,
            file,
        });
    }
    out.sort_by_key(|e| (e.snapshot.timepoint.minutes(), e.report.issued));
    Ok(out)
}

/// The checks every issued version must pass, whatever its number (plan phase 3).
///
/// Implements: SRS-AUD-004
fn common_checks(p: &Prepared) -> Vec<String> {
    let mut problems = Vec::new();
    if p.review.is_none() {
        problems.push("no review: give the pathologist's review.toml".to_owned());
    }
    if !p.proposal.rules_approved {
        problems.push(format!(
            "rules {} are not approved (approved_by empty or a draft version)",
            p.rules.value.version
        ));
    }
    for note in &p.assets.fonts.notes {
        problems.push(format!("fonts: {note}"));
    }
    if p.snapshot.provenance.rules.sha256 != p.rules.source.sha256 {
        problems.push(
            "the snapshot was taken with other rules than the ones in force; take it again"
                .to_owned(),
        );
    }
    for w in &p.proposal.warnings {
        if !w.starts_with("snapshot was taken with rules") && !w.starts_with("auto_tier = false") {
            problems.push(format!("decision warning: {w}"));
        }
    }
    if p.kind == ReportKind::Final {
        problems.extend(final_checks(p));
    } else if p
        .review
        .as_ref()
        .is_some_and(|r| r.review.value.integrated.is_some())
    {
        problems.push("[integrated] belongs in the review of a final report".to_owned());
    }
    problems
}

/// The checks a final report must pass on top of [`common_checks`]: every molecular result
/// present and verified, the integrated diagnosis given, the copy number plot reviewed when
/// the rules require it, the earlier reports read from the store, and any disagreement with
/// them explained in the comment.
///
/// Implements: SRS-AUD-010
fn final_checks(p: &Prepared) -> Vec<String> {
    let mut problems = Vec::new();
    match &p.proposal.molecular {
        None => problems
            .push("the snapshot has no MGMT, copy number, fusion or coverage results".to_owned()),
        Some(m) => problems.extend(m.problems.iter().cloned()),
    }
    let review = p.review.as_ref().map(|r| &r.review.value);
    if let Some(r) = review {
        if r.integrated.is_none() {
            problems.push(
                "review.toml has no [integrated] diagnosis (diagnosis, histology, grade)"
                    .to_owned(),
            );
        }
        let needs_cnv_review = p
            .rules
            .value
            .cnv
            .as_ref()
            .is_some_and(|c| c.require_visual_review);
        if needs_cnv_review && !r.cnv_reviewed {
            problems.push(
                "[cnv] require_visual_review: review the copy number plot and set cnv_reviewed = true"
                    .to_owned(),
            );
        }
    }
    if let Some(why) = &p.earlier_note {
        problems.push(format!(
            "earlier reports of the specimen could not be read: {why}"
        ));
    }
    match p.model(&Release::Draft) {
        Ok(model) => {
            let comment = review.map_or("", |r| r.comment.trim());
            for row in model.agreement.iter().filter(|a| a.differs) {
                if comment.is_empty() {
                    problems.push(format!(
                        "the final result differs from {} ({}); explain it in the review comment",
                        row.report, row.timepoint
                    ));
                }
            }
        }
        Err(e) => problems.push(format!("cannot build the report: {e}")),
    }
    problems
}

/// The permission an issue of `p` needs.
fn permission(p: &Prepared) -> Permission {
    if p.kind == ReportKind::Final {
        Permission::AuthoriseFinal
    } else {
        Permission::Authorise
    }
}

fn refuse_if_any(problems: Vec<String>) -> Result<()> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::IssueRefused { problems })
    }
}

/// Year of `t` in the laboratory's time zone.
fn local_year(p: &Prepared, t: Timestamp) -> Result<i16> {
    let tz = p
        .lab
        .value
        .zone()
        .map_err(|e| Error::config(&p.lab.source.path, e))?;
    Ok(t.to_zoned(tz).year())
}

/// Authorises a new report: the person running it must be on the roster with `authorise`
/// (and `authorise_final` for a final report),
/// every issue check must pass, and no report of the same snapshot and kind may be in the
/// store already (an issued report is changed with [`amend`]).
///
/// # Errors
///
/// [`Error::NotAuthorised`], [`Error::IssueRefused`] or [`Error::Store`] (exit code 4) when a
/// check fails; any error of loading, rendering or writing.
///
/// Implements: SRS-AUD-002, SRS-AUD-004, SRS-AUD-009
pub fn authorise(req: &IssueRequest<'_>, now: Timestamp) -> Result<Issued> {
    let p = prepare(&req.inputs)?;
    let authoriser = require(&p.lab.value, req.account, permission(&p))?.clone();
    let store = open_store(&p)?;
    let mut problems = common_checks(&p);
    match p.rules.value.issue {
        None => problems.push("rules.toml has no [issue] max_age_minutes".to_owned()),
        // A final report is authorised once histology is in, often days after the cut-off.
        Some(_) if p.kind == ReportKind::Final => {}
        Some(issue) => {
            let age = now.duration_since(p.snapshot.cutoff).as_secs();
            if age < 0 {
                problems.push("the data cut-off is in the future".to_owned());
            } else if age > i64::from(issue.max_age_minutes) * 60 {
                problems.push(format!(
                    "the data cut-off is {} min old, more than max_age_minutes = {}; report a later time point",
                    age / 60,
                    issue.max_age_minutes
                ));
            }
        }
    }
    for id in store.report_ids()? {
        if let Ok(v) = store.current(&id)
            && let Some(m) = &v.manifest
            && m.snapshot_id == p.snapshot.snapshot_id
            && m.kind == p.kind
        {
            problems.push(format!(
                "report {id} already reports this snapshot; use `batman amend --report {id}`"
            ));
        }
    }
    refuse_if_any(problems)?;
    let year = local_year(&p, now)?;
    // Take the next free ID; if someone else takes it while this report renders, try the next.
    for _ in 0..20 {
        let id = store.next_id(year)?;
        let issue = Issue {
            id: id.clone(),
            version: 1,
            status: ReportStatus::Issued,
            authorised_by: authoriser.clone(),
            authorised_at: now,
            earlier: Vec::new(),
            reason: None,
        };
        let model = p.model(&Release::Issued(issue))?;
        let rendered = render(&model, &p.assets, now)?;
        let Some(dir) = store.reserve_report(&id)? else {
            continue;
        };
        let manifest = write_version(&p, &dir, &model, &rendered, &authoriser, now, None)?;
        log::info!(
            "{}: {id} v1 authorised by {}",
            p.snapshot.sample_id,
            authoriser.account
        );
        return Ok(Issued {
            model,
            rendered,
            dir,
            manifest,
        });
    }
    Err(Error::Store {
        path: store.root().to_path_buf(),
        message: "could not reserve a report ID; try again".into(),
    })
}

/// Issues a new version of report `report_id` with a mandatory `reason`, and marks the
/// version it replaces superseded. The request must be for the same patient and specimen,
/// the snapshot of the same sample, and the kind the same.
///
/// # Errors
///
/// As [`authorise`]; [`Error::Exists`] if someone else amended the report first.
///
/// Implements: SRS-AUD-006, SRS-AUD-004
pub fn amend(
    req: &IssueRequest<'_>,
    report_id: &str,
    reason: &str,
    now: Timestamp,
) -> Result<Issued> {
    let p = prepare(&req.inputs)?;
    let authoriser = require(&p.lab.value, req.account, permission(&p))?.clone();
    let store = open_store(&p)?;
    let versions = store.versions(report_id)?;
    let current = store.current(report_id)?;
    let Some(old) = current.manifest.clone() else {
        return Err(Error::Store {
            path: current.dir,
            message: "no manifest".into(),
        });
    };
    let mut problems = common_checks(&p);
    if reason.trim().is_empty() {
        problems.push("an amendment needs a reason (--reason)".to_owned());
    }
    let old_model: serde_json::Value = read_stored_json(&current.dir.join(names::MODEL))?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().trim().to_owned();
    if text(&old_model["patient"]["id"]) != p.request.value.patient.mrn.trim()
        || old.specimen_id != p.request.value.specimen.id.trim()
    {
        problems.push(format!(
            "request.json is for another patient or specimen than {report_id}"
        ));
    }
    if old.sample_id != p.snapshot.sample_id {
        problems.push(format!(
            "the snapshot is of another sample than {report_id}"
        ));
    }
    if old.kind != p.kind {
        problems.push(format!("{report_id} is a {} report", old.kind.label()));
    }
    refuse_if_any(problems)?;
    let earlier: Vec<EarlierVersion> = versions
        .iter()
        .filter_map(|v| v.manifest.as_ref())
        .map(|m| EarlierVersion {
            version: m.version,
            status: m.status,
            at: m.authorisation.at,
            by: m.authorisation.by.signature(),
            reason: m.amends.as_ref().map(|a| a.reason.clone()),
        })
        .collect();
    let version = versions.last().map_or(1, |v| v.number) + 1;
    let issue = Issue {
        id: report_id.to_owned(),
        version,
        status: ReportStatus::Amended,
        authorised_by: authoriser.clone(),
        authorised_at: now,
        earlier,
        reason: Some(reason.trim().to_owned()),
    };
    let model = p.model(&Release::Issued(issue))?;
    let rendered = render(&model, &p.assets, now)?;
    let dir = store.reserve_version(report_id, version)?;
    let amends = Amends {
        version: old.version,
        reason: reason.trim().to_owned(),
    };
    let manifest = write_version(&p, &dir, &model, &rendered, &authoriser, now, Some(amends))?;
    supersede(&p, &current, &old, version, reason.trim(), &authoriser, now)?;
    log::info!(
        "{}: {report_id} v{version} authorised by {}, superseding v{}",
        p.snapshot.sample_id,
        authoriser.account,
        old.version
    );
    Ok(Issued {
        model,
        rendered,
        dir,
        manifest,
    })
}

/// Writes the files of a version and its manifest, last.
fn write_version(
    p: &Prepared,
    dir: &Path,
    model: &ReportModel,
    rendered: &Rendered,
    by: &Staff,
    now: Timestamp,
    amends: Option<Amends>,
) -> Result<Manifest> {
    let mut files = vec![
        put(dir, names::PDF, &rendered.pdf)?,
        put(dir, names::MODEL, &rendered.model_json)?,
        put(dir, names::SNAPSHOT, &p.snapshot_bytes)?,
    ];
    files.push(put(dir, names::REQUEST, &unchanged(&p.request.source)?)?);
    let mut inputs = vec![
        source("rules.toml", &p.rules.source),
        source("labels.csv", &p.labels.source),
        source("lab.toml", &p.lab.source),
        source("request.json", &p.request.source),
        source("snapshot", &p.snapshot_file),
    ];
    if let Some(r) = &p.review {
        files.push(put(dir, names::REVIEW, &unchanged(&r.review.source)?)?);
        inputs.push(source("review.toml", &r.review.source));
    }
    for (k, (bytes, file)) in p.history_files.iter().enumerate() {
        files.push(put(dir, &format!("history-{}.json", k + 1), bytes)?);
        inputs.push(source("earlier snapshot", file));
    }
    let reporter = p
        .review
        .as_ref()
        .map_or_else(|| Person::from(by), |r| Person::from(&r.reporter));
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA.into(),
        report_id: model.report.id.clone(),
        version: model
            .report
            .version
            .trim_start_matches('v')
            .parse()
            .unwrap_or(1),
        kind: p.kind,
        status: model.report.status,
        specimen_id: p.request.value.specimen.id.trim().to_owned(),
        sample_id: p.snapshot.sample_id.clone(),
        snapshot_id: p.snapshot.snapshot_id.clone(),
        timepoint: p.snapshot.timepoint.iso8601(),
        cutoff: p.snapshot.cutoff,
        reported_by: reporter,
        authorisation: Authorisation {
            by: Person::from(by),
            at: now,
            pdf_sha256: sha256_hex(&rendered.pdf),
        },
        amends,
        files,
        inputs,
        assets: p
            .assets
            .environment
            .fonts
            .iter()
            .map(|f| SourceFile {
                role: f.role.clone(),
                path: f.path.clone(),
                sha256: f.sha256.clone(),
            })
            .collect(),
        templates_sha256: p.assets.environment.template_sha256.clone(),
        batman: build_record()?,
    };
    put_json(dir, names::MANIFEST, &manifest)?;
    Ok(manifest)
}

/// The bytes of an input file, refusing if it changed since it was read for the report.
fn unchanged(f: &crate::model::provenance::InputFile) -> Result<Vec<u8>> {
    let (bytes, now) = crate::ingest::fsutil::read_stable(Path::new(&f.path))?;
    if now.sha256 == f.sha256 {
        Ok(bytes)
    } else {
        Err(Error::Integrity {
            message: format!("{} changed while the report was issued", f.path),
        })
    }
}

fn source(role: &str, f: &crate::model::provenance::InputFile) -> SourceFile {
    SourceFile {
        role: role.into(),
        path: f.path.clone(),
        sha256: f.sha256.clone(),
    }
}

/// The batman executable and its SHA-256.
fn build_record() -> Result<Build> {
    let exe = std::env::current_exe().map_err(Error::io("current executable"))?;
    let bytes = std::fs::read(&exe).map_err(Error::io(&exe))?;
    Ok(Build {
        version: env!("CARGO_PKG_VERSION").into(),
        git_commit: option_env!("BATMAN_GIT_COMMIT").map(str::to_owned),
        executable: exe.display().to_string(),
        executable_sha256: sha256_hex(&bytes),
    })
}

fn read_stored_json(path: &Path) -> Result<serde_json::Value> {
    let bytes = std::fs::read(path).map_err(Error::io(path))?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Store {
        path: path.to_path_buf(),
        message: format!("unreadable record: {e}"),
    })
}

/// Marks `version` superseded: adds `superseded.json` and a copy of its PDF typeset from its
/// stored model with the SUPERSEDED watermark. Its own files are not touched.
///
/// Implements: SRS-AUD-006
fn supersede(
    p: &Prepared,
    version: &Version,
    old: &Manifest,
    by_version: u32,
    reason: &str,
    by: &Staff,
    now: Timestamp,
) -> Result<()> {
    let mut model = read_stored_json(&version.dir.join(names::MODEL))?;
    let kind = old.kind;
    let status = ReportStatus::Superseded;
    model["report"]["status"] = serde_json::json!(status);
    model["report"]["status_label"] = status.label().to_uppercase().into();
    let kind_label = model["report"]["kind_label"]
        .as_str()
        .map_or_else(|| kind.label().to_uppercase(), str::to_owned);
    model["report"]["badge"] = status.badge_with(&kind_label).into();
    model["report"]["watermark"] = status.watermark(kind).into();
    let lab = &p.lab.value;
    let tz = lab
        .zone()
        .map_err(|e| Error::config(&p.lab.source.path, e))?;
    let when = crate::model::jurisdiction::format_date_time(now, &tz, lab.date_style());
    model["amendment"] = format!(
        "SUPERSEDED: replaced by v{by_version} of {} on {when}. Do not use this version. Reason: {reason}",
        old.report_id
    )
    .into();
    let mut json = serde_json::to_vec_pretty(&model).map_err(|e| Error::Render {
        message: format!("cannot serialise the stored model: {e}"),
    })?;
    json.push(b'\n');
    let ident = format!("{}/v{}/superseded", old.report_id, old.version);
    // The copy is a convenience; the version's own report.pdf stays the record.
    let copy = match render_json(json, &ident, &p.assets, now) {
        Ok(r) => Some(put(&version.dir, names::SUPERSEDED_PDF, &r.pdf)?),
        Err(e) => {
            log::warn!(
                "{} v{}: no SUPERSEDED copy could be typeset: {e}",
                old.report_id,
                old.version
            );
            None
        }
    };
    put_json(
        &version.dir,
        names::SUPERSEDED,
        &Superseded {
            schema: SUPERSEDED_SCHEMA.into(),
            report_id: old.report_id.clone(),
            version: old.version,
            superseded_by: by_version,
            reason: reason.into(),
            at: now,
            by: Person::from(by),
            copy,
        },
    )?;
    Ok(())
}

/// The state of one stored version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionState {
    /// The latest issued version.
    Current,
    /// Replaced by a later version.
    Superseded,
    /// The issue was interrupted: no manifest, never released.
    Incomplete,
}

/// Result of checking one stored version.
#[derive(Debug, Clone)]
pub struct VersionCheck {
    /// Report ID.
    pub report_id: String,
    /// Version.
    pub version: u32,
    /// State.
    pub state: VersionState,
    /// Everything that does not match; empty when the version is intact.
    pub problems: Vec<String>,
}

/// Recomputes the hashes of every stored file of `report_id` (or of every report) against its
/// manifest, and of the PDF against the authorisation record.
///
/// # Errors
///
/// [`Error::Store`] if the store or report cannot be read. Mismatches are returned, not
/// raised.
///
/// Implements: SRS-AUD-007
pub fn verify(store: &Store, report_id: Option<&str>) -> Result<Vec<VersionCheck>> {
    let ids = match report_id {
        Some(id) => vec![id.to_owned()],
        None => store.report_ids()?,
    };
    let mut out = Vec::new();
    for id in ids {
        let versions = store.versions(&id)?;
        let latest = versions
            .iter()
            .filter(|v| v.manifest.is_some())
            .map(|v| v.number)
            .max();
        for v in &versions {
            let Some(m) = &v.manifest else {
                out.push(VersionCheck {
                    report_id: id.clone(),
                    version: v.number,
                    state: VersionState::Incomplete,
                    problems: Vec::new(),
                });
                continue;
            };
            let mut problems = Vec::new();
            if m.report_id != id || m.version != v.number {
                problems.push(format!("manifest is for {} v{}", m.report_id, m.version));
            }
            for f in &m.files {
                check_file(&v.dir, f, &mut problems);
            }
            match m.files.iter().find(|f| f.name == names::PDF) {
                Some(pdf) if pdf.sha256 == m.authorisation.pdf_sha256 => {}
                _ => problems.push("the authorisation is not bound to the stored PDF".into()),
            }
            if let Some(s) = &v.superseded
                && let Some(copy) = &s.copy
            {
                check_file(&v.dir, copy, &mut problems);
            }
            out.push(VersionCheck {
                report_id: id.clone(),
                version: v.number,
                state: if Some(v.number) == latest {
                    VersionState::Current
                } else {
                    VersionState::Superseded
                },
                problems,
            });
        }
    }
    Ok(out)
}

fn check_file(dir: &Path, f: &StoredFile, problems: &mut Vec<String>) {
    let path = dir.join(&f.name);
    match std::fs::read(&path) {
        Ok(bytes) if bytes.len() as u64 == f.size && sha256_hex(&bytes) == f.sha256 => {}
        Ok(_) => problems.push(format!("{} differs from its manifest", f.name)),
        Err(e) => problems.push(format!("{} cannot be read: {e}", f.name)),
    }
}

/// Which stored version a PDF is, if any: `(report ID, version, state)`.
///
/// # Errors
///
/// [`Error::Io`] if the PDF cannot be read, [`Error::Store`] if the store cannot.
///
/// Implements: SRS-AUD-007
pub fn identify(store: &Store, pdf: &Path) -> Result<Option<(String, u32, VersionState)>> {
    let bytes = std::fs::read(pdf).map_err(Error::io(pdf))?;
    let hash = sha256_hex(&bytes);
    for check in verify(store, None)? {
        let versions = store.versions(&check.report_id)?;
        let Some(v) = versions.iter().find(|v| v.number == check.version) else {
            continue;
        };
        let issued = v
            .manifest
            .as_ref()
            .is_some_and(|m| m.authorisation.pdf_sha256 == hash);
        let copy = v
            .superseded
            .as_ref()
            .and_then(|s| s.copy.as_ref())
            .is_some_and(|c| c.sha256 == hash);
        if issued || copy {
            let state = if copy {
                VersionState::Superseded
            } else {
                check.state
            };
            return Ok(Some((check.report_id, check.version, state)));
        }
    }
    Ok(None)
}
