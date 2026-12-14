//! The Command Palette extension: shows the tunnels in the palette and in its
//! Dock, and switches them. The app does the work, this only talks to it.
//! Windows starts this program when Command Palette asks for it.

#![windows_subsystem = "windows"]

mod app;
mod bindings;
mod item;
mod page;
mod parts;
mod provider;
mod server;

use std::process::ExitCode;

fn main() -> ExitCode {
    match server::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
