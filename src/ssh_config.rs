//! Reads host aliases from `~/.ssh/config`. The file is never written.

/// Aliases in file order, without patterns such as `*` or `!host`.
pub fn aliases(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((keyword, rest)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else {
            continue;
        };
        if !keyword.eq_ignore_ascii_case("host") {
            continue;
        }
        let rest = rest.split('#').next().unwrap_or_default();
        for alias in rest.trim_start_matches([' ', '\t', '=']).split_whitespace() {
            let alias = alias.trim_matches('"');
            let is_pattern = alias.contains(['*', '?', '!']);
            if !is_pattern && !alias.is_empty() && !found.iter().any(|known| known == alias) {
                found.push(alias.to_owned());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_aliases_and_skips_patterns() {
        let text = "# Host old\nHost mac pve\n  HostName 192.168.1.21\nhost=forgejo\nHost *\nHost *.lan !x\nHost mac # again\nMatch host mac\n";
        assert_eq!(aliases(text), ["mac", "pve", "forgejo"]);
    }
}
