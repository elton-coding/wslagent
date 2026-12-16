//! Windows integration: a Windows Terminal profile and a Start menu
//! shortcut for every installed agent.
//!
//! Both are regenerated from the environment records after every install,
//! uninstall or environment removal, so they never point at something that
//! is gone. They call `wsl.exe` directly (not `wslagent.exe`), so they keep
//! working wherever the user keeps the WSLAgent executable.

use crate::provision::{self, DEFAULT_ENV, EnvRecord};
use crate::recipe::Recipe;
use serde_json::json;
use std::path::{Path, PathBuf};

/// One agent launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    /// Shown in the Start menu and the Windows Terminal profile list.
    pub name: String,
    /// Program to start; `None` means `wsl.exe`.
    pub program: Option<PathBuf>,
    /// Its arguments.
    pub args: Vec<String>,
}

impl Launcher {
    fn program_display(&self) -> String {
        match &self.program {
            Some(p) => windows_quote(&p.display().to_string()),
            None => "wsl.exe".to_owned(),
        }
    }
}

/// Launchers for every agent installed in `envs`, ordered by name.
///
/// They start `wsl.exe` directly, unless `via` is the path of
/// `wslagent.exe`: then they run `wslagent run <agent>`, which also passes
/// the API keys stored in Credential Manager.
pub fn launchers(envs: &[EnvRecord], recipes: &[Recipe], via: Option<&Path>) -> Vec<Launcher> {
    let mut out: Vec<Launcher> = envs
        .iter()
        .flat_map(|env| {
            env.agents.keys().filter_map(move |id| {
                let recipe = recipes.iter().find(|r| &r.id == id)?;
                let name = if env.env == DEFAULT_ENV {
                    recipe.name.clone()
                } else {
                    format!("{}（{}）", recipe.name, env.env)
                };
                let (program, args) = match via {
                    Some(exe) => {
                        let mut args = vec!["run".to_owned(), recipe.id.clone()];
                        if env.env != DEFAULT_ENV {
                            args.extend(["--env".to_owned(), env.env.clone()]);
                        }
                        (Some(exe.to_owned()), args)
                    }
                    None => {
                        let script = provision::launch_script(recipe, &[]);
                        let args = provision::shell_args(&env.instance, Some(&env.user), &script);
                        (None, args)
                    }
                };
                Some(Launcher {
                    name,
                    program,
                    args,
                })
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Quote one argument for a Windows command line.
pub fn windows_quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"', '<', '>', '|', '&']) {
        return arg.to_owned();
    }
    format!("\"{}\"", arg.replace('"', "\\\""))
}

pub fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|a| windows_quote(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Windows Terminal fragment JSON with one profile per launcher.
pub fn terminal_fragment(launchers: &[Launcher]) -> String {
    let profiles: Vec<_> = launchers
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "commandline": format!("{} {}", l.program_display(), command_line(&l.args)),
                "icon": "\u{1F916}",
                "hidden": false,
            })
        })
        .collect();
    serde_json::to_string_pretty(&json!({ "profiles": profiles })).unwrap_or_default()
}

/// `%LOCALAPPDATA%\Microsoft\Windows Terminal\Fragments\WSLAgent\agents.json`
pub fn fragment_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| {
        PathBuf::from(d)
            .join("Microsoft")
            .join("Windows Terminal")
            .join("Fragments")
            .join("WSLAgent")
            .join("agents.json")
    })
}

/// `%APPDATA%\Microsoft\Windows\Start Menu\Programs\WSLAgent`
pub fn start_menu_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| {
        PathBuf::from(d)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("WSLAgent")
    })
}

/// WSL gives every instance its own Start menu folder and leaves it behind,
/// empty, when the instance is unregistered. Only ever removes an empty folder.
pub fn cleanup_instance_folder(instance: &str) {
    if let Some(programs) = start_menu_dir().as_deref().and_then(Path::parent) {
        let _ = std::fs::remove_dir(programs.join(instance));
    }
}

/// Characters Windows does not allow in file names.
fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect()
}

/// PowerShell that recreates the Start menu folder with one shortcut per launcher.
fn shortcuts_script(dir: &Path, launchers: &[Launcher]) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut script = format!(
        "$ErrorActionPreference = 'Stop'\n$dir = {}\n\
         if (Test-Path -LiteralPath $dir) {{ Remove-Item -LiteralPath $dir -Recurse -Force }}\n",
        q(&dir.display().to_string())
    );
    if launchers.is_empty() {
        return script;
    }
    script.push_str(
        "New-Item -ItemType Directory -Force -Path $dir | Out-Null\n\
         $shell = New-Object -ComObject WScript.Shell\n\
         $wsl = Join-Path $env:SystemRoot 'System32\\wsl.exe'\n",
    );
    for l in launchers {
        script.push_str(&format!(
            "$s = $shell.CreateShortcut((Join-Path $dir {}))\n\
             $s.TargetPath = {}\n$s.Arguments = {}\n$s.Description = {}\n$s.Save()\n",
            q(&format!("{}.lnk", file_name(&l.name))),
            match &l.program {
                Some(p) => q(&p.display().to_string()),
                None => "$wsl".to_owned(),
            },
            q(&command_line(&l.args)),
            q(&format!("用 WSLAgent 启动 {}", l.name)),
        ));
    }
    script
}

/// What [`sync`] did.
#[derive(Debug, Default)]
pub struct SyncReport {
    pub launchers: usize,
    pub terminal: bool,
    pub start_menu: bool,
}

/// Bring the Windows Terminal profiles and Start menu shortcuts in line with
/// the installed agents (removing them all when nothing is installed).
#[cfg(windows)]
pub fn sync(launchers: &[Launcher]) -> SyncReport {
    let mut report = SyncReport {
        launchers: launchers.len(),
        ..SyncReport::default()
    };
    if let Some(path) = fragment_path() {
        report.terminal = if launchers.is_empty() {
            let _ = std::fs::remove_file(&path);
            if let Some(dir) = path.parent() {
                let _ = std::fs::remove_dir(dir);
            }
            true
        } else {
            path.parent()
                .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && std::fs::write(&path, terminal_fragment(launchers)).is_ok()
        };
    }
    if let Some(dir) = start_menu_dir() {
        report.start_menu = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(shortcuts_script(&dir, launchers))
            .output()
            .is_ok_and(|o| o.status.success());
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(windows_quote("-d"), "-d");
        assert_eq!(windows_quote("source <(x)"), "\"source <(x)\"");
        assert_eq!(windows_quote(""), "\"\"");
        assert_eq!(windows_quote("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn fragment_and_shortcuts_contain_each_launcher() {
        let l = Launcher {
            name: "Claude Code".into(),
            program: None,
            args: vec!["-d".into(), "wslagent-default".into(), "source <(x)".into()],
        };
        let json: serde_json::Value =
            serde_json::from_str(&terminal_fragment(std::slice::from_ref(&l))).unwrap();
        assert_eq!(json["profiles"][0]["name"], "Claude Code");
        assert_eq!(
            json["profiles"][0]["commandline"],
            "wsl.exe -d wslagent-default \"source <(x)\""
        );
        let script = shortcuts_script(Path::new(r"C:\x\WSLAgent"), std::slice::from_ref(&l));
        assert!(script.contains("$s.TargetPath = $wsl"));
        let via = Launcher {
            program: Some(PathBuf::from(r"C:\Program Files\wslagent.exe")),
            args: vec!["run".into(), "claude-code".into()],
            ..l.clone()
        };
        let json: serde_json::Value =
            serde_json::from_str(&terminal_fragment(std::slice::from_ref(&via))).unwrap();
        assert_eq!(
            json["profiles"][0]["commandline"],
            "\"C:\\Program Files\\wslagent.exe\" run claude-code"
        );
        assert!(
            shortcuts_script(Path::new("C:\\x"), &[via])
                .contains(r"$s.TargetPath = 'C:\Program Files\wslagent.exe'")
        );
        assert!(script.contains("'Claude Code.lnk'"));
        assert!(script.contains("$s.Arguments = '-d wslagent-default \"source <(x)\"'"));
        assert_eq!(file_name("a:b?c"), "a_b_c");
        assert!(!shortcuts_script(Path::new("C:\\x"), &[]).contains("CreateShortcut"));
    }
}
