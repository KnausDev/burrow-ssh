//! Reads hosts from `~/.ssh/config`. The file is never written.

use std::{fs, path::Path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub alias: String,
    /// The address behind the alias, if the file gives one.
    pub address: Option<String>,
}

/// Hosts in file order. An unreadable file is the same as an empty one: the
/// list only offers suggestions.
pub fn load(path: &Path) -> Vec<Host> {
    fs::read_to_string(path)
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Leaves out patterns such as `*` or `!host`, which are not real hosts.
fn parse(text: &str) -> Vec<Host> {
    let mut hosts: Vec<Host> = Vec::new();
    // Hosts that the lines being read belong to.
    let mut current: Vec<usize> = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        let Some((keyword, value)) = line.split_once(|c: char| c.is_whitespace() || c == '=')
        else {
            continue;
        };
        let value = value.trim_start_matches([' ', '\t', '=']);
        let value = value.split('#').next().unwrap_or_default().trim();

        match keyword.to_ascii_lowercase().as_str() {
            "host" => {
                current.clear();
                for alias in value.split_whitespace().map(|word| word.trim_matches('"')) {
                    if alias.is_empty() || alias.contains(['*', '?', '!']) {
                        continue;
                    }
                    let known = hosts.iter().position(|host| host.alias == alias);
                    current.push(known.unwrap_or_else(|| {
                        hosts.push(Host {
                            alias: alias.to_owned(),
                            address: None,
                        });
                        hosts.len() - 1
                    }));
                }
            }
            "match" => current.clear(),
            "hostname" => {
                for &index in &current {
                    // ssh uses the first value it finds.
                    hosts[index]
                        .address
                        .get_or_insert_with(|| value.trim_matches('"').to_owned());
                }
            }
            _ => {}
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_hosts_and_skips_patterns() {
        let text = "# Host old\nHost bastion build\n  HostName 192.0.2.1\nhost=git\n\
                    Host *\n HostName 192.0.2.9\nHost *.lan !x\nHost bastion # again\n\
                    HostName 192.0.2.2\nMatch host bastion\nHostName 192.0.2.8\n";
        let found: Vec<_> = parse(text)
            .into_iter()
            .map(|host| (host.alias, host.address))
            .collect();
        let address = |text: &str| Some(text.to_owned());
        assert_eq!(
            found,
            [
                ("bastion".to_owned(), address("192.0.2.1")),
                ("build".to_owned(), address("192.0.2.1")),
                ("git".to_owned(), None),
            ]
        );
    }
}
