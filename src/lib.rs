// SPDX-License-Identifier: AGPL-3.0-or-later
//! # batman
//!
//! Clinical reporting for ROBIN nanopore methylation classification of CNS tumours.
//!
//! batman turns ROBIN's live output for one sample into a frozen, time-pointed snapshot,
//! applies laboratory-validated decision rules to it, renders PDF/A and PDF/UA reports, keeps
//! issued reports in an append-only store, and supports the laboratory's validation. The
//! library holds all behaviour; the `batman` binary only parses arguments, sets up logging and
//! maps errors to exit codes.
//!
//! | Module | Role |
//! |---|---|
//! | [`ingest`] | Read ROBIN sample output; stable, hashed reads |
//! | [`snapshot`] | Time points, as-of selection, stability streaks, frozen snapshots |
//! | [`decide`] | Data gates, tiers, stability, label harmonisation, integration |
//! | [`replay`] | Decide a finished run at fixed time points for validation |
//! | [`validate`] | Cohort replay against known diagnoses, threshold sweep, validation report |
//! | [`report`], [`render`] | Report model and Typst rendering |
//! | [`audit`] | Review, authorisation, amendment and the report store |
//! | [`check`] | Static checks of the laboratory configuration |
//! | [`model`] | Data types: classifiers, rules, labels, snapshots, provenance |
//!
//! ```
//! use batman::snapshot::timepoint::Timepoint;
//!
//! let tp: Timepoint = "2h".parse().unwrap();
//! assert_eq!(tp.label(), "T0 + 2 h 00 min");
//! ```

#![forbid(unsafe_code)]

pub mod audit;
pub mod check;
pub mod cli;
pub mod decide;
pub mod error;
pub mod ingest;
pub mod logging;
pub mod model;
pub mod render;
pub mod replay;
pub mod report;
pub mod snapshot;
pub mod validate;

use std::io::{self, Write as _};
use std::path::Path;

use jiff::Timestamp;

use crate::cli::Command;
use crate::error::{Error, Result};
use crate::ingest::fsutil::write_new_read_only;
use crate::ingest::robin::{RobinSample, panel};
use crate::model::labels::LabelMap;
use crate::model::rules::Rules;

/// Runs one command. Results go to standard output or the `--output` file; log messages go to
/// the logger.
///
/// # Errors
///
/// Any [`Error`] from the command.
#[expect(
    clippy::too_many_lines,
    reason = "one match arm per command; each arm only wires library calls"
)]
pub fn run(command: Command) -> Result<()> {
    match command {
        Command::Snapshot {
            sample_dir,
            at,
            inputs,
            output,
        } => {
            let rules = Rules::load(&inputs.rules)?;
            let sample = RobinSample::load(&sample_dir)?;
            let panel = panel::check(&sample.run, &rules.value, &inputs.panel_bed)?;
            let snapshot = snapshot::freeze::build(&snapshot::freeze::Request {
                sample: &sample,
                rules: &rules,
                panel: &panel,
                timepoint: at,
                t0: inputs.t0,
                now: Timestamp::now(),
            })?;
            snapshot::freeze::write(&snapshot, &output)?;
            log::info!(
                "{}: snapshot {} at {} (data to {}) written to {}",
                snapshot.sample_id,
                snapshot.snapshot_id,
                snapshot.timepoint.label(),
                snapshot.cutoff,
                output.display()
            );
        }
        Command::Decide {
            snapshot,
            rules,
            labels,
            output,
        } => {
            let snap = snapshot::freeze::read(&snapshot)?;
            let rules = Rules::load(&rules)?;
            let labels = LabelMap::load(&labels)?;
            let result = decide::decide(&snap, &rules, &labels)?;
            for warning in &result.warnings {
                log::warn!("{}: {warning}", result.sample_id);
            }
            let mut json = serde_json::to_vec_pretty(&result)
                .map_err(|e| Error::format(&snapshot, e.to_string()))?;
            json.push(b'\n');
            emit(output.as_deref(), &json)?;
        }
        Command::Render {
            report,
            output,
            model,
        } => {
            let draft = render::draft(&report.request(None, Timestamp::now()))?;
            write_draft(&draft, &output)?;
            if let Some(path) = &model {
                write_new_read_only(path, &draft.rendered.model_json)?;
            }
        }
        Command::Review {
            report,
            review,
            output,
        } => {
            let draft = render::draft(&report.request(Some(&review), Timestamp::now()))?;
            // The state text is fixed wording; the review's own text is never logged.
            log::info!(
                "{}: review checked; reported {}",
                draft.model.run.sample_id,
                draft.model.headline.state_text
            );
            write_draft(&draft, &output)?;
        }
        Command::Exporter { output } => {
            write_new_read_only(&output, ingest::robin::export::EXPORTER.as_bytes())?;
            println!(
                "{}  {}",
                ingest::robin::export::exporter_sha256(),
                output.display()
            );
        }
        Command::StoreInit { lab } => {
            let lab = model::lab::Lab::load(&lab)?;
            let root = lab_store_path(&lab)?;
            audit::store::Store::init(
                &root,
                &lab.value.name,
                &lab.value.report_id_prefix,
                Timestamp::now(),
            )?;
            log::info!("report store created at {}", root.display());
        }
        Command::Authorise {
            report,
            review,
            output,
        } => {
            let account = audit::identity::current_account()?;
            let now = Timestamp::now();
            let issued = audit::lifecycle::authorise(
                &audit::lifecycle::IssueRequest {
                    inputs: report.request(Some(&review), now),
                    account: &account,
                },
                now,
            )?;
            finish_issue(&issued, output.as_deref())?;
        }
        Command::Amend {
            report_id,
            reason,
            report,
            review,
            output,
        } => {
            let account = audit::identity::current_account()?;
            let now = Timestamp::now();
            let issued = audit::lifecycle::amend(
                &audit::lifecycle::IssueRequest {
                    inputs: report.request(Some(&review), now),
                    account: &account,
                },
                &report_id,
                &reason,
                now,
            )?;
            finish_issue(&issued, output.as_deref())?;
        }
        Command::Verify {
            store,
            report_id,
            pdf,
        } => verify(&store, report_id.as_deref(), pdf.as_deref())?,
        Command::Replay {
            sample_dir,
            at,
            inputs,
            labels,
            output,
        } => {
            let rules = Rules::load(&inputs.rules)?;
            let labels = LabelMap::load(&labels)?;
            let at = if at.is_empty() {
                replay::default_timepoints(&rules.value, &inputs.rules)?
            } else {
                at
            };
            let results = replay::replay(&replay::Replay {
                sample_dir: &sample_dir,
                timepoints: &at,
                rules: &rules,
                labels: &labels,
                panel_bed: &inputs.panel_bed,
                t0: inputs.t0,
                now: Timestamp::now(),
            })?;
            let mut csv = Vec::new();
            let name = output.clone().unwrap_or_else(|| "<stdout>".into());
            replay::write_csv(&results, &mut csv, &name)?;
            emit(output.as_deref(), &csv)?;
        }
        Command::Validate {
            cohort,
            at,
            rules,
            labels,
            panel_bed,
            lab,
            sweep,
            output,
        } => {
            let report = validate_command(&ValidateArgs {
                cohort: &cohort,
                at: &at,
                rules: &rules,
                labels: &labels,
                panel_bed: &panel_bed,
                lab: &lab,
                sweep: sweep.as_deref(),
                output: &output,
                now: Timestamp::now(),
            })?;
            println!("{report}");
        }
        Command::ConfigCheck {
            rules,
            labels,
            samples,
            lab,
            require_approved,
        } => {
            check::run(
                &check::Check {
                    rules,
                    labels,
                    samples,
                    lab,
                    require_approved,
                },
                io::stdout().lock(),
            )?;
        }
    }
    Ok(())
}

fn write_draft(draft: &render::Draft, output: &Path) -> Result<()> {
    write_new_read_only(output, &draft.rendered.pdf)?;
    log::info!(
        "{}: draft {} at {} ({} pages) written to {}",
        draft.model.run.sample_id,
        draft.model.report.id,
        draft.model.timing.timepoint,
        draft.rendered.pages.len(),
        output.display()
    );
    Ok(())
}

/// `[store] path` of `lab.toml`, relative to the file.
fn lab_store_path(lab: &model::rules::Loaded<model::lab::Lab>) -> Result<std::path::PathBuf> {
    let config = lab
        .value
        .store
        .as_ref()
        .ok_or_else(|| Error::config(&lab.source.path, "[store] path is not set"))?;
    Ok(if config.path.is_absolute() {
        config.path.clone()
    } else {
        Path::new(&lab.source.path)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&config.path)
    })
}

fn finish_issue(issued: &audit::lifecycle::Issued, output: Option<&Path>) -> Result<()> {
    if let Some(path) = output {
        write_new_read_only(path, &issued.rendered.pdf)?;
    }
    let m = &issued.manifest;
    let line = format!(
        "{} {} issued: {} (SHA-256 {})\n",
        m.report_id,
        issued.model.report.version,
        issued.dir.join(audit::manifest::names::PDF).display(),
        m.authorisation.pdf_sha256
    );
    emit(None, line.as_bytes())
}

/// Prints the state of stored versions, or which version `pdf` is.
fn verify(store: &Path, report_id: Option<&str>, pdf: Option<&Path>) -> Result<()> {
    use audit::lifecycle::VersionState;
    use std::fmt::Write as _;
    let store = audit::store::Store::open(store, None)?;
    let state = |s: &VersionState| match s {
        VersionState::Current => "current",
        VersionState::Superseded => "SUPERSEDED",
        VersionState::Incomplete => "incomplete (never issued)",
    };
    if let Some(pdf) = pdf {
        return match audit::lifecycle::identify(&store, pdf)? {
            Some((id, version, s)) => emit(
                None,
                format!("{}: {id} v{version}, {}\n", pdf.display(), state(&s)).as_bytes(),
            ),
            None => Err(Error::Integrity {
                message: format!("{} is not a report issued from this store", pdf.display()),
            }),
        };
    }
    let checks = audit::lifecycle::verify(&store, report_id)?;
    let mut out = String::new();
    let mut bad = 0;
    for c in &checks {
        if c.problems.is_empty() {
            let _ = writeln!(
                out,
                "{} v{}: ok, {}",
                c.report_id,
                c.version,
                state(&c.state)
            );
        } else {
            bad += 1;
            for p in &c.problems {
                let _ = writeln!(out, "{} v{}: FAILED: {p}", c.report_id, c.version);
            }
        }
    }
    emit(None, out.as_bytes())?;
    if bad > 0 {
        return Err(Error::Integrity {
            message: format!("{bad} stored version(s) do not match their manifest"),
        });
    }
    Ok(())
}

/// Arguments of `batman validate`.
#[derive(Debug, Clone, Copy)]
pub struct ValidateArgs<'a> {
    /// `cohort.csv`.
    pub cohort: &'a Path,
    /// Time points; the rules' replay time points when empty.
    pub at: &'a [snapshot::timepoint::Timepoint],
    /// `rules.toml`.
    pub rules: &'a Path,
    /// `labels.csv`.
    pub labels: &'a Path,
    /// Panel BED.
    pub panel_bed: &'a Path,
    /// `lab.toml`.
    pub lab: &'a Path,
    /// `sweep.toml`.
    pub sweep: Option<&'a Path>,
    /// Output directory; must not exist.
    pub output: &'a Path,
    /// The current time.
    pub now: Timestamp,
}

/// Runs a validation and writes `runs.csv`, `metrics.csv`, `classifiers.csv`, `sweep.csv` (with
/// a sweep), `validation.json` and `validation.pdf` into a new directory, every file read-only.
/// Returns a one-line summary.
///
/// # Errors
///
/// [`Error::Exists`] if the output directory exists; any error reading the inputs, from a
/// `min_call_pct` time point that is not validated, from the decision engine or from rendering.
///
/// Implements: SRS-VAL-005
pub fn validate_command(a: &ValidateArgs<'_>) -> Result<String> {
    use crate::ingest::fsutil::read_stable;
    use crate::validate::{cohort::Cohort, output, report, sweep::Sweep};

    let rules = Rules::load(a.rules)?;
    let labels = LabelMap::load(a.labels)?;
    let cohort = Cohort::load(a.cohort)?;
    let lab = model::lab::Lab::load(a.lab)?;
    let sweep = a.sweep.map(Sweep::load).transpose()?;
    let (_, panel_file) = read_stable(a.panel_bed)?;
    let at = if a.at.is_empty() {
        replay::default_timepoints(&rules.value, a.rules)?
    } else {
        a.at.to_vec()
    };
    if let Some(s) = &sweep {
        for tp in s.value.acceptance.min_call_pct.keys() {
            let t: snapshot::timepoint::Timepoint = tp
                .parse()
                .map_err(|e: String| Error::config(&s.source.path, e))?;
            if !at.contains(&t) {
                return Err(Error::config(
                    &s.source.path,
                    format!("[acceptance] min_call_pct names {tp}, which is not validated (--at)"),
                ));
            }
        }
    }
    std::fs::create_dir_all(
        a.output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
    .map_err(Error::io(a.output))?;
    std::fs::create_dir(a.output).map_err(|source| {
        if source.kind() == io::ErrorKind::AlreadyExists {
            Error::Exists {
                path: a.output.to_path_buf(),
            }
        } else {
            Error::Io {
                path: a.output.to_path_buf(),
                source,
            }
        }
    })?;
    let v = validate::run(&validate::Request {
        cohort: &cohort,
        rules: &rules,
        labels: &labels,
        panel_bed: a.panel_bed,
        timepoints: &at,
        sweep: sweep.as_ref(),
        now: a.now,
    })?;
    let assets = render::assets(&lab)?;
    let model = report::build(&report::Inputs {
        validation: &v,
        cohort: &cohort.source,
        rules: &rules,
        labels: &labels.source,
        panel_bed: &panel_file,
        sweep: sweep.as_ref().map(|s| (&s.value, &s.source)),
        lab: &lab.value,
        environment: &assets.environment,
        now: a.now,
    });
    let rendered = render::render_validation(&model, &assets, a.now)?;
    let out = |name: &str| a.output.join(name);
    write_new_read_only(&out("runs.csv"), &output::runs_csv(&v, &out("runs.csv"))?)?;
    write_new_read_only(
        &out("metrics.csv"),
        &output::metrics_csv(&v, &out("metrics.csv"))?,
    )?;
    write_new_read_only(
        &out("classifiers.csv"),
        &output::classifiers_csv(&v, &out("classifiers.csv"))?,
    )?;
    if let Some(bytes) = output::sweep_csv(&v, &out("sweep.csv"))? {
        write_new_read_only(&out("sweep.csv"), &bytes)?;
    }
    write_new_read_only(&out("validation.json"), &rendered.model_json)?;
    write_new_read_only(&out("validation.pdf"), &rendered.pdf)?;
    let included = v.runs.iter().filter(|r| r.excluded.is_none()).count();
    Ok(format!(
        "{} {}: {included} of {} runs at {} time points{}",
        model.id,
        out("validation.pdf").display(),
        v.runs.len(),
        v.timepoints.len(),
        v.sweep.as_ref().map_or_else(String::new, |s| format!(
            ", {} of {} grid points meet the acceptance criteria",
            s.points.iter().filter(|p| p.meets()).count(),
            s.points.len()
        ))
    ))
}

/// Writes `bytes` to a new read-only `path`, or to standard output.
fn emit(path: Option<&Path>, bytes: &[u8]) -> Result<()> {
    match path {
        Some(path) => write_new_read_only(path, bytes),
        None => io::stdout()
            .lock()
            .write_all(bytes)
            .map_err(Error::io("<stdout>")),
    }
}
