//! What we tell `ssh.exe`, and what its output means.

use thiserror::Error;

use crate::{
    config::{Destination, Hop, Tunnel},
    ssh_config::Host,
};

/// Arguments that open `tunnel` and nothing else. `hosts` are the ones from
/// `~/.ssh/config`.
pub fn arguments(tunnel: &Tunnel, hosts: &[Host]) -> Vec<String> {
    let mut args: Vec<String> = [
        "-N", // no remote command
        "-T", // no terminal
        "-v", // the only way to learn that the forward is up
        "-o",
        "ExitOnForwardFailure=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "-o",
        "NumberOfPasswordPrompts=1",
    ]
    .map(str::to_owned)
    .into();

    let host = tunnel.to.host.as_str();
    let (forward_to, server) = match tunnel.via.split_last() {
        Some((last, jumps)) => {
            if !jumps.is_empty() {
                let chain: Vec<_> = jumps.iter().map(Hop::as_str).collect();
                args.push("-J".to_owned());
                args.push(chain.join(","));
            }
            // The last hop doesn't know the aliases of this computer.
            let address = hosts
                .iter()
                .find(|known| known.alias == host)
                .and_then(|known| known.address.as_deref())
                .unwrap_or(host);
            let to = Destination {
                host: address.to_owned(),
                port: tunnel.to.port,
            };
            (to.to_string(), target(last))
        }
        None => {
            // Through the alias ssh also finds the user, key and port to use.
            let server = hosts
                .iter()
                .find(|known| known.address.as_deref() == Some(host))
                .map_or(host, |known| &known.alias);
            (format!("localhost:{}", tunnel.to.port), server.to_owned())
        }
    };
    args.push("-L".to_owned());
    args.push(format!("127.0.0.1:{}:{forward_to}", tunnel.local_port));
    args.push(server);
    args
}

/// `ssh host:22` is not valid on its own, unlike in `-J`, so a hop with a port
/// is written as a URI.
fn target(hop: &Hop) -> String {
    let hop = hop.as_str();
    let host = hop.rsplit_once('@').map_or(hop, |(_, host)| host);
    let has_port = host
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    if has_port {
        format!("ssh://{hop}")
    } else {
        hop.to_owned()
    }
}

/// Why a connection ended. The text is what the user sees.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Failure {
    #[error("Port {0} is in use")]
    PortInUse(u16),
    #[error("Password needed")]
    PasswordNeeded,
    #[error("Access denied")]
    AccessDenied,
    #[error("Server identity is not confirmed")]
    UnknownHostKey,
    #[error("Server identity has changed")]
    ChangedHostKey,
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Other(String),
}

impl Failure {
    /// Trying again can't help until the user does something.
    pub fn needs_user(&self) -> bool {
        !matches!(self, Self::Network(_) | Self::Other(_))
    }
}

/// A line of ssh output that matters to us.
#[derive(Debug, PartialEq, Eq)]
pub enum Signal {
    /// ssh is about to open the local port. It may still fail.
    Binding,
    /// The session runs. After `Binding` this means the port is open. On its
    /// own it comes from a jump host, whose output is mixed into ours.
    SessionOpen,
    /// The tunnel is up, but the last hop can't reach the destination.
    DestinationFailed(String),
    Failed(Failure),
}

/// Printed by our askpass helper when it has no password and may not ask.
pub const PASSWORD_NEEDED: &str = "ssh-tunnel-manager: password needed";

pub fn interpret(line: &str, local_port: u16) -> Option<Signal> {
    let line = line.trim();
    if let Some(debug) = line.strip_prefix("debug1: ") {
        return if debug.starts_with("Local forwarding listening on ") {
            Some(Signal::Binding)
        } else if debug.starts_with("Entering interactive session") {
            Some(Signal::SessionOpen)
        } else {
            None
        };
    }
    if line.starts_with("channel ") && line.contains("open failed") {
        let reason = line.rsplit(": ").next().unwrap_or(line);
        return Some(Signal::DestinationFailed(reason.to_owned()));
    }

    let has = |needle: &str| line.contains(needle);
    // Windows reports a taken port as "Permission denied", so this comes before
    // the check for a refused login.
    let port_taken = line.starts_with("bind [")
        || has("cannot listen to port")
        || has("Could not request local forwarding");
    let failure = if port_taken {
        Failure::PortInUse(local_port)
    } else if has(PASSWORD_NEEDED) {
        Failure::PasswordNeeded
    } else if has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        Failure::ChangedHostKey
    } else if has("Host key verification failed") {
        Failure::UnknownHostKey
    } else if has("Permission denied") || has("Too many authentication failures") {
        Failure::AccessDenied
    } else if has("Could not resolve hostname") {
        Failure::Network("Host not found".to_owned())
    } else if has("timed out") || has("not responding") {
        Failure::Network("Connection timed out".to_owned())
    } else if has("Connection refused") {
        Failure::Network("Connection refused".to_owned())
    } else if has("Connection reset") || has("Connection closed") || has("unreachable") {
        Failure::Network("Connection lost".to_owned())
    } else {
        return None;
    };
    Some(Signal::Failed(failure))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel(via: &[&str]) -> Tunnel {
        Tunnel {
            name: "t".into(),
            local_port: 15432,
            via: via.iter().map(|hop| hop.parse().unwrap()).collect(),
            to: "db.example.com:5432".parse().unwrap(),
        }
    }

    #[test]
    fn single_hop_has_no_jump() {
        let args = arguments(&tunnel(&["bastion"]), &[]);
        assert!(!args.contains(&"-J".to_owned()));
        assert!(args.ends_with(&[
            "-L".into(),
            "127.0.0.1:15432:db.example.com:5432".into(),
            "bastion".into()
        ]));
    }

    #[test]
    fn hops_before_the_last_become_jumps() {
        let args = arguments(&tunnel(&["bastion", "a@b:2222", "c@d:22"]), &[]);
        assert!(args.ends_with(&[
            "-J".into(),
            "bastion,a@b:2222".into(),
            "-L".into(),
            "127.0.0.1:15432:db.example.com:5432".into(),
            "ssh://c@d:22".into()
        ]));
    }

    #[test]
    fn known_hosts_work_by_alias_and_by_address() {
        let hosts = [Host {
            alias: "db".into(),
            address: Some("db.example.com".into()),
        }];
        for name in ["db", "db.example.com"] {
            let mut tunnel = tunnel(&[]);
            tunnel.to.host = name.into();
            // Directly: log in as the config says, then stay on that server.
            let args = arguments(&tunnel, &hosts);
            assert!(args.ends_with(&["127.0.0.1:15432:localhost:5432".into(), "db".into()]));

            tunnel.via = vec!["bastion".parse().unwrap()];
            let args = arguments(&tunnel, &hosts);
            assert!(args.ends_with(&[
                "127.0.0.1:15432:db.example.com:5432".into(),
                "bastion".into()
            ]));
        }
    }

    #[test]
    fn recognises_output() {
        let read = |line| interpret(line, 15432);
        assert_eq!(
            read("debug1: Local forwarding listening on 127.0.0.1 port 15432."),
            Some(Signal::Binding)
        );
        assert_eq!(
            read("bind [127.0.0.1]:15432: Permission denied"),
            Some(Signal::Failed(Failure::PortInUse(15432)))
        );
        assert_eq!(
            read("bob@host: Permission denied (publickey,password)."),
            Some(Signal::Failed(Failure::AccessDenied))
        );
        assert_eq!(
            read("channel 2: open failed: connect failed: Connection refused"),
            Some(Signal::DestinationFailed("Connection refused".into()))
        );
        assert_eq!(read("debug1: Connection refused by nobody"), None);
    }
}
