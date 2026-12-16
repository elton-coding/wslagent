//! Faster distro downloads through a [`Mirror`]: find the official `.wsl`
//! image and its SHA-256 in Microsoft's distribution list (the same list
//! `wsl --install` uses), download it from the mirror, verify the hash, and
//! install with `wsl --install --from-file`.

use crate::provision::Mirror;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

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

/// The same file on `mirror`, for Ubuntu, Fedora and Arch Linux images.
pub fn mirror_url(official: &str, mirror: Mirror) -> Option<String> {
    let base = mirror.apt_base();
    if let Some(rest) = official.strip_prefix("https://releases.ubuntu.com/") {
        return Some(format!("{base}/ubuntu-releases/{rest}"));
    }
    if let Some(rest) = official.strip_prefix("https://cdimages.ubuntu.com/") {
        return Some(format!("{base}/ubuntu-cdimage/{rest}"));
    }
    if let Some(rest) =
        official.strip_prefix("https://download.fedoraproject.org/pub/fedora/linux/")
    {
        return Some(format!("{base}/fedora/{rest}"));
    }
    // Arch Linux names one of its CDN hosts, e.g. fastly.mirror.pkgbuild.com.
    if let Some((host, rest)) = official.strip_prefix("https://")?.split_once('/')
        && host.ends_with(".mirror.pkgbuild.com")
    {
        return Some(format!("{base}/archlinux/{rest}"));
    }
    None
}

/// How many fetches in a row may fail without [`PROGRESS`] before [`download`]
/// gives up.
const DOWNLOAD_ATTEMPTS: u32 = 5;
/// Bytes a dropped connection must have delivered to not count as a failure.
const PROGRESS: u64 = 1 << 20;

/// Download to `file` through `<file>.part`, resuming after dropped
/// connections, and check the SHA-256. `fetch(part)` runs curl once with
/// `-C -` and returns its exit code; `retrying(n)` is called before
/// a retry, `n` counting the failures in a row.
/// On failure the partial file is kept, so the next run carries on from there.
pub fn download(
    file: &Path,
    sha256: &str,
    mut fetch: impl FnMut(&Path) -> Option<i32>,
    mut retrying: impl FnMut(u32),
) -> Result<(), String> {
    let verified = |f: &Path| sha256_file(f).is_ok_and(|h| h.eq_ignore_ascii_case(sha256));
    let finish = |part: &Path| std::fs::rename(part, file).map_err(|e| e.to_string());
    if verified(file) {
        return Ok(());
    }
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    let size = || std::fs::metadata(part).map_or(0, |m| m.len());

    let mut failures = 0;
    while failures < DOWNLOAD_ATTEMPTS {
        if failures > 0 {
            retrying(failures);
        }
        let before = size();
        let resumed = before > 0;
        let code = fetch(part);
        // Any code: asking to resume an already complete file is an HTTP error.
        if verified(part) {
            return finish(part);
        }
        match code {
            // Downloaded completely, or the server refused to resume: what is
            // on disk is useless. Start over if an old part may be to blame.
            Some(0 | 22 | 33 | 36) => {
                let _ = std::fs::remove_file(part);
                if !resumed {
                    return Err(match code {
                        Some(0) => "文件校验（SHA-256）不一致".into(),
                        _ => "服务器上没有这个文件或拒绝访问".into(),
                    });
                }
            }
            None => return Err("无法运行 curl.exe".into()),
            Some(_) => {}
        }
        // At least 1, so that every retry is announced.
        let progressed = size() >= before + PROGRESS;
        failures = if progressed { 1 } else { failures + 1 };
    }
    Err("网络多次中断，下载没有完成".into())
}

/// Run curl once for [`download`], showing its progress bar. Returns its exit
/// code, or `None` when it cannot be started.
pub fn curl_resume(url: &str, part: &Path, proxy: Option<&str>) -> Option<i32> {
    let mut curl = std::process::Command::new("curl.exe");
    curl.args(["-fL", "--progress-bar", "--connect-timeout", "20"])
        // Give up on a stalled connection so it can be resumed.
        .args(["--speed-limit", "1024", "--speed-time", "30"])
        .args(["-C", "-"]);
    if let Some(proxy) = proxy {
        curl.args(["--proxy", proxy]);
    }
    let status = curl.arg("-o").arg(part).arg(url).status().ok()?;
    Some(status.code().unwrap_or(-1))
}

/// Lowercase hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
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
            mirror_url(
                "https://download.fedoraproject.org/pub/fedora/linux/releases/45/x.wsl",
                Mirror::Aliyun
            )
            .as_deref(),
            Some("https://mirrors.aliyun.com/fedora/releases/45/x.wsl")
        );
        assert_eq!(
            mirror_url(
                "https://fastly.mirror.pkgbuild.com/wsl/1/archlinux-1.wsl",
                Mirror::Tuna
            )
            .as_deref(),
            Some("https://mirrors.tuna.tsinghua.edu.cn/archlinux/wsl/1/archlinux-1.wsl")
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

    const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn download_resumes_after_dropped_connections() {
        let dir = std::env::temp_dir().join(format!("wslagent-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.wsl");

        // Two dropped connections (curl 18), then the rest.
        let mut parts = [("a", 18), ("b", 56), ("c", 0)].into_iter();
        let mut retries = 0;
        let fetch = |p: &Path| {
            let (text, code) = parts.next().unwrap();
            append(p, text);
            Some(code)
        };
        assert_eq!(download(&file, ABC_SHA, fetch, |_| retries += 1), Ok(()));
        assert_eq!(retries, 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "abc");
        // Already there: no fetch at all.
        assert_eq!(
            download(&file, ABC_SHA, |_| panic!("no download needed"), |_| ()),
            Ok(())
        );
        std::fs::remove_file(&file).unwrap();

        // A stale partial file: the bad result is dropped and fetched again.
        let part = dir.join("a.wsl.part");
        append(&part, "stale");
        let fetch = |p: &Path| {
            append(p, "abc");
            Some(0)
        };
        assert_eq!(download(&file, ABC_SHA, fetch, |_| ()), Ok(()));
        std::fs::remove_file(&file).unwrap();

        // A fresh download with the wrong content is an error, not a retry.
        let mut calls = 0;
        let fetch = |p: &Path| {
            calls += 1;
            append(p, "evil");
            Some(0)
        };
        assert!(download(&file, ABC_SHA, fetch, |_| ()).is_err());
        assert_eq!(calls, 1);
        assert!(!part.exists() && !file.exists());

        // The network never recovers: the partial file is kept for next time.
        let fetch = |p: &Path| {
            append(p, "a");
            Some(18)
        };
        assert!(download(&file, ABC_SHA, fetch, |_| ()).is_err());
        assert!(part.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
