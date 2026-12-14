//! The Windows password dialog and Credential Manager.

use std::{ffi::c_void, ptr, slice};

use anyhow::{Context, bail, ensure};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, ERROR_NOT_FOUND, ERROR_SUCCESS},
        Security::Credentials::{
            CRED_PACK_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
            CREDUI_INFOW, CREDUIWIN_CHECKBOX, CREDUIWIN_GENERIC, CREDUIWIN_IN_CRED_ONLY, CredFree,
            CredPackAuthenticationBufferW, CredReadW, CredUIPromptForWindowsCredentialsW,
            CredUnPackAuthenticationBufferW, CredWriteW,
        },
        System::Com::CoTaskMemFree,
        UI::WindowsAndMessaging::{
            IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
            MessageBoxW,
        },
    },
    core::{BOOL, HRESULT, HSTRING, PWSTR, w},
};

pub struct Entered {
    pub secret: String,
    pub save: bool,
}

fn target(question: &str) -> HSTRING {
    format!("ssh-tunnel-manager:{question}").into()
}

pub fn load(question: &str) -> anyhow::Result<Option<String>> {
    let mut found: *mut CREDENTIALW = ptr::null_mut();
    // SAFETY: on success Windows gives us a valid credential, which we copy
    // from and then free once.
    unsafe {
        if let Err(e) = CredReadW(&target(question), CRED_TYPE_GENERIC, None, &mut found) {
            if e.code() == HRESULT::from(ERROR_NOT_FOUND) {
                return Ok(None);
            }
            return Err(e).context("can't read the saved password");
        }
        let size = (*found).CredentialBlobSize as usize;
        let bytes = if size == 0 {
            Vec::new()
        } else {
            slice::from_raw_parts((*found).CredentialBlob, size).to_vec()
        };
        CredFree(found.cast());
        let secret = String::from_utf8(bytes).context("the saved password is damaged")?;
        Ok(Some(secret))
    }
}

pub fn save(question: &str, secret: &str) -> anyhow::Result<()> {
    let target = target(question);
    let user = HSTRING::from("ssh");
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        // The API takes mutable pointers but only reads through them.
        TargetName: PWSTR(target.as_ptr().cast_mut()),
        UserName: PWSTR(user.as_ptr().cast_mut()),
        CredentialBlobSize: u32::try_from(secret.len())?,
        CredentialBlob: secret.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: everything `credential` points to lives until the call returns.
    unsafe { CredWriteW(&credential, 0) }.context("can't save the password")
}

/// Shows the Windows password dialog. `None` means the user cancelled.
pub fn ask(question: &str, may_save: bool) -> anyhow::Result<Option<Entered>> {
    let message = HSTRING::from(question);
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        pszMessageText: windows::core::PCWSTR(message.as_ptr()),
        pszCaptionText: w!("SSH Tunnel Manager"),
        ..Default::default()
    };
    // The dialog always has a user name field. ssh already knows the user, so
    // the field is filled in and its value ignored.
    let filled = pack_user_name(&user_in(question))?;
    let mut flags = CREDUIWIN_GENERIC | CREDUIWIN_IN_CRED_ONLY;
    if may_save {
        // IN_CRED_ONLY can't be combined with the "remember me" box.
        flags = CREDUIWIN_GENERIC | CREDUIWIN_CHECKBOX;
    }

    let mut package = 0;
    let mut save = BOOL(0);
    let mut buffer: *mut c_void = ptr::null_mut();
    let mut size = 0;
    // SAFETY: all pointers are to live locals. Windows allocates `buffer`,
    // which `unpack_password` reads and we free below.
    let code = unsafe {
        CredUIPromptForWindowsCredentialsW(
            Some(&info),
            0,
            &mut package,
            Some(filled.as_ptr().cast()),
            filled.len() as u32,
            &mut buffer,
            &mut size,
            Some(&mut save),
            flags,
        )
    };
    if code == ERROR_CANCELLED.0 {
        return Ok(None);
    }
    ensure!(
        code == ERROR_SUCCESS.0,
        "the password dialog failed ({code})"
    );

    // SAFETY: `buffer` holds `size` bytes. It is wiped before it is freed, and
    // not used after that.
    let secret = unsafe {
        let secret = unpack_password(buffer, size);
        ptr::write_bytes(buffer.cast::<u8>(), 0, size as usize);
        CoTaskMemFree(Some(buffer));
        secret?
    };
    Ok(Some(Entered {
        secret,
        save: may_save && save.as_bool(),
    }))
}

/// `bob@host's password:` and `(bob@host) Password:` both name the user.
fn user_in(question: &str) -> String {
    question
        .split_whitespace()
        .find(|word| word.contains('@'))
        .map(|word| word.trim_matches(['(', ')', ':']).trim_end_matches("'s"))
        .unwrap_or("ssh")
        .to_owned()
}

fn pack_user_name(user: &str) -> anyhow::Result<Vec<u8>> {
    let user = HSTRING::from(user);
    let mut size = 0;
    // SAFETY: the first call only reports the size, the second fills a buffer
    // of that size.
    unsafe {
        let _ = CredPackAuthenticationBufferW(CRED_PACK_FLAGS(0), &user, w!(""), None, &mut size);
        let mut packed = vec![0; size as usize];
        CredPackAuthenticationBufferW(
            CRED_PACK_FLAGS(0),
            &user,
            w!(""),
            Some(packed.as_mut_ptr()),
            &mut size,
        )
        .context("can't prepare the password dialog")?;
        Ok(packed)
    }
}

/// # Safety
/// `buffer` must point to `size` readable bytes.
unsafe fn unpack_password(buffer: *const c_void, size: u32) -> anyhow::Result<String> {
    let mut user = [0_u16; 514];
    let mut password = [0_u16; 514];
    let mut user_len = user.len() as u32;
    let mut password_len = password.len() as u32;
    // SAFETY: the lengths match the arrays, the caller vouches for `buffer`.
    unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_FLAGS(0),
            buffer,
            size,
            Some(PWSTR(user.as_mut_ptr())),
            &mut user_len,
            None,
            None,
            Some(PWSTR(password.as_mut_ptr())),
            &mut password_len,
        )
    }
    .context("can't read the entered password")?;
    let end = password
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(password.len());
    let Ok(secret) = String::from_utf16(&password[..end]) else {
        bail!("the password has characters that can't be used");
    };
    Ok(secret)
}

pub fn confirm(question: &str) -> bool {
    // SAFETY: both strings live until the call returns.
    let choice = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(question),
            w!("SSH Tunnel Manager"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    choice == IDYES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_user_in_both_prompt_styles() {
        assert_eq!(user_in("bob@example.com's password:"), "bob@example.com");
        assert_eq!(user_in("(bob@host) Password:"), "bob@host");
        assert_eq!(user_in("Enter passphrase for key 'x':"), "ssh");
    }
}
