//! Runs the tunnels from a file in the terminal: `cargo run --example run -- tunnels.toml [seconds]`

use std::{
    env,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use anyhow::Context;
use ssh_tunnel_manager::{
    askpass::{self, Prompt},
    config::Config,
    supervisor::{Paths, Supervisor},
};

fn main() -> anyhow::Result<()> {
    if let Some(prompt) = Prompt::from_env() {
        let question = env::args().nth(1).unwrap_or_default();
        let answered = askpass::answer(&question, prompt)?;
        std::process::exit(i32::from(!answered));
    }
    let path = env::args().nth(1).context("pass a tunnels.toml")?;
    let seconds = env::args().nth(2).map_or(Ok(30), |s| s.parse())?;
    let prompt = if env::args().any(|a| a == "--ask") {
        Prompt::Ask
    } else {
        Prompt::SavedOnly
    };
    let paths = Paths {
        // SSH_EXE lets a test add options through a wrapper script.
        ssh: env::var_os("SSH_EXE")
            .map_or_else(|| r"C:\Windows\System32\OpenSSH\ssh.exe".into(), Into::into),
        askpass: env::current_exe()?,
        ssh_config: Path::new(&env::var("USERPROFILE")?)
            .join(".ssh")
            .join("config"),
    };
    let (events, inbox) = mpsc::channel();
    let running: Vec<Supervisor> = Config::load(Path::new(&path))?
        .tunnels
        .into_iter()
        .map(|t| {
            let (events, name) = (events.clone(), t.name.clone());
            Supervisor::start(t, paths.clone(), prompt, move |status| {
                let _ = events.send((name.clone(), status));
            })
        })
        .collect::<Result<_, _>>()?;
    let start = Instant::now();
    while let Some(left) = Duration::from_secs(seconds).checked_sub(start.elapsed()) {
        if let Ok((name, status)) = inbox.recv_timeout(left) {
            println!(
                "{:5.1}s {:10} {:?}",
                start.elapsed().as_secs_f32(),
                name,
                status
            );
        }
    }
    drop(running);
    for (name, status) in inbox.try_iter() {
        println!("stop   {:10} {:?}", name, status);
    }
    Ok(())
}
