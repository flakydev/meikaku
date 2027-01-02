//! Command-line entry point for meikaku.

use std::process::ExitCode;

mod cli;
mod config;
mod diag;
mod lua;
mod lua_helper;
mod project;

fn main() -> ExitCode {
    match cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} {err:#}", diag::wrap_red("[ERROR]"));
            ExitCode::FAILURE
        }
    }
}
