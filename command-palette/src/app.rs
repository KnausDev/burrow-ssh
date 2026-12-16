//! The connection to the app that runs the tunnels.

use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process, thread,
    time::Duration,
};

use anyhow::{Context, bail};
use ssh_tunnel_manager::{
    config::Config,
    folders,
    remote::{self, Command, Snapshot, TunnelInfo},
    supervisor::Status,
};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY, PROCESS_INFORMATION, STARTUPINFOEXW,
        UpdateProcThreadAttribute,
    },
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};
use windows_core::PWSTR;

/// `PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE`, which the
/// `windows` crate doesn't have.
static BREAKAWAY: u32 = 1;
/// Starts the app without its window.
const HIDDEN: &str = "--hidden";
const RETRY: Duration = Duration::from_secs(2);

/// Reports the state of the tunnels now and after every change, for ever.
pub fn follow(on_change: impl Fn(&Snapshot)) {
    loop {
        if let Ok(snapshots) = remote::watch() {
            for snapshot in snapshots {
                on_change(&snapshot);
            }
        }
        // The app is not running, so nothing is on.
        on_change(&configured());
        thread::sleep(RETRY);
    }
}

/// The tunnels from the configuration, all off.
fn configured() -> Snapshot {
    let config = folders::data()
        .ok()
        .and_then(|dir| Config::load(&folders::tunnels(&dir)).ok())
        .unwrap_or_default();
    let tunnels = config.tunnels.iter();
    Snapshot {
        tunnels: tunnels
            .map(|tunnel| TunnelInfo::new(tunnel, &Status::Off))
            .collect(),
    }
}

/// Passes a command to the app, and starts the app if needed.
pub fn send(command: Command) -> anyhow::Result<()> {
    // The app may have to show its window or ask for a password, and only the
    // program in use can hand over the focus. Without it they still open, just
    // behind other windows.
    // SAFETY: takes no pointers.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    match remote::send(&command) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        result => return result.context("Burrow SSH does not answer"),
    }
    match packaged() {
        Some(exe) => process::Command::new(&exe)
            .arg(HIDDEN)
            .spawn()
            .map(drop)
            .with_context(|| format!("Can't start {}", exe.display()))?,
        None => {
            let exe = installed()?;
            start(&exe).with_context(|| format!("Can't start {}", exe.display()))?;
        }
    }
    // Starting takes a moment, and Command Palette should not wait for it.
    thread::spawn(move || {
        for _ in 0..40 {
            thread::sleep(Duration::from_millis(250));
            if remote::send(&command).is_ok() {
                break;
            }
        }
    });
    Ok(())
}

/// In the package from the Microsoft Store the app is right next to us. Started
/// from here it stays in the package, which it needs.
fn packaged() -> Option<PathBuf> {
    let exe = env::current_exe()
        .ok()?
        .with_file_name("ssh-tunnel-manager.exe");
    exe.is_file().then_some(exe)
}

/// Otherwise the app writes down where it is every time it starts.
fn installed() -> anyhow::Result<PathBuf> {
    let path = fs::read_to_string(folders::app_path(&folders::data()?))
        .context("Start Burrow SSH once, then this will work")?;
    let path = PathBuf::from(path);
    if !path.is_file() {
        bail!("Burrow SSH is no longer at {}", path.display());
    }
    Ok(path)
}

/// Starts the app without its window and outside of our package. Inside, its
/// changes to the registry would be invisible to the rest of Windows.
fn start(exe: &Path) -> windows_core::Result<()> {
    let mut command_line: Vec<u16> = [u16::from(b'"')]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain(format!("\" {HIDDEN}\0").encode_utf16())
        .collect();
    let mut size = 0;
    // SAFETY: every pointer is to a local that outlives the calls, the list
    // has the size that Windows asked for, and both handles are closed once.
    unsafe {
        // Reports an error by design, only the size matters.
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
        // `usize` gives the list the alignment it needs.
        let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = list;
        let mut process = PROCESS_INFORMATION::default();
        let result = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY as usize,
            Some((&raw const BREAKAWAY).cast()),
            size_of_val(&BREAKAWAY),
            None,
            None,
        )
        .and_then(|()| {
            CreateProcessW(
                None,
                Some(PWSTR(command_line.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT,
                None,
                None,
                &startup.StartupInfo,
                &mut process,
            )
        });
        DeleteProcThreadAttributeList(list);
        result?;
        let _ = CloseHandle(process.hThread);
        let _ = CloseHandle(process.hProcess);
    }
    Ok(())
}
