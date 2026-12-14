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

    fn host(alias: &str, address: Option<&str>) -> Host {
        Host {
            alias: alias.to_owned(),
            address: address.map(str::to_owned),
        }
    }

    #[test]
    fn one_block_can_name_several_hosts() {
        let text = "
            Host bastion build
                HostName gate.example.com
            host=git
        ";
        assert_eq!(
            parse(text),
            [
                host("bastion", Some("gate.example.com")),
                host("build", Some("gate.example.com")),
                host("git", None),
            ]
        );
    }

    #[test]
    fn patterns_comments_and_match_blocks_are_not_hosts() {
        let text = "
            # Host old
            Host * !secret *.lan
                HostName pattern.example.com
            Host bastion # the way in
            Match host bastion
                HostName match.example.com
        ";
        assert_eq!(parse(text), [host("bastion", None)]);
    }

    #[test]
    fn the_first_address_wins() {
        let text = "
            Host bastion
                HostName first.example.com
            Host bastion
                HostName second.example.com
        ";
        assert_eq!(parse(text), [host("bastion", Some("first.example.com"))]);
    }
}
