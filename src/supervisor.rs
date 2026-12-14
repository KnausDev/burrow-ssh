//! Keeps one tunnel alive.
//!
//! Each running tunnel has a thread that owns its ssh process. The thread gets
//! everything through one channel and reports through another, so there is no
//! shared state to lock.

use std::{
    fmt,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{ChildStderr, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::{
    askpass::{self, Prompt},
    config::Tunnel,
    job::Job,
    ssh::{self, Failure, Signal},
    ssh_config,
};

const RETRY_SECONDS: [u64; 5] = [2, 5, 10, 30, 60];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    /// The local port is listening. `warning` says why the destination behind
    /// it did not answer the last time something connected.
    On {
        warning: Option<String>,
    },
    Reconnecting {
        reason: Failure,
        retry_in: Duration,
    },
    /// Stopped, and only the user can fix it.
    Failed(Failure),
}

/// A state in one colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Light {
    Off,
    Waiting,
    On,
    /// The tunnel is up, but the service behind it did not answer.
    Warning,
    Failed,
}

impl Status {
    pub fn light(&self) -> Light {
        match self {
            Self::Off => Light::Off,
            Self::Connecting | Self::Reconnecting { .. } => Light::Waiting,
            Self::On { warning: None } => Light::On,
            Self::On { warning: Some(_) } => Light::Warning,
            Self::Failed(_) => Light::Failed,
        }
    }

    /// Is the switch on? A failed tunnel counts as off, so a click tries again.
    pub fn is_active(&self) -> bool {
        !matches!(self, Self::Off | Self::Failed(_))
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("Off"),
            Self::Connecting => f.write_str("Connecting"),
            Self::On { warning: None } => f.write_str("On"),
            Self::On {
                warning: Some(reason),
            } => write!(f, "On, destination: {reason}"),
            Self::Reconnecting { reason, .. } => write!(f, "{reason}, retrying"),
            Self::Failed(reason) => reason.fmt(f),
        }
    }
}

/// The files a tunnel needs.
#[derive(Debug, Clone)]
pub struct Paths {
    pub ssh: PathBuf,
    /// Our own executable, which ssh runs to ask for a password.
    pub askpass: PathBuf,
    /// The user's `~/.ssh/config`.
    pub ssh_config: PathBuf,
}

enum Message {
    Stop,
    Line(String),
    OutputClosed,
}

/// A running tunnel. Dropping it closes the tunnel.
pub struct Supervisor {
    inbox: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl Supervisor {
    pub fn start(
        tunnel: Tunnel,
        paths: Paths,
        prompt: Prompt,
        on_status: impl Fn(Status) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (inbox, messages) = mpsc::channel();
        let worker = Worker {
            tunnel,
            paths,
            on_status,
            messages,
            inbox: inbox.clone(),
        };
        let thread = thread::Builder::new()
            .name("tunnel".to_owned())
            .spawn(move || worker.run(prompt))?;
        Ok(Self {
            inbox,
            thread: Some(thread),
        })
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        // Both only fail when the thread is already gone.
        let _ = self.inbox.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Outcome {
    Stopped,
    Ended { failure: Failure, was_on: bool },
}

struct Worker<F> {
    tunnel: Tunnel,
    paths: Paths,
    on_status: F,
    messages: Receiver<Message>,
    inbox: Sender<Message>,
}

impl<F: Fn(Status)> Worker<F> {
    fn run(self, first_prompt: Prompt) {
        let mut prompt = first_prompt;
        let mut ever_on = false;
        let mut attempt = 0;
        loop {
            self.report(Status::Connecting);
            let (failure, was_on) = match self.connect(prompt) {
                Outcome::Stopped => break,
                Outcome::Ended { failure, was_on } => (failure, was_on),
            };
            if was_on {
                ever_on = true;
                attempt = 0;
            }
            // An unknown error on the first try is most likely a mistake in the
            // configuration, which no number of retries will fix.
            let hopeless = matches!(failure, Failure::Other(_)) && !ever_on;
            if failure.needs_user() || hopeless {
                self.report(Status::Failed(failure));
                return;
            }

            let seconds = RETRY_SECONDS[attempt.min(RETRY_SECONDS.len() - 1)];
            let retry_in = Duration::from_secs(seconds);
            attempt += 1;
            self.report(Status::Reconnecting {
                reason: failure,
                retry_in,
            });
            match self.messages.recv_timeout(retry_in) {
                Err(RecvTimeoutError::Timeout) => {}
                // Nothing but Stop can arrive while no process is running.
                Ok(_) | Err(RecvTimeoutError::Disconnected) => break,
            }
            // The user may be away. Don't open dialogs on our own.
            prompt = Prompt::SavedOnly;
        }
        self.report(Status::Off);
    }

    /// Runs ssh once, until it ends or the user stops the tunnel.
    fn connect(&self, prompt: Prompt) -> Outcome {
        let failed = |message: String| Outcome::Ended {
            failure: Failure::Other(message),
            was_on: false,
        };

        let hosts = ssh_config::load(&self.paths.ssh_config);
        let mut command = Command::new(&self.paths.ssh);
        command
            .args(ssh::arguments(&self.tunnel, &hosts))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0);
        askpass::configure(&mut command, &self.paths.askpass, prompt);

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return failed(format!("Can't start ssh: {e}")),
        };
        let job = match Job::containing(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return failed(format!("Can't supervise ssh: {e}"));
            }
        };
        let reader = child.stderr.take().map(|output| {
            let inbox = self.inbox.clone();
            thread::spawn(move || forward_lines(output, &inbox))
        });

        let outcome = self.watch();

        // Ends ssh and its jump processes. That closes their output, so the
        // reader finishes as well.
        drop(job);
        let _ = child.wait();
        if let Some(reader) = reader {
            let _ = reader.join();
        }
        // Whatever this process still said must not be read as the next one's
        // output. A Stop among it still counts.
        let stopped = self.messages.try_iter().any(|m| matches!(m, Message::Stop));
        if stopped { Outcome::Stopped } else { outcome }
    }

    fn watch(&self) -> Outcome {
        let mut binding = false;
        let mut was_on = false;
        let mut failure: Option<Failure> = None;
        let mut last_line = None;
        loop {
            let line = match self.messages.recv() {
                Ok(Message::Line(line)) => line,
                Ok(Message::Stop) | Err(_) => return Outcome::Stopped,
                Ok(Message::OutputClosed) => break,
            };
            match ssh::interpret(&line, self.tunnel.local_port) {
                Some(Signal::Binding) => binding = true,
                Some(Signal::SessionOpen) if binding && !was_on => {
                    was_on = true;
                    self.report(Status::On { warning: None });
                }
                Some(Signal::DestinationFailed(reason)) if was_on => {
                    self.report(Status::On {
                        warning: Some(reason),
                    });
                }
                // Before the tunnel is up, the only destination is the next host.
                Some(Signal::DestinationFailed(reason)) => {
                    let reason = format!("Next host: {reason}");
                    failure.get_or_insert(Failure::Network(reason));
                }
                // The first cause wins, because ssh follows it with generic
                // lines about the closed connection. One that needs the user
                // matters more.
                Some(Signal::Failed(new)) => {
                    if failure
                        .as_ref()
                        .is_none_or(|old| !old.needs_user() && new.needs_user())
                    {
                        failure = Some(new);
                    }
                }
                Some(Signal::SessionOpen) | None => {}
            }
            if !line.starts_with("debug1: ") {
                tracing::info!(tunnel = %self.tunnel.name, "{line}");
                // With -v ssh also reports progress, which explains no failure.
                let is_progress = ["Authenticated to ", "OpenSSH_", "Transferred: "]
                    .iter()
                    .any(|start| line.starts_with(start));
                if !is_progress {
                    last_line = Some(line);
                }
            }
        }
        let failure = failure
            .or_else(|| last_line.map(Failure::Other))
            .unwrap_or_else(|| Failure::Network("Connection lost".to_owned()));
        Outcome::Ended { failure, was_on }
    }

    fn report(&self, status: Status) {
        tracing::info!(tunnel = %self.tunnel.name, ?status, "status");
        (self.on_status)(status);
    }
}

fn forward_lines(output: ChildStderr, inbox: &Sender<Message>) {
    let mut reader = BufReader::new(output);
    let mut buffer = Vec::new();
    // Bytes, not `lines()`: ssh may print text that is not UTF-8.
    while matches!(reader.read_until(b'\n', &mut buffer), Ok(n) if n > 0) {
        let line = String::from_utf8_lossy(&buffer).trim_end().to_owned();
        if inbox.send(Message::Line(line)).is_err() {
            return;
        }
        buffer.clear();
    }
    let _ = inbox.send(Message::OutputClosed);
}
