// SPDX-License-Identifier: AGPL-3.0-or-later
//! # batman
//!
//! Clinical reporting for ROBIN nanopore methylation classification of CNS tumours.
//!
//! batman turns ROBIN's live output for one sample into a frozen, time-pointed snapshot,
//! applies laboratory-validated decision rules to it and (in later versions) renders a PDF/A
//! and PDF/UA report. The library holds all behaviour; the `batman` binary only parses
//! arguments, sets up logging and maps errors to exit codes.
//!
//! | Module | Role |
//! |---|---|
//! | [`ingest`] | Read ROBIN sample output; stable, hashed reads |
//! | [`snapshot`] | Time points, as-of selection, stability streaks, frozen snapshots |
//! | [`decide`] | Data gates, tiers, stability, label harmonisation, integration |
//! | [`replay`] | Decide a finished run at fixed time points for validation |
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
            snapshot,
            request,
            lab,
            rules,
            labels,
            history,
            kind,
            output,
            model,
        } => {
            let draft = render::draft(&render::DraftRequest {
                snapshot: &snapshot,
                request: &request,
                lab: &lab,
                rules: &rules,
                labels: &labels,
                history: &history,
                kind,
            })?;
            write_new_read_only(&output, &draft.rendered.pdf)?;
            if let Some(path) = &model {
                write_new_read_only(path, &draft.rendered.model_json)?;
            }
            log::info!(
                "{}: draft {} at {} ({} pages) written to {}",
                draft.model.run.sample_id,
                draft.model.report.id,
                draft.model.timing.timepoint,
                draft.rendered.pages.len(),
                output.display()
            );
        }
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
