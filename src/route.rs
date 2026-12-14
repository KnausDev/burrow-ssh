//! The stops of a tunnel from this computer to the destination, for showing.

use crate::{
    config::{Hop, Tunnel},
    ssh_config::Host,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Computer,
    Server,
    Web,
    Database,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// What connects it to the stop before. The first one has nothing there.
    pub link: Option<&'static str>,
    pub label: String,
    pub address: String,
    pub kind: Kind,
}

/// `hosts` gives known servers their names and addresses.
pub fn of(tunnel: &Tunnel, hosts: &[Host]) -> Vec<Stop> {
    let via: Vec<_> = tunnel.via.iter().map(Hop::as_str).collect();
    let (local_port, port) = (tunnel.local_port.to_string(), tunnel.to.port.to_string());
    stops(&local_port, &via, &tunnel.to.host, &port, hosts)
}

/// Takes plain text, so that a half-filled form has a route too.
pub fn stops(local_port: &str, via: &[&str], host: &str, port: &str, hosts: &[Host]) -> Vec<Stop> {
    let mut stops = vec![Stop {
        link: None,
        label: "My PC".to_owned(),
        address: match local_port {
            "" => "localhost".to_owned(),
            port => format!("localhost:{port}"),
        },
        kind: Kind::Computer,
    }];
    stops.extend(via.iter().map(|&hop| {
        let known = hosts.iter().find(|host| host.alias == hop);
        let (label, address) = match known.and_then(|host| host.address.as_deref()) {
            Some(address) => (hop, address),
            None => ("Jump host", hop),
        };
        Stop {
            link: Some("SSH"),
            label: label.to_owned(),
            address: address.to_owned(),
            kind: Kind::Server,
        }
    }));
    let known = hosts
        .iter()
        .find(|known| known.alias == host || known.address.as_deref() == Some(host));
    let address = known
        .and_then(|known| known.address.as_deref())
        .unwrap_or(host);
    stops.push(Stop {
        // After jump hosts the last part is not inside SSH: the last of them
        // opens it.
        link: Some(if via.is_empty() { "SSH" } else { "forward" }),
        label: known.map_or("Destination", |known| &known.alias).to_owned(),
        address: match (address, port) {
            ("", "") => "Not set".to_owned(),
            (address, port) => format!("{address}:{port}"),
        },
        kind: match port {
            "80" | "443" | "3000" | "8000" | "8080" | "8443" => Kind::Web,
            "3306" | "5432" | "6379" | "27017" => Kind::Database,
            _ => Kind::Server,
        },
    });
    stops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hosts_show_their_name_and_address() {
        let hosts = [Host {
            alias: "bastion".into(),
            address: Some("bastion.example.com".into()),
        }];
        let stops = stops("1", &["bastion", "me@inner"], "db", "5432", &hosts);
        let shown: Vec<_> = stops
            .iter()
            .map(|stop| (stop.link, stop.label.as_str(), stop.address.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (None, "My PC", "localhost:1"),
                (Some("SSH"), "bastion", "bastion.example.com"),
                (Some("SSH"), "Jump host", "me@inner"),
                (Some("forward"), "Destination", "db:5432"),
            ]
        );
    }
}
