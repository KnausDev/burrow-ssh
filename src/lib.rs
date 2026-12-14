//! Core of the tunnel manager. It knows nothing about the user interface:
//! a front end drives a [`manager::Manager`] and shows what it reports.

pub mod askpass;
pub mod config;
mod credentials;
pub mod folders;
mod job;
pub mod manager;
pub mod remote;
pub mod route;
pub mod ssh;
pub mod ssh_config;
pub mod supervisor;
