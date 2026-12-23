#![windows_subsystem = "windows"]

mod app;
mod autostart;
mod cli;
mod config_file;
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
    poplar_win32::process::restrict_dll_search()?;

    match cli::parse(std::env::args_os().skip(1))? {
        cli::Mode::Widget => app::run()?,
        cli::Mode::Snapshot(request) => snapshot::render(&request)?,
    }

    Ok(())
}
