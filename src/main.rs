//! Command-line entry point for meikaku.

use std::process::ExitCode;

mod cli;
mod diag;
mod lua;

fn main() -> ExitCode {
    match cli::Cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} {err:#}", diag::wrap_red("[ERROR]"));
            ExitCode::FAILURE
        }
    }
}
