use tauri_winrt_notification::Toast;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const APP_ID: &str = "KnausDev.SshTunnelManager";

/// Windows shows a notification only for an app it knows by name.
pub fn register() -> std::io::Result<()> {
    let path = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
    key.set_value("DisplayName", &"SSH Tunnel Manager")
}

pub fn show(title: &str, text: &str, clicked: impl Fn() + Send + 'static) {
    let result = Toast::new(APP_ID)
        .title(title)
        .text1(text)
        .on_activated(move |_| {
            clicked();
            Ok(())
        })
        .show();
    if let Err(e) = result {
        tracing::warn!("can't show a notification: {e}");
    }
}
