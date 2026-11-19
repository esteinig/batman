// SPDX-License-Identifier: AGPL-3.0-or-later
//! Error type of the library and the exit codes the binary maps it to.

use std::io;
use std::path::PathBuf;

use crate::logging::LoggingError;

/// Result alias used throughout the library.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Every way a `batman` command can fail.
///
/// Messages never contain patient identifiers: they name files, fields and values from ROBIN
/// output and laboratory configuration only.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read, written or inspected.
    #[error("{path}: {source}")]
    Io {
        /// The file concerned.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// A required input file is missing.
    #[error("required input not found: {path}")]
    Missing {
        /// The path, or the directory and pattern, that was looked up.
        path: PathBuf,
    },

    /// An input file does not have the expected format.
    #[error("{path}: {message}")]
    Format {
        /// The file concerned.
        path: PathBuf,
        /// What is wrong, and where.
        message: String,
    },

    /// A laboratory configuration file is invalid.
    #[error("{path}: {message}")]
    Config {
        /// The configuration file.
        path: PathBuf,
        /// What is wrong.
        message: String,
    },

    /// A command-line value is invalid.
    #[error("invalid {what}: {message}")]
    Argument {
        /// The argument concerned.
        what: &'static str,
        /// What is wrong.
        message: String,
    },

    /// An input changed while it was read (ROBIN may still be writing it).
    #[error("{path}: file changed while it was read; try again when ROBIN has finished writing it")]
    UnstableInput {
        /// The file concerned.
        path: PathBuf,
    },

    /// The run did not use the panel the rules require (§3.2 rule 7).
    #[error(
        "panel check failed: master.csv analysis_panel is {found:?}, rules.toml expects {expected:?}; batman reports rCNS2 runs only"
    )]
    PanelMismatch {
        /// `expected_panel` from `rules.toml`.
        expected: String,
        /// `analysis_panel` from `master.csv`.
        found: String,
    },

    /// The panel BED on disk differs from the one the rules were validated with.
    #[error("panel check failed: {path} has SHA-256 {found}, rules.toml expects {expected}")]
    PanelBedMismatch {
        /// The panel BED file.
        path: PathBuf,
        /// `panel_bed_sha256` from `rules.toml`.
        expected: String,
        /// SHA-256 of the file on disk.
        found: String,
    },

    /// An output file already exists; batman never overwrites records.
    #[error("{path} already exists; batman does not overwrite snapshots or reports")]
    Exists {
        /// The output path.
        path: PathBuf,
    },

    /// The request is for another specimen than the snapshot (RCM-002).
    #[error(
        "specimen check failed: request.json is for ROBIN sample {request:?}, the snapshot is of {snapshot:?}"
    )]
    SampleMismatch {
        /// `specimen.robin_sample_id` in the request.
        request: String,
        /// `sample_id` of the snapshot.
        snapshot: String,
    },

    /// The exporter's JSON in a sample directory is of another sample.
    #[error("{path}: the export is of ROBIN sample {export:?}, the directory is of {sample:?}")]
    ExportSampleMismatch {
        /// The export file.
        path: PathBuf,
        /// `sample_id` in the export.
        export: String,
        /// `sample_id` of the sample directory.
        sample: String,
    },

    /// The report could not be typeset or exported.
    #[error("report rendering failed: {message}")]
    Render {
        /// Compiler diagnostics.
        message: String,
    },

    /// The person running the command may not do it (not on the roster, or no permission).
    #[error("not authorised: {message}")]
    NotAuthorised {
        /// Who and what.
        message: String,
    },

    /// A report may not be issued or amended (plan §9.2, phase 3 issue checks).
    #[error("issue refused: {}", problems.join("; "))]
    IssueRefused {
        /// Every check that failed.
        problems: Vec<String>,
    },

    /// The report store is missing, not a batman store, or does not hold what was asked for.
    #[error("{path}: {message}")]
    Store {
        /// The store or the record in it.
        path: PathBuf,
        /// What is wrong.
        message: String,
    },

    /// A stored record does not match its manifest.
    #[error("integrity check failed: {message}")]
    Integrity {
        /// What differs.
        message: String,
    },

    /// `config-check` found problems.
    #[error("configuration check failed with {errors} error(s)")]
    CheckFailed {
        /// Number of errors found.
        errors: usize,
    },

    /// Logging could not be set up.
    #[error(transparent)]
    Logging(#[from] LoggingError),
}

impl Error {
    /// Process exit code for this error.
    ///
    /// | Code | Meaning |
    /// |---|---|
    /// | 1 | File system or other runtime failure |
    /// | 2 | Invalid command line or logging set-up |
    /// | 3 | Invalid input data or laboratory configuration |
    /// | 4 | A safety check refused the run (panel, hashes, unstable input, existing record, roster, issue checks, store integrity) |
    ///
    /// Implements: SRS-CLI-002
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Io { .. } => 1,
            Self::Argument { .. } | Self::Logging(_) => 2,
            Self::Missing { .. }
            | Self::Format { .. }
            | Self::Config { .. }
            | Self::CheckFailed { .. }
            | Self::Render { .. } => 3,
            Self::UnstableInput { .. }
            | Self::PanelMismatch { .. }
            | Self::PanelBedMismatch { .. }
            | Self::SampleMismatch { .. }
            | Self::ExportSampleMismatch { .. }
            | Self::NotAuthorised { .. }
            | Self::IssueRefused { .. }
            | Self::Store { .. }
            | Self::Integrity { .. }
            | Self::Exists { .. } => 4,
        }
    }

    /// Builds an [`Error::Io`] for `path`.
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }

    /// Builds an [`Error::Format`] for `path`.
    pub(crate) fn format(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Format {
            path: path.into(),
            message: message.into(),
        }
    }

    /// Builds an [`Error::Config`] for `path`.
    pub(crate) fn config(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Config {
            path: path.into(),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    /// Verifies: SRS-CLI-002
    #[test]
    fn exit_codes_separate_data_errors_from_safety_refusals() {
        assert_eq!(Error::Missing { path: "x".into() }.exit_code(), 3);
        assert_eq!(Error::format("x", "bad").exit_code(), 3);
        assert_eq!(
            Error::PanelMismatch {
                expected: "rCNS2".into(),
                found: "AML".into()
            }
            .exit_code(),
            4
        );
        assert_eq!(Error::Exists { path: "x".into() }.exit_code(), 4);
        assert_eq!(
            Error::Argument {
                what: "time point",
                message: "bad".into()
            }
            .exit_code(),
            2
        );
    }
}
