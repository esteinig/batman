// SPDX-License-Identifier: AGPL-3.0-or-later
//! Command-line interface definition (clap derive).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use log::LevelFilter;

use crate::snapshot::timepoint::Timepoint;

/// Clinical reporting for nanopore methylation classification: ROBIN for CNS tumours, MARLIN for
/// acute leukaemia.
///
/// Implements: SRS-CLI-001
#[derive(Debug, Parser)]
#[command(name = "batman", version, about, long_about = None, propagate_version = true)]
pub struct Cli {
    /// Logging options, accepted before or after the subcommand.
    #[command(flatten)]
    pub log: LogArgs,

    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Subcommands. Each is implemented in the library and dispatched by [`crate::run`].
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Freeze a ROBIN sample at a time point after T0 into a snapshot file.
    Snapshot {
        /// ROBIN sample output directory (`<robin_work_dir>/<sample_id>`).
        sample_dir: PathBuf,
        /// Time point after T0, e.g. 1h, 90m, 1h30m.
        #[arg(long, value_name = "TIMEPOINT")]
        at: Timepoint,
        /// Shared options.
        #[command(flatten)]
        inputs: SampleArgs,
        /// Snapshot file to write (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,
    },
    /// Apply the decision rules to a snapshot and print the proposed result as JSON.
    Decide {
        /// Snapshot file from `batman snapshot`.
        #[arg(long, value_name = "PATH")]
        snapshot: PathBuf,
        /// Decision rules.
        #[arg(long, value_name = "PATH")]
        rules: PathBuf,
        /// Label map.
        #[arg(long, value_name = "PATH")]
        labels: PathBuf,
        /// Write to this file (must not exist) instead of standard output.
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
    },
    /// Render a DRAFT report (PDF/A-2a + PDF/UA-1) from a snapshot for review.
    Render {
        /// Report inputs.
        #[command(flatten)]
        report: ReportArgs,
        /// PDF to write (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,
        /// Also write the report model JSON here (must not exist).
        #[arg(long, value_name = "PATH")]
        model: Option<PathBuf>,
    },
    /// Check the pathologist's review.toml against the snapshot and render the reviewed DRAFT.
    Review {
        /// Report inputs.
        #[command(flatten)]
        report: ReportArgs,
        /// The review: reporter, comment, verbal communications, confidence override.
        #[arg(long, value_name = "PATH")]
        review: PathBuf,
        /// PDF to write (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,
    },
    /// Create an empty report store at `[store] path` of lab.toml.
    StoreInit {
        /// Laboratory configuration.
        #[arg(long, value_name = "PATH")]
        lab: PathBuf,
    },
    /// Authorise and issue a new report into the store, as the operating system account.
    Authorise {
        /// Report inputs.
        #[command(flatten)]
        report: ReportArgs,
        /// The review.
        #[arg(long, value_name = "PATH")]
        review: PathBuf,
        /// Also copy the issued PDF here (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
    },
    /// Issue a new version of an issued report, with a reason; the old version is superseded.
    Amend {
        /// Report ID, e.g. BAT-2026-00412.
        #[arg(long = "report", value_name = "ID")]
        report_id: String,
        /// Why the report is amended (printed on the new version).
        #[arg(long, value_name = "TEXT")]
        reason: String,
        /// Report inputs.
        #[command(flatten)]
        report: ReportArgs,
        /// The review of the new version.
        #[arg(long, value_name = "PATH")]
        review: PathBuf,
        /// Also copy the issued PDF here (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
    },
    /// Write the ROBIN exporter built into this batman (run it in ROBIN's environment).
    Exporter {
        /// Where to write `robin_export.py` (must not exist).
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,
    },
    /// Recompute the hashes of stored reports against their manifests, or identify a PDF.
    Verify {
        /// Report store directory.
        #[arg(long, value_name = "DIR")]
        store: PathBuf,
        /// Only this report.
        #[arg(long = "report", value_name = "ID")]
        report_id: Option<String>,
        /// Say which stored report and version this PDF is, and whether it is current.
        #[arg(long, value_name = "PATH")]
        pdf: Option<PathBuf>,
    },
    /// Replay a finished run at fixed time points and write calls vs time as CSV.
    Replay {
        /// ROBIN sample output directory.
        sample_dir: PathBuf,
        /// Comma-separated time points, e.g. 30m,1h,2h,4h,8h,12h,24h; `[timepoints] replay` in
        /// the rules when not given.
        #[arg(long, value_name = "TIMEPOINTS", value_delimiter = ',')]
        at: Vec<Timepoint>,
        /// Shared options.
        #[command(flatten)]
        inputs: SampleArgs,
        /// Label map.
        #[arg(long, value_name = "PATH")]
        labels: PathBuf,
        /// Write to this file (must not exist) instead of standard output.
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
    },
    /// Replay a validation cohort against its known diagnoses, sweep candidate rule values and
    /// write the metrics and a validation report.
    Validate {
        /// Cohort file: `run_id`, `sample_dir`, `family` and optionally `type`, `t0` and `mgmt`.
        #[arg(long, value_name = "PATH")]
        cohort: PathBuf,
        /// Comma-separated time points; `[timepoints] replay` in the rules when not given.
        #[arg(long, value_name = "TIMEPOINTS", value_delimiter = ',')]
        at: Vec<Timepoint>,
        /// Decision rules (`rules.toml`): the baseline the sweep varies.
        #[arg(long, value_name = "PATH")]
        rules: PathBuf,
        /// Label map.
        #[arg(long, value_name = "PATH")]
        labels: PathBuf,
        /// Panel BED of the ROBIN installation.
        #[arg(long, value_name = "PATH")]
        panel_bed: PathBuf,
        /// Laboratory configuration, for the report's header, fonts and date format.
        #[arg(long, value_name = "PATH")]
        lab: PathBuf,
        /// Threshold sweep: candidate rule values and acceptance criteria.
        #[arg(long, value_name = "PATH")]
        sweep: Option<PathBuf>,
        /// Output directory (must not exist).
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
    },
    /// Check the laboratory configuration (rules and label map).
    ConfigCheck {
        /// Decision rules.
        #[arg(long, value_name = "PATH")]
        rules: PathBuf,
        /// Label map.
        #[arg(long, value_name = "PATH")]
        labels: PathBuf,
        /// ROBIN sample directory whose class labels must all be mapped (repeatable).
        #[arg(long = "sample", value_name = "DIR")]
        samples: Vec<PathBuf>,
        /// Laboratory configuration (`lab.toml`) to check against its jurisdiction.
        #[arg(long, value_name = "PATH")]
        lab: Option<PathBuf>,
        /// Fail when the rules are not approved.
        #[arg(long)]
        require_approved: bool,
    },
}

/// The inputs of a report.
#[derive(Debug, Args)]
pub struct ReportArgs {
    /// Snapshot file from `batman snapshot`.
    #[arg(long, value_name = "PATH")]
    pub snapshot: PathBuf,
    /// Test request (`request.json`): patient, specimen and requester.
    #[arg(long, value_name = "PATH")]
    pub request: PathBuf,
    /// Laboratory configuration.
    #[arg(long, value_name = "PATH")]
    pub lab: PathBuf,
    /// Decision rules.
    #[arg(long, value_name = "PATH")]
    pub rules: PathBuf,
    /// Label map.
    #[arg(long, value_name = "PATH")]
    pub labels: PathBuf,
    /// Earlier snapshot of the same run, for the time-point ladder (repeatable).
    #[arg(long = "history", value_name = "PATH")]
    pub history: Vec<PathBuf>,
    /// Report kind.
    #[arg(long = "type", value_name = "KIND", default_value = "provisional")]
    pub kind: crate::report::status::ReportKind,
}

impl ReportArgs {
    /// The library request for these inputs.
    #[must_use]
    pub fn request<'a>(
        &'a self,
        review: Option<&'a std::path::Path>,
        now: jiff::Timestamp,
    ) -> crate::render::DraftRequest<'a> {
        crate::render::DraftRequest {
            snapshot: &self.snapshot,
            request: &self.request,
            lab: &self.lab,
            rules: &self.rules,
            labels: &self.labels,
            history: &self.history,
            kind: self.kind,
            review,
            now,
        }
    }
}

/// Options for commands that read a ROBIN sample.
#[derive(Debug, Args)]
pub struct SampleArgs {
    /// Decision rules (`rules.toml`).
    #[arg(long, value_name = "PATH")]
    pub rules: PathBuf,
    /// Panel BED of the ROBIN installation (`resources/rCNS2_panel_name_uniq.bed`).
    #[arg(long, value_name = "PATH")]
    pub panel_bed: PathBuf,
    /// Sequencing start (RFC 3339 with offset); overrides `run_time` in master.csv.
    #[arg(long, value_name = "TIME")]
    pub t0: Option<jiff::Timestamp>,
}

/// Logging options shared by every command.
#[derive(Debug, Args)]
pub struct LogArgs {
    /// More console output (-v debug, -vv trace).
    #[arg(short, long, action = clap::ArgAction::Count, global = true, conflicts_with = "quiet")]
    pub verbose: u8,

    /// Less console output (-q warnings only, -qq errors only, -qqq silent).
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    pub quiet: u8,

    /// Also write the log to this file (appended; parent directories are created).
    #[arg(long, value_name = "PATH", global = true)]
    pub log_file: Option<PathBuf>,

    /// Level written to the log file.
    #[arg(long, value_enum, default_value_t = Level::Debug, global = true)]
    pub log_file_level: Level,
}

impl LogArgs {
    /// Console level: info by default, raised by `-v` and lowered by `-q`.
    #[must_use]
    pub fn console_level(&self) -> LevelFilter {
        let rank = 3_i16 + i16::from(self.verbose) - i16::from(self.quiet);
        match rank {
            i16::MIN..=0 => LevelFilter::Off,
            1 => LevelFilter::Error,
            2 => LevelFilter::Warn,
            3 => LevelFilter::Info,
            4 => LevelFilter::Debug,
            _ => LevelFilter::Trace,
        }
    }
}

/// Log levels selectable on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Level {
    /// No output.
    Off,
    /// Errors only.
    Error,
    /// Warnings and errors.
    Warn,
    /// Informational messages and above.
    Info,
    /// Debug messages and above.
    Debug,
    /// Everything.
    Trace,
}

impl From<Level> for LevelFilter {
    fn from(level: Level) -> Self {
        match level {
            Level::Off => Self::Off,
            Level::Error => Self::Error,
            Level::Warn => Self::Warn,
            Level::Info => Self::Info,
            Level::Debug => Self::Debug,
            Level::Trace => Self::Trace,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command, Level};
    use clap::{CommandFactory, Parser};
    use log::LevelFilter;

    const CHECK: [&str; 6] = [
        "app",
        "config-check",
        "--rules",
        "r.toml",
        "--labels",
        "l.csv",
    ];

    /// Verifies: SRS-CLI-001
    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    /// Verifies: SRS-LOG-001
    #[test]
    fn verbosity_flags_set_console_level() {
        let level = |extra: &[&str]| {
            let mut args = CHECK.to_vec();
            args.extend_from_slice(extra);
            Cli::parse_from(args).log.console_level()
        };
        assert_eq!(level(&[]), LevelFilter::Info);
        assert_eq!(level(&["-v"]), LevelFilter::Debug);
        assert_eq!(level(&["-vvv"]), LevelFilter::Trace);
        assert_eq!(level(&["-q"]), LevelFilter::Warn);
        assert_eq!(level(&["-qqqq"]), LevelFilter::Off);
    }

    /// Verifies: SRS-LOG-002
    #[test]
    fn log_file_options_parse() {
        let mut args = vec![
            "app",
            "--log-file",
            "out/run.log",
            "--log-file-level",
            "trace",
        ];
        args.extend_from_slice(&CHECK[1..]);
        let cli = Cli::parse_from(args);
        assert_eq!(cli.log.log_file.as_deref(), Some("out/run.log".as_ref()));
        assert_eq!(cli.log.log_file_level, Level::Trace);
        assert!(matches!(cli.command, Command::ConfigCheck { .. }));
    }

    /// Verifies: SRS-SNP-001, SRS-RPL-001
    #[test]
    fn timepoints_parse_on_the_command_line() {
        let cli = Cli::parse_from([
            "app",
            "replay",
            "dir",
            "--at",
            "1h,90m,4h",
            "--rules",
            "r",
            "--labels",
            "l",
            "--panel-bed",
            "b",
        ]);
        let Command::Replay { at, .. } = cli.command else {
            panic!("not replay");
        };
        assert_eq!(
            at.iter().map(|t| t.minutes()).collect::<Vec<_>>(),
            [60, 90, 240]
        );
        assert!(
            Cli::try_parse_from([
                "app",
                "snapshot",
                "dir",
                "--at",
                "soon",
                "--rules",
                "r",
                "--panel-bed",
                "b",
                "-o",
                "s.json",
            ])
            .is_err()
        );
    }
}
