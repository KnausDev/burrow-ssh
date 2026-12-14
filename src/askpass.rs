//! Answers ssh when it needs a password.
//!
//! ssh runs our executable with the question as its argument and reads the
//! answer from standard output. The question names the server, so with jump
//! hosts each one is asked for, and remembered, separately.

use std::{
    env,
    io::{self, Write},
    path::Path,
    process::Command,
};

use crate::{credentials, ssh::PASSWORD_NEEDED};

const MODE: &str = "SSH_TUNNEL_MANAGER_ASKPASS";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// Use a saved password, or ask for one.
    Ask,
    /// Ask even if a password is saved, because the saved one was refused.
    AskAgain,
    /// Never open a dialog: nobody may be at the computer.
    SavedOnly,
}

impl Prompt {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AskAgain => "ask-again",
            Self::SavedOnly => "saved-only",
        }
    }

    /// The mode ssh was started with, or `None` when a person started the app.
    pub fn from_env() -> Option<Self> {
        match env::var(MODE).ok()?.as_str() {
            "ask-again" => Some(Self::AskAgain),
            "saved-only" => Some(Self::SavedOnly),
            _ => Some(Self::Ask),
        }
    }
}

/// Makes ssh, and the ssh processes it starts for jump hosts, ask us.
pub fn configure(command: &mut Command, helper: &Path, prompt: Prompt) {
    command
        .env("SSH_ASKPASS", helper)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(MODE, prompt.as_str());
}

#[derive(Debug, PartialEq, Eq)]
enum Question {
    /// Is this the right server? Answered with yes or no.
    Confirm,
    /// A password or a key passphrase, which may be remembered.
    Secret,
    /// Anything else, such as a one-time code. Never remembered.
    Once,
}

fn classify(question: &str) -> Question {
    let lower = question.to_lowercase();
    if lower.contains("(yes/no") {
        Question::Confirm
    } else if lower.contains("one-time") || lower.contains("otp") {
        Question::Once
    } else if lower.contains("password") || lower.contains("passphrase") {
        Question::Secret
    } else {
        Question::Once
    }
}

/// Runs the helper. `false` tells ssh that there is no answer.
pub fn answer(question: &str, prompt: Prompt) -> anyhow::Result<bool> {
    let question = question.trim();
    let answer = match classify(question) {
        Question::Confirm if prompt == Prompt::SavedOnly => None,
        Question::Confirm => {
            let accepted = credentials::confirm(question);
            Some(if accepted { "yes" } else { "no" }.to_owned())
        }
        kind => secret(question, prompt, kind == Question::Secret)?,
    };
    let Some(answer) = answer else {
        return Ok(false);
    };
    let mut out = io::stdout().lock();
    writeln!(out, "{answer}")?;
    out.flush()?;
    Ok(true)
}

fn secret(question: &str, prompt: Prompt, may_save: bool) -> anyhow::Result<Option<String>> {
    if may_save
        && prompt != Prompt::AskAgain
        && let Some(saved) = credentials::load(question)?
    {
        return Ok(Some(saved));
    }
    if prompt == Prompt::SavedOnly {
        // ssh passes this on to the supervisor, which tells the user.
        eprintln!("{PASSWORD_NEEDED}");
        return Ok(None);
    }
    let Some(entered) = credentials::ask(question, may_save)? else {
        eprintln!("{PASSWORD_NEEDED}");
        return Ok(None);
    };
    if entered.save {
        credentials::save(question, &entered.secret)?;
    }
    Ok(Some(entered.secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_passwords_and_passphrases_can_be_remembered() {
        assert_eq!(classify("bob@example.com's password: "), Question::Secret);
        assert_eq!(
            classify("Enter passphrase for key 'C:\\Users\\bob/.ssh/id': "),
            Question::Secret
        );
        assert_eq!(classify("(bob@host) Verification code: "), Question::Once);
        assert_eq!(classify("(bob@host) One-time password: "), Question::Once);
        assert_eq!(
            classify("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
            Question::Confirm
        );
    }
}
