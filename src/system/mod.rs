//! Everything we need from Windows that has nothing to do with drawing.

pub mod autostart;
pub mod instance;
pub mod notification;
pub mod package;

use std::{fs, path::Path};

use ssh_tunnel_manager::folders;
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use windows::{
    Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, GetCursorPos, MB_ICONERROR, MB_OK, MessageBoxW,
            },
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
            w!("Burrow SSH"),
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

/// A point of the screen in physical pixels.
pub type Point = (i32, i32);

pub fn pointer() -> Option<Point> {
    let mut point = POINT::default();
    // SAFETY: `point` is valid for the whole call.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

/// Where to put the top left corner of a window, so that all of it is visible
/// and its middle is as close to `around` as possible. Without `around` the
/// window goes next to the tray. `size` and `margin` are for a screen without
/// scaling, and the taskbar and the Dock stay free.
pub fn place(size: (f32, f32), margin: f32, around: Option<Point>) -> Option<Point> {
    let point = around.map_or_else(POINT::default, |(x, y)| POINT { x, y });
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same_dpi) = (0, 0);
    // SAFETY: all pointers are to locals that outlive the calls.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same_dpi).ok()?;
    }
    let free = info.rcWork;
    let scaled = |length: f32| (length * dpi as f32 / 96.0).round() as i32;
    let (width, height, margin) = (scaled(size.0), scaled(size.1), scaled(margin));
    let (x, y) = around.unwrap_or((free.right, free.bottom));
    Some((
        fit(
            x - width / 2,
            width,
            free.left + margin,
            free.right - margin,
        ),
        fit(
            y - height / 2,
            height,
            free.top + margin,
            free.bottom - margin,
        ),
    ))
}

/// Moves `start` so that `length` fits between `low` and `high`. If it is too
/// long, the beginning is what stays visible.
fn fit(start: i32, length: i32, low: i32, high: i32) -> i32 {
    start.min(high - length).max(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_stay_on_the_screen() {
        assert_eq!(fit(400, 100, 0, 1000), 400);
        assert_eq!(fit(-50, 100, 0, 1000), 0);
        assert_eq!(fit(950, 100, 0, 1000), 900);
        assert_eq!(fit(50, 2000, 0, 1000), 0);
    }
}
