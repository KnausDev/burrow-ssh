//! The Command Palette extension: shows the tunnels in the palette and in its
//! Dock, and switches them. The app does the work, this only talks to it.
//! Windows starts this program when Command Palette asks for it.

#![windows_subsystem = "windows"]

mod app;
mod bindings;
mod details;
mod item;
mod page;
mod parts;
mod provider;
mod server;

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    // Windows adds this. Without it somebody opened the file by hand, and
    // nobody would ever tell us to end.
    if !env::args().any(|arg| arg == "-Embedding") {
        return ExitCode::FAILURE;
    }
    match server::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
