//! Lets other programs of the same user see and switch the tunnels.
//!
//! The running app serves a named pipe. A client opens it, writes one
//! [`Command`] as a line of JSON, and for [`Command::Watch`] then reads a
//! [`Snapshot`] per line, the first one at once. Each connection goes one way
//! at a time, because Windows doesn't let a plain pipe handle read and write
//! at once.

use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{
            ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
        },
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        },
    },
    core::{HRESULT, HSTRING, w},
};

use crate::{
    config::Tunnel,
    manager::Manager,
    supervisor::{Light, Status},
};

const PIPE: &str = if cfg!(test) {
    r"\\.\pipe\KnausDev.SshTunnelManager.Test"
} else if cfg!(debug_assertions) {
    // Doesn't meet the copy that is in daily use.
    r"\\.\pipe\KnausDev.SshTunnelManager.Debug"
} else {
    r"\\.\pipe\KnausDev.SshTunnelManager"
};
/// Longer than any command, so that nobody can fill our memory.
const MAX_COMMAND: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Watch,
    /// Says what the user wants, not "the opposite of now": the app may have
    /// just started and turned the tunnel on by itself.
    Switch {
        name: String,
        on: bool,
    },
    StopAll,
    /// Open the window next to the tray.
    Show,
    /// Open the window at the mouse pointer, or close it.
    ToggleAtPointer,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub tunnels: Vec<TunnelInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelInfo {
    pub name: String,
    pub local_port: u16,
    pub via: Vec<String>,
    pub to: String,
    pub light: Light,
    /// Is the switch on?
    pub active: bool,
    /// The state in words.
    pub status: String,
}

impl Snapshot {
    pub fn of(manager: &Manager) -> Self {
        let tunnels = manager.tunnels().iter();
        Self {
            tunnels: tunnels
                .map(|tunnel| TunnelInfo::new(tunnel, manager.status(&tunnel.name)))
                .collect(),
        }
    }
}

impl TunnelInfo {
    pub fn new(tunnel: &Tunnel, status: &Status) -> Self {
        let via = tunnel.via.iter().map(|hop| hop.as_str().to_owned());
        Self {
            name: tunnel.name.clone(),
            local_port: tunnel.local_port,
            via: via.collect(),
            to: tunnel.to.to_string(),
            light: status.light(),
            active: status.is_active(),
            status: status.to_string(),
        }
    }
}

/// The app's side of the pipe.
pub struct Server {
    hub: Sender<ToHub>,
}

enum ToHub {
    Publish(Snapshot),
    Watcher(Sender<Snapshot>),
}

impl Server {
    /// Commands other than [`Command::Watch`] go to `on_command`.
    pub fn start(on_command: impl Fn(Command) + Send + Sync + 'static) -> io::Result<Self> {
        let first = create_pipe(true)?;
        let (hub, inbox) = mpsc::channel();
        thread::spawn(move || run_hub(&inbox));
        let to_hub = hub.clone();
        thread::spawn(move || {
            if let Err(e) = accept(first, &to_hub, &Arc::new(on_command)) {
                tracing::warn!("other programs can't connect any more: {e}");
            }
        });
        Ok(Self { hub })
    }

    /// Tells everyone who watches, unless nothing changed.
    pub fn publish(&self, snapshot: Snapshot) {
        // Fails only while the app is shutting down.
        let _ = self.hub.send(ToHub::Publish(snapshot));
    }
}

/// Remembers the latest snapshot and passes changes to all watchers.
fn run_hub(inbox: &Receiver<ToHub>) {
    let mut latest = Snapshot::default();
    let mut watchers: Vec<Sender<Snapshot>> = Vec::new();
    for message in inbox {
        match message {
            ToHub::Publish(snapshot) if snapshot != latest => {
                watchers.retain(|watcher| watcher.send(snapshot.clone()).is_ok());
                latest = snapshot;
            }
            ToHub::Publish(_) => {}
            ToHub::Watcher(watcher) => {
                if watcher.send(latest.clone()).is_ok() {
                    watchers.push(watcher);
                }
            }
        }
    }
}

fn accept<F>(first: File, hub: &Sender<ToHub>, on_command: &Arc<F>) -> io::Result<()>
where
    F: Fn(Command) + Send + Sync + 'static,
{
    let mut pipe = first;
    loop {
        // SAFETY: `pipe` is an open pipe handle for the whole call.
        let connected = unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) };
        // The next client needs its own instance, ready before we serve this one.
        let client = std::mem::replace(&mut pipe, create_pipe(false)?);
        let is_connected = connected.is_ok()
            || connected.is_err_and(|e| e.code() == HRESULT::from(ERROR_PIPE_CONNECTED));
        if !is_connected {
            continue;
        }
        let (hub, on_command) = (hub.clone(), on_command.clone());
        thread::spawn(move || {
            // An error means that the client is gone, which is its own business.
            if let Err(e) = serve(client, &hub, &*on_command) {
                tracing::debug!("client: {e}");
            }
        });
    }
}

fn serve(client: File, hub: &Sender<ToHub>, on_command: &dyn Fn(Command)) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new((&client).take(MAX_COMMAND)).read_line(&mut line)?;
    let command = serde_json::from_str(&line)?;
    if command != Command::Watch {
        on_command(command);
        return Ok(());
    }
    let (sender, snapshots) = mpsc::channel();
    if hub.send(ToHub::Watcher(sender)).is_ok() {
        for snapshot in snapshots {
            write_line(&client, &snapshot)?;
        }
    }
    Ok(())
}

fn write_line(mut pipe: &File, value: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    pipe.write_all(&line)
}

/// Only the user who runs the app may open the pipe, and only from this
/// computer.
fn create_pipe(first: bool) -> io::Result<File> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut access = PIPE_ACCESS_DUPLEX;
    if first {
        // Fails if another program has already taken the name.
        access |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: `descriptor` is filled by the first call and freed once, after
    // the last use. The new handle gets `OwnedHandle` as its only owner.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            // Full access for the owner, nothing for anybody else.
            w!("D:P(A;;GA;;;OW)"),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            &HSTRING::from(PIPE),
            access,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            MAX_COMMAND as u32,
            MAX_COMMAND as u32,
            0,
            Some(&security),
        );
        let error = io::Error::last_os_error();
        LocalFree(Some(HLOCAL(descriptor.0)));
        if pipe == INVALID_HANDLE_VALUE {
            return Err(error);
        }
        Ok(OwnedHandle::from_raw_handle(pipe.0).into())
    }
}

/// Sends a command to the running app.
pub fn send(command: &Command) -> io::Result<()> {
    write_line(&connect()?, command)
}

/// What the app reports, until it ends.
pub fn watch() -> io::Result<impl Iterator<Item = Snapshot>> {
    let pipe = connect()?;
    write_line(&pipe, &Command::Watch)?;
    Ok(BufReader::new(pipe)
        .lines()
        .map_while(Result::ok)
        .map_while(|line| serde_json::from_str(&line).ok()))
}

/// Fails with `NotFound` when the app is not running.
fn connect() -> io::Result<File> {
    let mut attempts = 0;
    loop {
        match OpenOptions::new().read(true).write(true).open(PIPE) {
            // Another client has just taken the free instance.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && attempts < 20 => {
                attempts += 1;
                thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(name: &str) -> Snapshot {
        Snapshot {
            tunnels: vec![TunnelInfo {
                name: name.into(),
                local_port: 5432,
                via: vec!["bastion".into()],
                to: "db:5432".into(),
                light: Light::On,
                active: true,
                status: "On".into(),
            }],
        }
    }

    #[test]
    fn clients_send_commands_and_see_changes() {
        let (sender, commands) = mpsc::channel();
        let server = Server::start(move |command| sender.send(command).unwrap()).unwrap();
        server.publish(snapshot("first"));

        let mut early = watch().unwrap();
        // It may have connected before the first snapshot was published.
        while early.next().unwrap() != snapshot("first") {}
        let mut late = watch().unwrap();
        assert_eq!(late.next(), Some(snapshot("first")));

        server.publish(snapshot("first"));
        server.publish(snapshot("second"));
        assert_eq!(early.next(), Some(snapshot("second")));
        assert_eq!(late.next(), Some(snapshot("second")));

        let command = Command::Switch {
            name: "first".into(),
            on: true,
        };
        send(&command).unwrap();
        assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(command));
    }
}
