//! WSLAgent core engine.
//!
//! - [`recipe`]: load and validate the YAML agent recipes in `recipes/`.
//! - [`wsl`]: thin wrapper around `wsl.exe` plus parsers for its output.
//! - [`preflight`]: environment checks behind `wslagent doctor`.
//! - [`provision`]: plan and run the creation of an agent's WSL instance.

pub mod preflight;
pub mod provision;
pub mod recipe;
pub mod wsl;

#[cfg(windows)]
pub mod sys;
