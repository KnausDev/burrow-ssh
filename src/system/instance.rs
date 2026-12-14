//! One running copy per user. Starting a second one shows the first.

use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    thread,
};

use anyhow::Context;
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    },
    core::w,
};

use super::let_dialogs_come_forward;

/// A named event. Creating it tells who was first, and later copies use it to
/// wake the first one.
pub struct Instance(OwnedHandle);

impl Instance {
    pub fn acquire() -> anyhow::Result<Option<Self>> {
        // A debug build can run next to the copy that is in daily use.
        let name = if cfg!(debug_assertions) {
            w!(r"Local\KnausDev.SshTunnelManager.Debug")
        } else {
            w!(r"Local\KnausDev.SshTunnelManager")
        };
        // SAFETY: the handle is fresh, so `OwnedHandle` is its only owner. The
        // last error is read right after the call that sets it.
        let (event, exists) = unsafe {
            let raw =
                CreateEventW(None, false, false, name).context("can't check for a running copy")?;
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            (OwnedHandle::from_raw_handle(raw.0), exists)
        };
        if !exists {
            return Ok(Some(Self(event)));
        }
        let_dialogs_come_forward();
        // SAFETY: `event` is an open event handle.
        unsafe { SetEvent(HANDLE(event.as_raw_handle())) }
            .context("can't show the running copy")?;
        Ok(None)
    }

    /// Calls `show` each time somebody starts the app again.
    pub fn on_second_start(self, show: impl Fn() + Send + 'static) {
        thread::spawn(move || {
            let instance = self;
            // SAFETY: the thread owns the handle for as long as it waits.
            while unsafe { WaitForSingleObject(HANDLE(instance.0.as_raw_handle()), INFINITE) }
                == WAIT_OBJECT_0
            {
                show();
            }
        });
    }
}
