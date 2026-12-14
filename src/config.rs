//! The app's own `tunnels.toml`.

use std::{
    collections::HashSet,
    fmt, fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("can't access {path}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is not valid")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("can't write the configuration as TOML")]
    Serialize(#[from] toml::ser::Error),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, rename = "tunnel")]
    pub tunnels: Vec<Tunnel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tunnel {
    pub name: String,
    pub local_port: u16,
    /// SSH hosts in the order they are passed through. The last one opens the
    /// connection to `to`. Without any, we log in to the destination itself.
    #[serde(default)]
    pub via: Vec<Hop>,
    /// The destination as the last hop sees it, or an alias from
    /// `~/.ssh/config`. Without hops it may name a user: `user@host:port`.
    pub to: Destination,
}

impl Config {
    /// A missing file is an empty configuration, not an error.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(io_error(path, source)),
        };
        let config: Self = toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source: Box::new(source),
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Writes to a temporary file first, so a crash can't leave half a file.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        self.validate()?;
        let text = toml::to_string_pretty(self)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
        }
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, text).map_err(|e| io_error(&temporary, e))?;
        fs::rename(&temporary, path).map_err(|e| io_error(path, e))
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let mut names = HashSet::new();
        for tunnel in &self.tunnels {
            let name = tunnel.name.as_str();
            let problem = if name.trim().is_empty() {
                "a tunnel has no name".to_owned()
            } else if !names.insert(name) {
                format!("two tunnels are called \"{name}\"")
            } else if tunnel.to.host.contains('@') && !tunnel.via.is_empty() {
                format!("\"{name}\" has a user in the destination, which only SSH hosts have")
            } else if tunnel.local_port == 0 {
                format!("\"{name}\" needs a local port")
            } else {
                continue;
            };
            return Err(ConfigError::Invalid(problem));
        }
        Ok(())
    }
}

fn io_error(path: &Path, source: io::Error) -> ConfigError {
    ConfigError::Io {
        path: path.to_owned(),
        source,
    }
}

/// ssh would read a leading `-` as an option, and it passes jump hosts through
/// a shell, so only a narrow set of characters is accepted.
fn is_safe(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && !host.contains("@-")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._@:[]".contains(c))
}

/// An SSH host: an alias from `~/.ssh/config` or `[user@]host[:port]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hop(String);

impl FromStr for Hop {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if !is_safe(s) {
            return Err(ConfigError::Invalid(format!("\"{s}\" is not an SSH host")));
        }
        Ok(Self(s.to_owned()))
    }
}

impl Hop {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Destination {
    pub host: String,
    pub port: u16,
}

impl FromStr for Destination {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ConfigError::Invalid(format!("\"{s}\" is not host:port"));
        let (host, port) = s.rsplit_once(':').ok_or_else(invalid)?;
        let port = port.parse().map_err(|_| invalid())?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if port == 0 || !is_safe(host) {
            return Err(invalid());
        }
        Ok(Self {
            host: host.to_owned(),
            port,
        })
    }
}

impl fmt::Display for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

// Serde goes through these, so a value from the file passes the same checks as
// one typed into a form.
impl TryFrom<String> for Hop {
    type Error = ConfigError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Hop> for String {
    fn from(hop: Hop) -> Self {
        hop.0
    }
}

impl TryFrom<String> for Destination {
    type Error = ConfigError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Destination> for String {
    fn from(destination: Destination) -> Self {
        destination.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
        [[tunnel]]
        name = "staging"
        local_port = 18080
        via = ["bastion", "user@inner.example.com:2222"]
        to = "app.example.com:80"
    "#;

    #[test]
    fn survives_a_round_trip_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("tunnels.toml");
        let config: Config = toml::from_str(SAMPLE).unwrap();
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::load(&dir.path().join("none.toml")).unwrap();
        assert!(config.tunnels.is_empty());
    }

    #[test]
    fn rejects_hosts_that_ssh_or_a_shell_could_misread() {
        for bad in ["", "-oProxyCommand=calc", "a b", "a&calc", "x@-o", "a,b"] {
            assert!(bad.parse::<Hop>().is_err(), "{bad} was accepted");
            let destination = format!("{bad}:80").parse::<Destination>();
            assert!(destination.is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn parses_ipv6_destination() {
        let destination: Destination = "[fd00::1]:5432".parse().unwrap();
        assert_eq!(destination.host, "fd00::1");
        assert_eq!(destination.to_string(), "[fd00::1]:5432");
    }

    #[test]
    fn rejects_duplicate_names() {
        let mut config: Config = toml::from_str(SAMPLE).unwrap();
        config.tunnels.push(config.tunnels[0].clone());
        assert!(config.validate().is_err());
    }
}
