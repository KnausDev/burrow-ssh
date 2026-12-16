//! Running from the MSIX package, as installed from the Microsoft Store.
//!
//! There Windows keeps the app's registry changes to itself, so starting with
//! Windows and notifications go through the package instead.

use windows::{
    ApplicationModel::{Activation::ActivationKind, AppInstance},
    Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        Storage::Packaging::Appx::GetCurrentPackageFamilyName,
    },
    core::PWSTR,
};

/// The id of the app in `AppxManifest.xml`.
const APP: &str = "App";

/// The name of our package, if the app runs from it.
pub fn family_name() -> Option<String> {
    let mut length = 0;
    // SAFETY: with no buffer Windows only reports the length it needs.
    let result = unsafe { GetCurrentPackageFamilyName(&mut length, None) };
    if result != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    let mut name = vec![0u16; length as usize];
    // SAFETY: the buffer has the length that Windows asked for.
    let result =
        unsafe { GetCurrentPackageFamilyName(&mut length, Some(PWSTR(name.as_mut_ptr()))) };
    result.is_ok().then(|| {
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end])
    })
}

/// Windows started the app because it starts with Windows.
pub fn started_with_windows() -> bool {
    family_name().is_some()
        && AppInstance::GetActivatedEventArgs()
            .and_then(|args| args.Kind())
            .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

/// How Windows knows the app, also for its notifications.
pub fn app_id() -> Option<String> {
    family_name().map(|family| format!("{family}!{APP}"))
}
