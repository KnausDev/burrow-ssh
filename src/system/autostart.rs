//! Start with Windows: through the package when the app runs from it,
//! otherwise through the user's own `Run` key.

use std::{env, io};

use windows::ApplicationModel::{StartupTask, StartupTaskState};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use super::package;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "SshTunnelManager";
/// The `TaskId` in `AppxManifest.xml`.
const TASK: &str = "Autostart";

/// Starts the app without opening its window.
pub const HIDDEN: &str = "--hidden";

pub fn is_on() -> bool {
    if package::family_name().is_some() {
        return task().and_then(|task| task.State()).is_ok_and(|state| {
            matches!(
                state,
                StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
            )
        });
    }
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(NAME))
        .is_ok()
}

pub fn set(on: bool) -> io::Result<()> {
    if package::family_name().is_some() {
        let task = task()?;
        if !on {
            return Ok(task.Disable()?);
        }
        return match task.RequestEnableAsync()?.join()? {
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
            StartupTaskState::DisabledByUser => Err(io::Error::other(
                "it was turned off in Windows settings, under Apps > Startup",
            )),
            _ => Err(io::Error::other("Windows does not allow it here")),
        };
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if on {
        let exe = env::current_exe()?;
        return key.set_value(NAME, &format!("\"{}\" {HIDDEN}", exe.display()));
    }
    match key.delete_value(NAME) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&TASK.into())?.join()
}
