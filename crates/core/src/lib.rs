//! WSLAgent core engine.
//!
//! - [`recipe`]: load and validate the YAML agent recipes in `recipes/`.
//! - [`wsl`]: thin wrapper around `wsl.exe` plus parsers for its output.
//! - [`preflight`]: environment checks behind `wslagent doctor`.
//! - [`provision`]: plan and run the creation of an agent's WSL instance.
//! - [`integrate`]: Windows Terminal profiles and Start menu shortcuts.
//! - [`selfupdate`]: replace `wslagent.exe` with the latest release.
//! - [`selftest`]: standalone scripts that test a recipe in a throwaway Linux.

pub mod distro;
pub mod integrate;
pub mod preflight;
pub mod provision;
pub mod recipe;
pub mod secrets;
pub mod selftest;
pub mod selfupdate;
pub mod snapshot;
pub mod wsl;

#[cfg(windows)]
pub mod sys;
