//! Core of the tunnel manager. It knows nothing about the user interface:
//! a front end starts tunnels through [`supervisor`] and listens to its events.

pub mod askpass;
pub mod config;
mod credentials;
mod job;
pub mod ssh;
pub mod ssh_config;
pub mod supervisor;
