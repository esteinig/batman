// SPDX-License-Identifier: AGPL-3.0-or-later
//! `batman` command-line entry point: parse arguments, set up logging, run, map errors to exit
//! codes (see [`batman::error::Error::exit_code`]).

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;

use batman::cli::Cli;
use batman::logging::init_logging;

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(error) = init_logging(
        cli.log.console_level(),
        cli.log.log_file.as_deref(),
        cli.log.log_file_level.into(),
    ) {
        eprintln!("error: {error}");
        return ExitCode::from(2);
    }
    match batman::run(cli.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(error.exit_code())
        }
    }
}
