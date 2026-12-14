//! Wrapper around `wsl.exe`.
//!
//! `wsl.exe` prints UTF-16LE by default; we set `WSL_UTF8=1` and still decode
//! defensively. Labels in its output are localized, so the parsers rely on
//! position and shape rather than on English text.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WslVersion {
    pub wsl: String,
    pub kernel: Option<String>,
}

impl WslVersion {
    pub fn major(&self) -> Option<u32> {
        self.wsl.split('.').next()?.parse().ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Distro {
    pub name: String,
    /// Localized state text as printed by `wsl -l -v` (e.g. `Running` / `正在运行`).
    pub state: String,
    pub version: u8,
    pub is_default: bool,
}

/// Prefix of WSL instances created and managed by WSLAgent.
pub const MANAGED_PREFIX: &str = "wslagent-";

impl Distro {
    pub fn is_managed(&self) -> bool {
        self.name.starts_with(MANAGED_PREFIX)
    }
}

/// Decode `wsl.exe` output that may be UTF-16LE (with or without BOM) or UTF-8.
pub fn decode_output(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let utf16_bom = bytes.starts_with(&[0xFF, 0xFE]);
    // UTF-8 text never contains NUL bytes; UTF-16LE ASCII (incl. newlines) does.
    let looks_utf16 =
        bytes.len().is_multiple_of(2) && bytes.iter().skip(1).step_by(2).any(|b| *b == 0);
    let text = if utf16_bom || looks_utf16 {
        let body = if utf16_bom { &bytes[2..] } else { bytes };
        let units: Vec<u16> = body
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    text.replace('\0', "").replace("\r\n", "\n")
}

/// Parse `wsl --version`. The first `label: value` line is the WSL version and
/// the second is the kernel version, whatever language the labels are in.
pub fn parse_version(text: &str) -> Option<WslVersion> {
    let mut values = text.lines().filter_map(|line| {
        let (_, value) = line.split_once([':', '：'])?;
        let value = value.trim();
        value
            .starts_with(|c: char| c.is_ascii_digit())
            .then(|| value.to_owned())
    });
    let wsl = values.next()?;
    Some(WslVersion {
        wsl,
        kernel: values.next(),
    })
}

/// Parse `wsl --list --verbose`. Lines whose last column is not a number
/// (the header, or the "no distributions installed" message) are skipped.
pub fn parse_list_verbose(text: &str) -> Vec<Distro> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (is_default, rest) = match line.strip_prefix('*') {
                Some(rest) => (true, rest),
                None => (false, line),
            };
            let cols: Vec<&str> = rest.split_whitespace().collect();
            if cols.len() < 3 {
                return None;
            }
            let version: u8 = cols[cols.len() - 1].parse().ok()?;
            Some(Distro {
                name: cols[..cols.len() - 2].join(" "),
                state: cols[cols.len() - 2].to_owned(),
                version,
                is_default,
            })
        })
        .collect()
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::process::Command;

    /// Run `wsl.exe` with UTF-8 output; returns (success, decoded stdout+stderr).
    pub fn run(args: &[&str]) -> std::io::Result<(bool, String)> {
        let out = Command::new("wsl.exe")
            .args(args)
            .env("WSL_UTF8", "1")
            .output()?;
        let mut text = decode_output(&out.stdout);
        text.push_str(&decode_output(&out.stderr));
        Ok((out.status.success(), text))
    }

    /// `None` when WSL is missing or is the legacy inbox version without `--version`.
    pub fn version() -> Option<WslVersion> {
        match run(&["--version"]) {
            Ok((true, text)) => parse_version(&text),
            _ => None,
        }
    }

    pub fn list() -> Vec<Distro> {
        match run(&["--list", "--verbose"]) {
            Ok((_, text)) => parse_list_verbose(&text),
            Err(_) => Vec::new(),
        }
    }

    pub fn exists(name: &str) -> bool {
        list().iter().any(|d| d.name.eq_ignore_ascii_case(name))
    }

    /// Whether the instance is running (`wsl --list --running --quiet`;
    /// unlike the state column of `--verbose`, not localized).
    pub fn is_running(name: &str) -> bool {
        match run(&["--list", "--running", "--quiet"]) {
            Ok((true, text)) => text.lines().any(|l| l.trim().eq_ignore_ascii_case(name)),
            _ => false,
        }
    }

    /// Run `wsl.exe` attached to the current console (output streams live,
    /// interactive programs work).
    pub fn run_inherited(args: &[String]) -> std::io::Result<std::process::ExitStatus> {
        Command::new("wsl.exe")
            .args(args)
            .env("WSL_UTF8", "1")
            .status()
    }

    /// Like [`run_inherited`], with extra environment variables for wsl.exe
    /// (combine with `WSLENV` to pass them into Linux).
    pub fn run_inherited_env(
        args: &[String],
        vars: &[(String, String)],
    ) -> std::io::Result<std::process::ExitStatus> {
        Command::new("wsl.exe")
            .args(args)
            .env("WSL_UTF8", "1")
            .envs(vars.iter().map(|(k, v)| (k, v)))
            .status()
    }

    /// Run `wsl.exe` silently and report whether it succeeded.
    pub fn run_quiet(args: &[String]) -> std::io::Result<bool> {
        use std::process::Stdio;
        Ok(Command::new("wsl.exe")
            .args(args)
            .env("WSL_UTF8", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success())
    }
}

#[cfg(windows)]
pub use imp::{
    exists, is_running, list, run, run_inherited, run_inherited_env, run_quiet, version,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn decodes_utf16_and_utf8() {
        let sample = "WSL 版本: 3.0.5.0\r\n";
        assert_eq!(decode_output(&utf16(sample)), "WSL 版本: 3.0.5.0\n");
        let mut with_bom = vec![0xFF, 0xFE];
        with_bom.extend(utf16(sample));
        assert_eq!(decode_output(&with_bom), "WSL 版本: 3.0.5.0\n");
        assert_eq!(decode_output(sample.as_bytes()), "WSL 版本: 3.0.5.0\n");
    }

    #[test]
    fn parses_localized_version() {
        let zh = "WSL 版本: 3.0.5.0\n内核版本: 6.18.58.1-1\nWSLg 版本: 1.0.79\n";
        let v = parse_version(zh).unwrap();
        assert_eq!(v.wsl, "3.0.5.0");
        assert_eq!(v.kernel.as_deref(), Some("6.18.58.1-1"));
        assert_eq!(v.major(), Some(3));

        let en = "WSL version: 2.4.13.0\nKernel version: 5.15.167.4-1\n";
        assert_eq!(parse_version(en).unwrap().wsl, "2.4.13.0");
        assert!(parse_version("Usage: wsl.exe [Argument]\n").is_none());
    }

    #[test]
    fn parses_distro_list() {
        let text = "  NAME                 STATE           VERSION\n\
                    * Ubuntu-24.04         Running         2\n  \
                    wslagent-claude-code Stopped         2\n  \
                    Legacy               Stopped         1\n";
        let list = parse_list_verbose(text);
        assert_eq!(list.len(), 3);
        assert!(list[0].is_default);
        assert_eq!(list[0].name, "Ubuntu-24.04");
        assert_eq!(list[0].state, "Running");
        assert!(list[1].is_managed());
        assert_eq!(list[2].version, 1);
    }

    #[test]
    fn no_distros_message_yields_empty_list() {
        let text = "适用于 Linux 的 Windows 子系统没有已安装的分发。\n可以通过以下说明安装分发来解决此问题：\n";
        assert!(parse_list_verbose(text).is_empty());
    }
}
