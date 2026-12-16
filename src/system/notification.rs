use tauri_winrt_notification::Toast;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use super::package;

/// Outside the package, Windows knows the app by this name.
const APP_ID: &str = "KnausDev.SshTunnelManager";

/// Windows shows a notification only for an app it knows by name. The package
/// gives the app its name.
pub fn register() -> std::io::Result<()> {
    if package::family_name().is_some() {
        return Ok(());
    }
    let path = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
    key.set_value("DisplayName", &"Burrow SSH")
}

pub fn show(title: &str, text: &str, clicked: impl Fn() + Send + 'static) {
    let app_id = package::app_id().unwrap_or_else(|| APP_ID.to_owned());
    let result = Toast::new(&app_id)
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
