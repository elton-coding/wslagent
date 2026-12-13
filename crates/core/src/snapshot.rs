//! Environment snapshots: the instance's virtual disk exported with
//! `wsl --export --format vhd`, plus a copy of the environment record, so a
//! restore brings back the agents list, user, proxy and shares as well.
//!
//! Stored in `%LOCALAPPDATA%\wslagent\snapshots\<env>\<name>.vhdx` and
//! `<name>.json`. Snapshots outlive `env remove`, so a removed environment
//! can be restored.

use crate::provision::{self, EnvRecord};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    pub env: String,
    pub created_at_unix: u64,
    /// The environment record at the time of the snapshot.
    pub record: EnvRecord,
}

impl Snapshot {
    pub fn disk(&self) -> PathBuf {
        dir(&self.env).join(format!("{}.vhdx", self.name))
    }

    fn meta(&self) -> PathBuf {
        dir(&self.env).join(format!("{}.json", self.name))
    }

    /// Size of the exported disk in bytes (0 if it is missing).
    pub fn size(&self) -> u64 {
        std::fs::metadata(self.disk()).map(|m| m.len()).unwrap_or(0)
    }
}

pub fn dir(env: &str) -> PathBuf {
    provision::data_dir().join("snapshots").join(env)
}

/// Snapshot names follow the same rule as share names.
pub fn is_valid_name(name: &str) -> bool {
    provision::is_valid_share_name(name)
}

/// `wsl.exe` arguments that export `record`'s instance to `snapshot.disk()`.
pub fn export_args(snapshot: &Snapshot) -> Vec<String> {
    vec![
        "--export".into(),
        snapshot.record.instance.clone(),
        snapshot.disk().display().to_string(),
        "--format".into(),
        "vhd".into(),
    ]
}

/// `wsl.exe` arguments that import the snapshot as the environment's
/// instance (WSL copies the disk into the environment's location).
pub fn import_args(snapshot: &Snapshot) -> Vec<String> {
    vec![
        "--import".into(),
        snapshot.record.instance.clone(),
        snapshot.record.location.display().to_string(),
        snapshot.disk().display().to_string(),
        "--vhd".into(),
    ]
}

pub fn save(snapshot: &Snapshot) -> std::io::Result<()> {
    std::fs::create_dir_all(dir(&snapshot.env))?;
    let json = serde_json::to_string_pretty(snapshot).map_err(std::io::Error::other)?;
    std::fs::write(snapshot.meta(), json)
}

pub fn load(env: &str, name: &str) -> Option<Snapshot> {
    let text = std::fs::read_to_string(dir(env).join(format!("{name}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// Snapshots of an environment whose disk exists, oldest first.
pub fn list(env: &str) -> Vec<Snapshot> {
    let Ok(entries) = std::fs::read_dir(dir(env)) else {
        return Vec::new();
    };
    let mut snaps: Vec<Snapshot> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok())
        .filter(|s: &Snapshot| s.disk().is_file())
        .collect();
    snaps.sort_by(|a, b| (a.created_at_unix, &a.name).cmp(&(b.created_at_unix, &b.name)));
    snaps
}

/// Delete a snapshot's disk and metadata.
pub fn delete(snapshot: &Snapshot) -> std::io::Result<()> {
    std::fs::remove_file(snapshot.disk())?;
    let _ = std::fs::remove_file(snapshot.meta());
    let _ = std::fs::remove_dir(dir(&snapshot.env));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provision::Isolation;
    use std::collections::BTreeMap;

    fn snap() -> Snapshot {
        Snapshot {
            name: "before-upgrade".into(),
            env: "default".into(),
            created_at_unix: 1,
            record: EnvRecord {
                env: "default".into(),
                instance: "wslagent-default".into(),
                distro: "Ubuntu-24.04".into(),
                user: "alice".into(),
                isolation: Isolation::Standard,
                location: PathBuf::from(r"C:\wsl\default"),
                created_at_unix: 0,
                agents: BTreeMap::new(),
                wslagent_version: "0.2.0".into(),
                proxy: None,
                shares: BTreeMap::new(),
                mirror: None,
            },
        }
    }

    #[test]
    fn export_and_import_arguments() {
        let s = snap();
        let export = export_args(&s);
        assert_eq!(export[..2], ["--export", "wslagent-default"]);
        assert!(export[2].ends_with("before-upgrade.vhdx"));
        assert_eq!(export[3..], ["--format", "vhd"]);
        let import = import_args(&s);
        assert_eq!(
            import[..3],
            ["--import", "wslagent-default", r"C:\wsl\default"]
        );
        assert_eq!(import[4], "--vhd");
    }
}
