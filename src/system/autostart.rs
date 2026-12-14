//! Start with Windows, through the user's own `Run` key.

use std::{env, io};

use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "SshTunnelManager";

/// Starts the app without opening its window.
pub const HIDDEN: &str = "--hidden";

pub fn is_on() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(NAME))
        .is_ok()
}

pub fn set(on: bool) -> io::Result<()> {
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
