//! Where files are.

use std::{
    env,
    path::{Path, PathBuf},
};

use anyhow::Context;

fn home() -> anyhow::Result<PathBuf> {
    env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .context("USERPROFILE is not set")
}

/// `SSH_TUNNEL_MANAGER_DIR` points the app at different data, for testing.
pub fn data() -> anyhow::Result<PathBuf> {
    if let Some(dir) = env::var_os("SSH_TUNNEL_MANAGER_DIR") {
        return Ok(dir.into());
    }
    Ok(home()?.join(".config").join("ssh-tunnel-manager"))
}

pub fn tunnels(data: &Path) -> PathBuf {
    data.join("tunnels.toml")
}

pub fn log(data: &Path) -> PathBuf {
    data.join("log")
}

pub fn ssh_config() -> anyhow::Result<PathBuf> {
    Ok(home()?.join(".ssh").join("config"))
}

/// The ssh that comes with Windows. Another one from PATH, such as Git's,
/// reads paths and runs askpass differently.
pub fn ssh() -> PathBuf {
    let windows = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&windows).join(r"System32\OpenSSH\ssh.exe")
}

/// Holds the path of the app, so that other programs can start it.
pub fn app_path(data: &Path) -> PathBuf {
    data.join("app-path")
}
