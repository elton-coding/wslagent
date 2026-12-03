//! WSLAgent core engine.
//!
//! - [`recipe`]: load and validate the YAML agent recipes in `recipes/`.
//! - [`wsl`]: thin wrapper around `wsl.exe` plus parsers for its output.
//! - [`preflight`]: environment checks behind `wslagent doctor`.

pub mod preflight;
pub mod recipe;
pub mod wsl;

#[cfg(windows)]
mod sys;
