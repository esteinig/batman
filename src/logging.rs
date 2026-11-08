// SPDX-License-Identifier: AGPL-3.0-or-later
//! Logging set-up: console on standard error, optional log file.
//!
//! batman never logs patient identifiers. Log messages name samples by ROBIN sample ID and
//! reports by report ID only.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use log::LevelFilter;

/// Errors raised while setting up logging.
#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    /// The log file or its directory could not be created or opened.
    #[error("cannot open log file {path}: {source}")]
    File {
        /// The requested log file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// A global logger was already installed.
    #[error("logger already initialised: {0}")]
    AlreadySet(#[from] log::SetLoggerError),
}

/// Installs the global logger.
///
/// Console messages go to standard error (standard output stays free for command output) at
/// `console_level`. When `log_file` is given, messages up to `file_level` are also appended to
/// that file with RFC 3339 timestamps; missing parent directories are created.
///
/// # Errors
///
/// Returns [`LoggingError`] if the log file cannot be opened or a logger is already set.
///
/// Implements: SRS-LOG-001, SRS-LOG-002
pub fn init_logging(
    console_level: LevelFilter,
    log_file: Option<&Path>,
    file_level: LevelFilter,
) -> Result<(), LoggingError> {
    let console = fern::Dispatch::new()
        .level(console_level)
        .format(|out, message, record| {
            out.finish(format_args!("[{:<5}] {message}", record.level()));
        })
        .chain(io::stderr());

    let mut root = fern::Dispatch::new().chain(console);
    let mut max_level = console_level;

    if let Some(path) = log_file {
        let file = open_log_file(path)?;
        root = root.chain(
            fern::Dispatch::new()
                .level(file_level)
                .format(|out, message, record| {
                    out.finish(format_args!(
                        "{} {:<5} {}: {message}",
                        humantime::format_rfc3339_millis(SystemTime::now()),
                        record.level(),
                        record.target(),
                    ));
                })
                .chain(file),
        );
        max_level = max_level.max(file_level);
    }

    root.level(max_level).apply()?;
    Ok(())
}

fn open_log_file(path: &Path) -> Result<fs::File, LoggingError> {
    let error = |source| LoggingError::File {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(error)?;
    }
    fern::log_file(path).map_err(error)
}

#[cfg(test)]
mod tests {
    use super::open_log_file;

    /// Verifies: SRS-LOG-002
    #[test]
    fn log_file_parent_directories_are_created() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/deeper/run.log");
        open_log_file(&path).unwrap();
        assert!(path.is_file());
    }
}
