//! poplar-watch: an ultra-light system monitor drawn straight onto the Windows desktop, with
//! a beaver that gnaws faster as CPU load rises and sleeps when the machine is idle.

#![windows_subsystem = "windows"]
#![expect(
    clippy::cargo_common_metadata,
    reason = "the project has no public repository yet, and a made-up URL would be worse"
)]

mod app;
mod autostart;
mod cli;
mod config_file;
mod resource;
mod scene;
mod snapshot;

use std::process::ExitCode;

fn main() -> ExitCode {
    let outcome: Result<(), Box<dyn std::error::Error>> =
        match cli::parse(std::env::args_os().skip(1)) {
            Ok(cli::Mode::Widget) => app::run().map_err(Into::into),
            Ok(cli::Mode::Snapshot(request)) => snapshot::render(&request).map_err(Into::into),
            Err(error) => Err(error.into()),
        };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            poplar_win32::process::report_fatal(&error.to_string());
            ExitCode::FAILURE
        }
    }
}
