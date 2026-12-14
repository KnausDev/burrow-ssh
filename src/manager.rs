//! All tunnels together: the configuration, what runs, and what to restore.

use std::{
    collections::{BTreeSet, HashMap},
    fs, mem,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::{
    askpass::Prompt,
    config::{Config, ConfigError, Tunnel},
    folders,
    ssh::Failure,
    supervisor::{Paths, Status, Supervisor},
};

#[derive(Debug, Clone)]
pub struct Change {
    pub tunnel: String,
    pub status: Status,
}

/// Which tunnels the user wants on, so that they come back after a restart.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    on: BTreeSet<String>,
}

pub struct Manager {
    config_path: PathBuf,
    state_path: PathBuf,
    paths: Paths,
    config: Config,
    state: State,
    running: HashMap<String, Supervisor>,
    statuses: HashMap<String, Status>,
    changes: Receiver<Change>,
    /// Changes already applied to `statuses` but not yet handed out by `poll`.
    unread: Vec<Change>,
    sender: Sender<Change>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Manager {
    /// `wake` is called from other threads whenever [`Self::poll`] has news.
    pub fn open(
        dir: &Path,
        paths: Paths,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, ConfigError> {
        let config_path = folders::tunnels(dir);
        let config = Config::load(&config_path)?;
        let state_path = dir.join("state.toml");
        // Losing this file only means that no tunnel is restored.
        let mut state: State = fs::read_to_string(&state_path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        state
            .on
            .retain(|name| config.tunnels.iter().any(|tunnel| &tunnel.name == name));
        let (sender, changes) = mpsc::channel();
        Ok(Self {
            config_path,
            state_path,
            paths,
            config,
            state,
            running: HashMap::new(),
            statuses: HashMap::new(),
            changes,
            unread: Vec::new(),
            sender,
            wake: Arc::new(wake),
        })
    }

    pub fn tunnels(&self) -> &[Tunnel] {
        &self.config.tunnels
    }

    pub fn status(&self, name: &str) -> &Status {
        self.statuses.get(name).unwrap_or(&Status::Off)
    }

    /// Takes in what happened since the last call.
    pub fn poll(&mut self) -> Vec<Change> {
        self.receive();
        mem::take(&mut self.unread)
    }

    fn receive(&mut self) {
        for change in self.changes.try_iter() {
            self.statuses
                .insert(change.tunnel.clone(), change.status.clone());
            self.unread.push(change);
        }
    }

    /// Starts what was on last time. Nobody asked for it just now, so it opens
    /// no password dialogs.
    pub fn restore(&mut self) {
        for name in self.state.on.clone() {
            self.start(&name, Prompt::SavedOnly);
        }
    }

    pub fn turn_on(&mut self, name: &str) {
        let prompt = match self.status(name) {
            // The saved password may be the one that was refused.
            Status::Failed(Failure::AccessDenied) => Prompt::AskAgain,
            _ => Prompt::Ask,
        };
        self.start(name, prompt);
        self.state.on.insert(name.to_owned());
        self.save_state();
    }

    pub fn turn_off(&mut self, name: &str) {
        self.stop(name);
        self.state.on.remove(name);
        self.save_state();
    }

    pub fn turn_all_off(&mut self) {
        self.running.clear();
        self.statuses.clear();
        // Drops what the stopped tunnels still had to say.
        self.changes.try_iter().for_each(drop);
        self.unread.clear();
        self.state.on.clear();
        self.save_state();
    }

    pub fn add(&mut self, tunnel: Tunnel) -> Result<(), ConfigError> {
        self.change_config(|tunnels| tunnels.push(tunnel))
    }

    /// Replaces the tunnel called `name`, and restarts it if it was running.
    pub fn replace(&mut self, name: &str, tunnel: Tunnel) -> Result<(), ConfigError> {
        let new_name = tunnel.name.clone();
        self.change_config(|tunnels| {
            if let Some(old) = tunnels.iter_mut().find(|old| old.name == name) {
                *old = tunnel;
            }
        })?;
        let was_on = self.state.on.contains(name);
        self.stop(name);
        self.state.on.remove(name);
        if was_on {
            self.turn_on(&new_name);
        }
        self.save_state();
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), ConfigError> {
        self.change_config(|tunnels| tunnels.retain(|tunnel| tunnel.name != name))?;
        self.turn_off(name);
        Ok(())
    }

    /// The change takes effect only once it is safely on disk.
    fn change_config(&mut self, change: impl FnOnce(&mut Vec<Tunnel>)) -> Result<(), ConfigError> {
        let mut config = self.config.clone();
        change(&mut config.tunnels);
        config.save(&self.config_path)?;
        self.config = config;
        Ok(())
    }

    fn start(&mut self, name: &str, prompt: Prompt) {
        let Some(tunnel) = self.config.tunnels.iter().find(|t| t.name == name).cloned() else {
            return;
        };
        self.stop(name);
        let report = {
            let (sender, wake, tunnel) = (self.sender.clone(), self.wake.clone(), name.to_owned());
            move |status| {
                // Fails only while the app is shutting down.
                let _ = sender.send(Change {
                    tunnel: tunnel.clone(),
                    status,
                });
                wake();
            }
        };
        let status = match Supervisor::start(tunnel, self.paths.clone(), prompt, report) {
            Ok(supervisor) => {
                self.running.insert(name.to_owned(), supervisor);
                Status::Connecting
            }
            Err(e) => Status::Failed(Failure::Other(format!("Can't start a thread: {e}"))),
        };
        self.statuses.insert(name.to_owned(), status);
    }

    /// Waits until the ssh process is gone, so its port is free again.
    fn stop(&mut self, name: &str) {
        self.running.remove(name);
        // The stopped tunnel's last reports must not overwrite what comes next.
        self.receive();
        self.unread.retain(|change| change.tunnel != name);
        self.statuses.remove(name);
    }

    fn save_state(&self) {
        if let Err(e) = self.write_state() {
            tracing::warn!("can't remember which tunnels are on: {e:#}");
        }
    }

    fn write_state(&self) -> anyhow::Result<()> {
        if let Some(dir) = self.state_path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&self.state_path, toml::to_string(&self.state)?)
            .with_context(|| format!("can't write {}", self.state_path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel(name: &str) -> Tunnel {
        Tunnel {
            name: name.into(),
            local_port: 15432,
            via: vec!["bastion".parse().unwrap()],
            to: "db.example.com:5432".parse().unwrap(),
        }
    }

    /// Its ssh doesn't exist, so no test connects anywhere.
    fn open(dir: &Path) -> Manager {
        let paths = Paths {
            ssh: dir.join("no-ssh.exe"),
            askpass: dir.join("no-askpass.exe"),
            ssh_config: dir.join("no-config"),
        };
        Manager::open(dir, paths, || {}).unwrap()
    }

    #[test]
    fn remembers_what_was_on_under_its_new_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = open(dir.path());
        manager.add(tunnel("a")).unwrap();
        manager.add(tunnel("b")).unwrap();
        manager.turn_on("a");
        manager.replace("a", tunnel("c")).unwrap();

        let reopened = open(dir.path());
        assert_eq!(reopened.state.on, BTreeSet::from(["c".to_owned()]));
        let names: Vec<_> = reopened.tunnels().iter().map(|t| &t.name).collect();
        assert_eq!(names, ["c", "b"]);
    }

    #[test]
    fn a_refused_change_leaves_everything_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = open(dir.path());
        manager.add(tunnel("a")).unwrap();
        assert!(manager.add(tunnel("a")).is_err());
        assert_eq!(manager.tunnels().len(), 1);
        assert_eq!(open(dir.path()).tunnels().len(), 1);
    }

    #[test]
    fn removed_tunnel_is_not_restored() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = open(dir.path());
        manager.add(tunnel("a")).unwrap();
        manager.turn_on("a");
        manager.remove("a").unwrap();
        assert_eq!(open(dir.path()).state, State::default());
    }
}
