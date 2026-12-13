//! Faster distro downloads through a [`Mirror`]: find the official `.wsl`
//! image and its SHA-256 in Microsoft's distribution list (the same list
//! `wsl --install` uses), download it from the mirror, verify the hash, and
//! install with `wsl --install --from-file`.

use crate::provision::Mirror;
use serde::Deserialize;
use std::collections::BTreeMap;

/// The list `wsl --install` reads.
pub const DISTRIBUTION_INFO_URL: &str =
    "https://raw.githubusercontent.com/microsoft/WSL/master/distributions/DistributionInfo.json";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Image {
    #[serde(rename = "Url")]
    pub url: String,
    #[serde(rename = "Sha256")]
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Amd64Url")]
    amd64: Option<Image>,
    #[serde(rename = "Arm64Url")]
    arm64: Option<Image>,
}

#[derive(Debug, Deserialize)]
struct Info {
    #[serde(rename = "ModernDistributions", default)]
    modern: BTreeMap<String, Vec<Entry>>,
}

/// The image of `distro` for this machine's CPU, from `DistributionInfo.json` text.
pub fn find_image(info_json: &str, distro: &str) -> Option<Image> {
    let info: Info = serde_json::from_str(info_json).ok()?;
    let entry = info
        .modern
        .into_values()
        .flatten()
        .find(|e| e.name.eq_ignore_ascii_case(distro))?;
    match std::env::consts::ARCH {
        "aarch64" => entry.arm64,
        _ => entry.amd64,
    }
}

/// The same file on `mirror`, for images hosted by Ubuntu.
pub fn mirror_url(official: &str, mirror: Mirror) -> Option<String> {
    let base = mirror.apt_base();
    if let Some(rest) = official.strip_prefix("https://releases.ubuntu.com/") {
        return Some(format!("{base}/ubuntu-releases/{rest}"));
    }
    if let Some(rest) = official.strip_prefix("https://cdimages.ubuntu.com/") {
        return Some(format!("{base}/ubuntu-cdimage/{rest}"));
    }
    None
}

/// Lowercase hex SHA-256 of a file.
pub fn sha256_file(path: &std::path::Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"{"ModernDistributions": {"Ubuntu": [
        {"Name": "Ubuntu-24.04", "FriendlyName": "Ubuntu 24.04 LTS",
         "Amd64Url": {"Url": "https://releases.ubuntu.com/24.04.5/ubuntu-24.04.5-wsl-amd64.wsl", "Sha256": "bb41"},
         "Arm64Url": {"Url": "https://cdimages.ubuntu.com/releases/24.04.5/release/ubuntu-24.04.5-wsl-arm64.wsl", "Sha256": "7447"}}
    ]}, "Default": "Ubuntu", "Distributions": []}"#;

    #[test]
    fn finds_image_and_mirror_url() {
        let image = find_image(INFO, "ubuntu-24.04").unwrap();
        assert!(image.url.ends_with(".wsl"));
        assert!(find_image(INFO, "Debian").is_none());
        assert!(find_image("not json", "Ubuntu-24.04").is_none());
        assert_eq!(
            mirror_url(
                "https://releases.ubuntu.com/24.04.5/ubuntu-24.04.5-wsl-amd64.wsl",
                Mirror::Tuna
            )
            .as_deref(),
            Some(
                "https://mirrors.tuna.tsinghua.edu.cn/ubuntu-releases/24.04.5/ubuntu-24.04.5-wsl-amd64.wsl"
            )
        );
        assert_eq!(
            mirror_url("https://cdimages.ubuntu.com/releases/x.wsl", Mirror::Ustc).as_deref(),
            Some("https://mirrors.ustc.edu.cn/ubuntu-cdimage/releases/x.wsl")
        );
        assert_eq!(
            mirror_url("https://example.com/debian.wsl", Mirror::Tuna),
            None
        );
    }

    #[test]
    fn hashes_files() {
        let path = std::env::temp_dir().join("wslagent-sha-test.txt");
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(path);
    }
}
