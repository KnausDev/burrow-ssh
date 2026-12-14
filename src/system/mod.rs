//! Everything we need from Windows that has nothing to do with drawing.

pub mod autostart;
pub mod instance;
pub mod notification;

use std::{fs, path::Path};

use ssh_tunnel_manager::folders;
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use windows::{
    Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW, SPI_GETWORKAREA,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
    },
    core::{HSTRING, w},
};

/// Keeps a week of logs. Passwords never get here: ssh doesn't print them and
/// the askpass helper has no log.
pub fn start_log(dir: &Path) -> anyhow::Result<WorkerGuard> {
    let dir = folders::log(dir);
    fs::create_dir_all(&dir)?;
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("tunnels")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir)?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false)
        .init();
    Ok(guard)
}

pub fn show_error(message: &str) {
    // SAFETY: both strings live until the call returns.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("SSH Tunnel Manager"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Lets the password dialog, which belongs to another process, open in front.
pub fn let_dialogs_come_forward() {
    // SAFETY: no pointers are involved. It fails when we are not in front
    // ourselves, and then there is nothing to pass on.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// The bottom right corner of the primary screen without the taskbar, in
/// physical pixels.
pub fn tray_corner() -> Option<(i32, i32)> {
    let mut area = RECT::default();
    // SAFETY: for this action Windows writes one RECT, which `area` is.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    Some((area.right, area.bottom))
}
