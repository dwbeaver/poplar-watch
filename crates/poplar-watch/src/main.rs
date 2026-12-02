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
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            poplar_win32::process::report_fatal(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Before anything can load a DLL. A failure stops the program rather than run it open
    // to a DLL planted in its folder.
    poplar_win32::process::restrict_dll_search()?;

    match cli::parse(std::env::args_os().skip(1))? {
        cli::Mode::Widget => app::run()?,
        cli::Mode::Snapshot(request) => snapshot::render(&request)?,
    }

    Ok(())
}
