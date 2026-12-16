//! The tray application.

// Without this Windows would open a console, also for every password prompt.
#![windows_subsystem = "windows"]

mod app;
mod system;

use std::{env, process::ExitCode};

use anyhow::Context;
use ssh_tunnel_manager::{
    askpass::{self, Prompt},
    folders,
};

use crate::system::instance::Instance;

fn main() -> ExitCode {
    // ssh starts this same program to ask for a password.
    if let Some(prompt) = Prompt::from_env() {
        let question = env::args().nth(1).unwrap_or_default();
        return match askpass::answer(&question, prompt) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                // ssh passes this on to the log of the running app.
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            system::show_error(&format!("{e:#}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let Some(instance) = Instance::acquire()? else {
        // The other instance has been asked to show its window.
        return Ok(());
    };
    let dir = folders::data()?;
    let _log = system::start_log(&dir).context("can't write the log")?;
    let hidden = env::args().any(|arg| arg == system::autostart::HIDDEN)
        || system::package::started_with_windows();
    app::run(dir, instance, hidden)
}
