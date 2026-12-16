//! Updating `wslagent.exe` itself from GitHub Releases.
//!
//! Recipes are built into the program, so this is also how new and fixed
//! agent install commands reach users.

use crate::distro;
use std::path::{Path, PathBuf};
use std::process::Command;

const RELEASES: &str = "https://github.com/elton-coding/wslagent/releases";
/// The release assets this module uses (see `.github/workflows/release.yml`).
const EXE: &str = "wslagent.exe";
const SUMS: &str = "SHA256SUMS.txt";

/// The running program's version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// `1.2.3`, with or without a leading `v`. Pre-releases are not versions
/// anyone should be moved to automatically, so they do not parse.
fn parse_version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

/// Whether `candidate` is a newer release than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// The version in `…/releases/tag/v1.2.3`, where `releases/latest` redirects.
fn version_from_redirect(url: &str) -> Option<String> {
    let tag = url.trim().rsplit_once("/releases/tag/")?.1;
    let version = tag.strip_prefix('v')?;
    parse_version(version).map(|_| version.to_owned())
}

/// The hash of `name` in `sha256sum` output.
fn hash_for(sums: &str, name: &str) -> Option<String> {
    sums.lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .find(|(_, file)| file.trim().trim_start_matches('*') == name)
        .map(|(hash, _)| hash.to_owned())
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
}

fn curl(proxy: Option<&str>, max_time: u32, args: &[&str]) -> Result<String, String> {
    let max_time = max_time.to_string();
    let mut command = Command::new("curl.exe");
    command.args(["-fsS", "--connect-timeout", "10", "--max-time", &max_time]);
    if let Some(proxy) = proxy {
        command.args(["--proxy", proxy]);
    }
    let out = command
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("无法运行 curl.exe：{e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The latest released version, e.g. `0.2.1`. Only follows one redirect on
/// github.com; nothing about this computer is sent.
pub fn latest_version(proxy: Option<&str>) -> Result<String, String> {
    let url = format!("{RELEASES}/latest");
    let args = ["-o", "NUL", "-w", "%{redirect_url}", &url];
    let redirect = curl(proxy, 20, &args)?;
    version_from_redirect(&redirect).ok_or_else(|| "GitHub 返回了意外的内容".to_owned())
}

/// Download `version`'s `wslagent.exe` into `dir`, checked against the
/// release's SHA256SUMS.txt and by running it once.
pub fn download(
    version: &str,
    dir: &Path,
    proxy: Option<&str>,
    retrying: impl FnMut(u32),
) -> Result<PathBuf, String> {
    let base = format!("{RELEASES}/download/v{version}");
    let sums = curl(
        proxy,
        60,
        &["-L", "--retry", "3", &format!("{base}/{SUMS}")],
    )?;
    let hash = hash_for(&sums, EXE).ok_or("发布页的校验文件里没有 wslagent.exe")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("wslagent-v{version}.exe"));
    let url = format!("{base}/{EXE}");
    distro::download(
        &file,
        &hash,
        |part| distro::curl_resume(&url, part, proxy),
        retrying,
    )?;
    // Antivirus or a wrong CPU type would show up here, before the working
    // program is replaced.
    let runs = Command::new(&file)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == format!("wslagent {version}"));
    if !runs {
        let _ = std::fs::remove_file(&file);
        return Err("下载的新版本无法在本机运行".into());
    }
    Ok(file)
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Put `new` in place of `exe`. Windows does not let a running program be
/// overwritten but does let it be renamed, so it moves to `<exe>.old`, which
/// [`cleanup`] deletes on the next start.
pub fn replace(exe: &Path, new: &Path) -> std::io::Result<()> {
    let (staged, old) = (with_suffix(exe, ".new"), with_suffix(exe, ".old"));
    // Copy first: `new` may be on another drive, and a full disk or missing
    // permission must not leave the user without a program.
    if let Err(e) = std::fs::copy(new, &staged) {
        let _ = std::fs::remove_file(&staged);
        return Err(e);
    }
    let swap = || {
        if old.exists() {
            std::fs::remove_file(&old)?;
        }
        std::fs::rename(exe, &old)?;
        std::fs::rename(&staged, exe).inspect_err(|_| {
            let _ = std::fs::rename(&old, exe);
        })
    };
    swap().inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })
}

/// Delete what [`replace`] left behind, once the old program has exited.
pub fn cleanup(exe: &Path) {
    let _ = std::fs::remove_file(with_suffix(exe, ".old"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_versions() {
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.2.1", "0.2.1"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("0.3.0-rc1", "0.2.1"));
        assert!(!is_newer("", "0.2.1"));
        assert!(parse_version(CURRENT).is_some());
    }

    #[test]
    fn reads_the_version_from_the_redirect() {
        let url = "https://github.com/elton-coding/wslagent/releases/tag/v0.2.1";
        assert_eq!(version_from_redirect(url).as_deref(), Some("0.2.1"));
        // No release yet, or a captive portal.
        assert_eq!(version_from_redirect(RELEASES), None);
        assert_eq!(version_from_redirect("http://login.example/"), None);
        // The version ends up in a path and a URL.
        assert_eq!(version_from_redirect("x/releases/tag/v1.2.3/../.."), None);
    }

    #[test]
    fn finds_the_hash_of_the_exe() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let sums = format!("{a}  wslagent-v0.2.1-windows-x64.zip\r\n{b}  wslagent.exe\r\n");
        assert_eq!(hash_for(&sums, EXE), Some(b));
        assert_eq!(hash_for("abc  wslagent.exe", EXE), None);
        assert_eq!(hash_for("<html>", EXE), None);
    }

    #[test]
    fn replaces_the_program_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("wslagent-self-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("wslagent.exe"), dir.join("download.exe"));
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        std::fs::write(&exe, "v1").unwrap();
        std::fs::write(&new, "v2").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(read(&exe), "v2");
        assert_eq!(read(&with_suffix(&exe, ".old")), "v1");
        // Again without a cleanup in between.
        std::fs::write(&new, "v3").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(read(&exe), "v3");
        cleanup(&exe);
        assert!(!with_suffix(&exe, ".old").exists());
        // Nothing to install: the program stays.
        std::fs::remove_file(&new).unwrap();
        assert!(replace(&exe, &new).is_err());
        assert_eq!(read(&exe), "v3");
        assert!(!with_suffix(&exe, ".new").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
