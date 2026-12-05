//! Environments and agent installation.
//!
//! An *environment* is one WSL instance (`wslagent-<env>`) that WSLAgent
//! creates and configures. Users pick any number of agents to install into
//! it; by default everything goes into the `default` environment so agents
//! share `~/workspace`, and `--env` creates separate ones for isolation.
//!
//! [`plan`] turns the selected recipes into an ordered list of steps (plain
//! data, so it can be shown and tested before anything runs) and
//! [`execute`] runs it through `wsl.exe`.

use crate::recipe::Recipe;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Environment used when the user does not pick one.
pub const DEFAULT_ENV: &str = "default";

/// Distribution used when the user does not pick one.
pub const DEFAULT_DISTRO: &str = "Ubuntu-24.04";

/// Packages every environment gets, whatever the agents.
pub const BASE_PACKAGES: &[&str] = &["curl", "ca-certificates", "git", "bash", "sudo"];

/// How much of Windows the agents can reach. Written to `/etc/wsl.conf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Isolation {
    /// WSL defaults: Windows drives under /mnt and Windows programs are reachable.
    Permissive,
    /// No Windows drives, no Windows PATH. Windows programs can still be started.
    Standard,
    /// Like standard, and Windows programs cannot be started either.
    Strict,
}

impl Isolation {
    pub fn as_str(self) -> &'static str {
        match self {
            Isolation::Permissive => "permissive",
            Isolation::Standard => "standard",
            Isolation::Strict => "strict",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Isolation::Permissive => "宽松（可访问 Windows 磁盘和程序）",
            Isolation::Standard => "标准（不挂载 Windows 磁盘）",
            Isolation::Strict => "严格（不挂载 Windows 磁盘，也不能调用 Windows 程序）",
        }
    }
}

impl fmt::Display for Isolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Isolation {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "permissive" => Ok(Isolation::Permissive),
            "standard" => Ok(Isolation::Standard),
            "strict" => Ok(Isolation::Strict),
            other => Err(format!("未知的隔离等级 {other}")),
        }
    }
}

/// WSL instance name for an environment.
pub fn instance_name(env: &str) -> String {
    format!("{}{env}", crate::wsl::MANAGED_PREFIX)
}

/// Environment names follow the same rule as recipe ids.
pub fn is_valid_env_name(name: &str) -> bool {
    crate::recipe::is_valid_id(name) && name.len() <= 40
}

/// `%LOCALAPPDATA%\wslagent`, where instances and state live.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("wslagent")
}

pub fn default_location(instance: &str) -> PathBuf {
    data_dir().join("instances").join(instance)
}

/// Linux user name derived from the Windows user name.
pub fn default_user() -> String {
    sanitize_user(&std::env::var("USERNAME").unwrap_or_default())
}

/// Lowercase, keep `[a-z0-9_-]`, start with a letter, at most 32 chars.
/// Falls back to `agent`.
pub fn sanitize_user(raw: &str) -> String {
    let name: String = raw
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .skip_while(|c| !c.is_ascii_lowercase())
        .take(32)
        .collect();
    if name.is_empty() || name == "root" {
        "agent".to_owned()
    } else {
        name
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub env: String,
    pub distro: String,
    pub user: String,
    pub isolation: Isolation,
    pub location: PathBuf,
    /// Download the distro from the internet instead of the Microsoft Store.
    pub web_download: bool,
    /// Run interactive post-install steps (onboarding wizards) now.
    pub include_interactive: bool,
    /// Run the install steps even for agents that already verify.
    pub reinstall: bool,
    /// Proxy for everything inside the environment (package managers,
    /// installers and the agents themselves), e.g. `http://127.0.0.1:10808`.
    pub proxy: Option<String>,
}

/// Where the environment's proxy settings live; sourced by every login shell.
pub const PROXY_PROFILE: &str = "/etc/profile.d/wslagent-proxy.sh";

/// Accept `http`, `https`, `socks5` and `socks5h` URLs made of URL-safe characters.
pub fn is_valid_proxy(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    matches!(scheme, "http" | "https" | "socks5" | "socks5h")
        && !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".:@_-/%[]".contains(c))
}

fn proxy_script(proxy: &str) -> String {
    let url = shell_quote(proxy);
    format!(
        "set -e\ncat > {PROXY_PROFILE} <<'WSLAGENT_EOF'\n\
         # 由 WSLAgent 生成：环境内所有程序通过此代理联网\n\
         export http_proxy={url} https_proxy={url} all_proxy={url}\n\
         export HTTP_PROXY={url} HTTPS_PROXY={url} ALL_PROXY={url}\n\
         export no_proxy=localhost,127.0.0.1,::1 NO_PROXY=localhost,127.0.0.1,::1\n\
         WSLAGENT_EOF\n"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Setup,
    Install,
    PostInstall,
    Verify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run `wsl.exe` with these arguments.
    Wsl(Vec<String>),
    /// Run a bash script inside the instance.
    Shell {
        as_root: bool,
        script: String,
        interactive: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Step {
    pub phase: Phase,
    /// The agent this step belongs to; `None` for environment setup.
    pub agent: Option<String>,
    pub title: String,
    /// What to show the user before running: the command, not the wrapper script.
    pub display: String,
    pub action: Action,
    /// Skip the step when this user-level check succeeds.
    pub check: Option<String>,
}

/// An interactive command left for the user to run after installing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deferred {
    pub agent: String,
    pub command: String,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub env: String,
    pub instance: String,
    pub distro: String,
    pub user: String,
    pub isolation: Isolation,
    pub location: PathBuf,
    pub creates_instance: bool,
    pub agents: Vec<String>,
    pub steps: Vec<Step>,
    /// Per agent: when this check succeeds the agent is already installed and
    /// its install steps are skipped.
    pub installed_checks: BTreeMap<String, String>,
    pub deferred: Vec<Deferred>,
    pub proxy: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("没有选择任何 Agent")]
    NothingSelected,
    #[error("{agent} 需要预先安装运行环境（{runtimes}），当前版本还不支持自动安装")]
    UnsupportedRuntime { agent: String, runtimes: String },
}

/// Build the plan that installs `recipes` into the environment `opts.env`.
pub fn plan(recipes: &[&Recipe], opts: &Options, instance_exists: bool) -> Result<Plan, PlanError> {
    if recipes.is_empty() {
        return Err(PlanError::NothingSelected);
    }
    for recipe in recipes {
        if !recipe.requires.runtime.is_empty() {
            let runtimes = recipe
                .requires
                .runtime
                .iter()
                .map(|(name, version)| format!("{name} {version}"))
                .collect::<Vec<_>>()
                .join("、");
            return Err(PlanError::UnsupportedRuntime {
                agent: recipe.name.clone(),
                runtimes,
            });
        }
    }

    let instance = instance_name(&opts.env);
    let mut steps = Vec::new();

    if !instance_exists {
        let mut args = vec![
            "--install".to_owned(),
            opts.distro.clone(),
            "--name".to_owned(),
            instance.clone(),
            "--location".to_owned(),
            opts.location.display().to_string(),
            "--no-launch".to_owned(),
        ];
        if opts.web_download {
            args.push("--web-download".to_owned());
        }
        steps.push(setup_wsl_step(
            format!("创建 WSL 实例 {instance}（{}）", opts.distro),
            args,
        ));
    }

    // Every later step runs in a login shell, which picks the proxy up from PROXY_PROFILE.
    match &opts.proxy {
        Some(proxy) => steps.push(root_step(
            "配置网络代理",
            format!("写入 {PROXY_PROFILE}：{proxy}"),
            proxy_script(proxy),
        )),
        None => steps.push(root_step(
            "检查网络代理设置",
            "不使用代理".to_owned(),
            format!("rm -f {PROXY_PROFILE}\n"),
        )),
    }
    steps.push(root_step(
        "安装基础依赖",
        format!(
            "{}（按发行版的包管理器安装）",
            package_list(recipes, "apt").join(" ")
        ),
        packages_script(recipes),
    ));
    steps.push(root_step(
        &format!("创建用户 {}", opts.user),
        format!("useradd -m {}，加入 sudo 组并免密码 sudo", opts.user),
        user_script(&opts.user),
    ));
    steps.push(root_step(
        "写入 /etc/wsl.conf",
        format!("隔离等级：{}；启用 systemd", opts.isolation.label()),
        format!(
            "set -e\ncat > /etc/wsl.conf <<'WSLAGENT_EOF'\n{}WSLAGENT_EOF\n",
            wsl_conf(opts.isolation, &opts.user)
        ),
    ));
    steps.push(setup_wsl_step(
        "设置默认用户".to_owned(),
        vec![
            "--manage".to_owned(),
            instance.clone(),
            "--set-default-user".to_owned(),
            opts.user.clone(),
        ],
    ));
    steps.push(setup_wsl_step(
        "重启实例，使配置生效".to_owned(),
        vec!["--terminate".to_owned(), instance.clone()],
    ));

    let mut installed_checks = BTreeMap::new();
    let mut deferred = Vec::new();
    for recipe in recipes {
        if instance_exists && !opts.reinstall {
            installed_checks.insert(recipe.id.clone(), agent_script(recipe, &recipe.verify));
        }
        agent_steps(recipe, opts, &mut steps, &mut deferred);
    }

    Ok(Plan {
        env: opts.env.clone(),
        instance,
        distro: opts.distro.clone(),
        user: opts.user.clone(),
        isolation: opts.isolation,
        location: opts.location.clone(),
        creates_instance: !instance_exists,
        agents: recipes.iter().map(|r| r.id.clone()).collect(),
        steps,
        installed_checks,
        deferred,
        proxy: opts.proxy.clone(),
    })
}

fn agent_steps(
    recipe: &Recipe,
    opts: &Options,
    steps: &mut Vec<Step>,
    deferred: &mut Vec<Deferred>,
) {
    let user_step =
        |phase, title: String, command: &str, interactive, check: Option<&String>| Step {
            phase,
            agent: Some(recipe.id.clone()),
            title,
            display: command.to_owned(),
            action: Action::Shell {
                as_root: false,
                script: agent_script(recipe, command),
                interactive,
            },
            check: check.map(|c| agent_script(recipe, c)),
        };

    let total = recipe.install.steps.len();
    for (i, step) in recipe.install.steps.iter().enumerate() {
        let title = if total > 1 {
            format!("安装 {}（{}/{total}）", recipe.name, i + 1)
        } else {
            format!("安装 {}", recipe.name)
        };
        steps.push(user_step(
            Phase::Install,
            title,
            &step.run,
            step.interactive,
            step.check.as_ref(),
        ));
    }
    for step in &recipe.install.post_install {
        if step.interactive && !opts.include_interactive {
            deferred.push(Deferred {
                agent: recipe.id.clone(),
                command: step.run.clone(),
            });
            continue;
        }
        let title = format!("初始化 {}", recipe.name);
        steps.push(user_step(
            Phase::PostInstall,
            title,
            &step.run,
            step.interactive,
            step.check.as_ref(),
        ));
    }
    let title = format!("验证 {}", recipe.name);
    steps.push(user_step(Phase::Verify, title, &recipe.verify, false, None));
}

fn setup_wsl_step(title: String, args: Vec<String>) -> Step {
    Step {
        phase: Phase::Setup,
        agent: None,
        title,
        display: format!("wsl {}", args.join(" ")),
        action: Action::Wsl(args),
        check: None,
    }
}

fn root_step(title: &str, display: String, script: String) -> Step {
    Step {
        phase: Phase::Setup,
        agent: None,
        title: title.to_owned(),
        display,
        action: Action::Shell {
            as_root: true,
            script,
            interactive: false,
        },
        check: None,
    }
}

/// Base packages plus every selected recipe's required and optional packages
/// for one package manager, without duplicates.
fn package_list(recipes: &[&Recipe], manager: &str) -> Vec<String> {
    let mut pkgs: Vec<String> = BASE_PACKAGES.iter().map(|p| (*p).to_owned()).collect();
    if manager == "apk" {
        pkgs.push("shadow".to_owned()); // provides useradd on Alpine
    }
    for recipe in recipes {
        let lists = recipe.requires.packages.get(manager).into_iter().chain(
            recipe
                .requires
                .optional_packages
                .as_ref()
                .and_then(|o| o.packages.get(manager)),
        );
        for pkg in lists.flatten() {
            if !pkgs.contains(pkg) {
                pkgs.push(pkg.clone());
            }
        }
    }
    pkgs
}

fn packages_script(recipes: &[&Recipe]) -> String {
    let p = |m| package_list(recipes, m).join(" ");
    format!(
        r#"set -e
if command -v apt-get >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -q
  apt-get install -y -q {apt}
elif command -v dnf >/dev/null 2>&1; then
  dnf install -y {dnf}
elif command -v zypper >/dev/null 2>&1; then
  zypper --non-interactive install {zypper}
elif command -v pacman >/dev/null 2>&1; then
  pacman -Syu --noconfirm --needed {pacman}
elif command -v apk >/dev/null 2>&1; then
  apk add --no-cache {apk}
else
  echo "无法识别该发行版的包管理器" >&2
  exit 1
fi
"#,
        apt = p("apt"),
        dnf = p("dnf"),
        zypper = p("zypper"),
        pacman = p("pacman"),
        apk = p("apk"),
    )
}

fn user_script(user: &str) -> String {
    format!(
        r#"set -e
U={user}
if ! id -u "$U" >/dev/null 2>&1; then
  useradd -m -s /bin/bash "$U"
fi
for g in sudo wheel; do
  if getent group "$g" >/dev/null; then usermod -aG "$g" "$U"; fi
done
mkdir -p /etc/sudoers.d
echo "$U ALL=(ALL) NOPASSWD:ALL" > /etc/sudoers.d/90-wslagent
chmod 440 /etc/sudoers.d/90-wslagent
H=$(getent passwd "$U" | cut -d: -f6)
mkdir -p "$H/workspace"
chown "$U": "$H/workspace"
"#
    )
}

/// Content of `/etc/wsl.conf` for an isolation level.
pub fn wsl_conf(isolation: Isolation, user: &str) -> String {
    let mut conf = format!(
        "# 由 WSLAgent 生成，隔离等级：{isolation}\n[boot]\nsystemd=true\n\n[user]\ndefault={user}\n"
    );
    match isolation {
        Isolation::Permissive => {}
        Isolation::Standard => {
            conf.push_str("\n[automount]\nenabled=false\n\n[interop]\nappendWindowsPath=false\n");
        }
        Isolation::Strict => conf.push_str(
            "\n[automount]\nenabled=false\n\n[interop]\nenabled=false\nappendWindowsPath=false\n",
        ),
    }
    conf
}

/// Wrap a recipe command with PATH and environment setup, run from `$HOME`.
pub fn agent_script(recipe: &Recipe, command: &str) -> String {
    let mut paths = vec!["$HOME/.local/bin".to_owned(), "$HOME/bin".to_owned()];
    if let Some(path) = &recipe.path {
        paths.push(path.replacen('~', "$HOME", 1));
    }
    let mut script = format!(
        "set -o pipefail\nexport PATH=\"{}:$PATH\"\n",
        paths.join(":")
    );
    for (key, value) in &recipe.install.env {
        if !value.is_empty() {
            script.push_str(&format!("export {key}={}\n", shell_quote(value)));
        }
    }
    script.push_str("cd \"$HOME\"\n");
    script.push_str(command);
    script.push('\n');
    script
}

/// Script for `wslagent run`: start the agent in `~/workspace` with extra arguments.
pub fn launch_script(recipe: &Recipe, args: &[String]) -> String {
    let mut command = format!(
        "cd \"$HOME/workspace\" 2>/dev/null || cd \"$HOME\"\nexec {}",
        recipe.launch
    );
    for arg in args {
        command.push(' ');
        command.push_str(&shell_quote(arg));
    }
    agent_script(recipe, &command).replacen("cd \"$HOME\"\n", "", 1)
}

/// Script that uninstalls an agent, or `None` when the recipe has no
/// uninstall commands.
pub fn uninstall_script(recipe: &Recipe, purge: bool) -> Option<String> {
    let mut commands: Vec<&str> = recipe.uninstall.iter().map(String::as_str).collect();
    if purge {
        commands.extend(recipe.purge.iter().map(String::as_str));
    }
    if recipe.uninstall.is_empty() {
        return None;
    }
    Some(agent_script(
        recipe,
        &format!("set -e\n{}", commands.join("\n")),
    ))
}

/// Single-quote a string for bash.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `wsl.exe` arguments that run `script` in the instance.
///
/// The script travels base64-encoded so no quoting layer (Windows command
/// line, wsl.exe, bash) can mangle it, and is read through process
/// substitution so the script itself keeps the terminal as stdin.
pub fn shell_args(instance: &str, user: Option<&str>, script: &str) -> Vec<String> {
    let mut args = vec!["-d".to_owned(), instance.to_owned()];
    if let Some(user) = user {
        args.extend(["-u".to_owned(), user.to_owned()]);
    }
    args.extend(
        ["--cd", "~", "-e", "bash", "-lc"]
            .into_iter()
            .map(str::to_owned),
    );
    args.push(format!(
        "source <(printf %s {} | base64 -d)",
        base64(script.as_bytes())
    ));
    args
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// What WSLAgent remembers about an environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvRecord {
    pub env: String,
    pub instance: String,
    pub distro: String,
    pub user: String,
    pub isolation: Isolation,
    pub location: PathBuf,
    pub created_at_unix: u64,
    /// Installed agents and when they were (last) installed.
    #[serde(default)]
    pub agents: BTreeMap<String, AgentRecord>,
    pub wslagent_version: String,
    #[serde(default)]
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRecord {
    pub installed_at_unix: u64,
}

impl EnvRecord {
    /// Merge a successfully executed plan into the existing record (if any).
    pub fn after_install(existing: Option<EnvRecord>, plan: &Plan) -> EnvRecord {
        let mut record = existing.unwrap_or_else(|| EnvRecord {
            env: plan.env.clone(),
            instance: plan.instance.clone(),
            distro: plan.distro.clone(),
            user: plan.user.clone(),
            isolation: plan.isolation,
            location: plan.location.clone(),
            created_at_unix: now_unix(),
            agents: BTreeMap::new(),
            wslagent_version: String::new(),
            proxy: None,
        });
        record.user = plan.user.clone();
        record.isolation = plan.isolation;
        record.proxy = plan.proxy.clone();
        record.wslagent_version = env!("CARGO_PKG_VERSION").to_owned();
        for agent in &plan.agents {
            record.agents.insert(
                agent.clone(),
                AgentRecord {
                    installed_at_unix: now_unix(),
                },
            );
        }
        record
    }
}

fn envs_dir() -> PathBuf {
    data_dir().join("state").join("envs")
}

pub fn save_env(record: &EnvRecord) -> std::io::Result<()> {
    let dir = envs_dir();
    std::fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(format!("{}.json", record.env)), json)
}

pub fn load_env(env: &str) -> Option<EnvRecord> {
    let text = std::fs::read_to_string(envs_dir().join(format!("{env}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// All recorded environments, sorted by name.
pub fn list_envs() -> Vec<EnvRecord> {
    let Ok(entries) = std::fs::read_dir(envs_dir()) else {
        return Vec::new();
    };
    let mut envs: Vec<EnvRecord> = entries
        .filter_map(|e| std::fs::read_to_string(e.ok()?.path()).ok())
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect();
    envs.sort_by(|a, b| a.env.cmp(&b.env));
    envs
}

pub fn delete_env(env: &str) {
    let _ = std::fs::remove_file(envs_dir().join(format!("{env}.json")));
}

/// Remove the instance directory if `wsl --unregister` left it empty.
pub fn cleanup_location(location: &Path) {
    let _ = std::fs::remove_dir(location);
}

#[derive(Debug)]
pub enum Event<'a> {
    Start {
        index: usize,
        total: usize,
        step: &'a Step,
    },
    Skipped {
        index: usize,
        total: usize,
        step: &'a Step,
        reason: &'static str,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("无法启动 wsl.exe（步骤：{title}）：{source}")]
    Spawn {
        title: String,
        source: std::io::Error,
    },
    #[error("步骤“{title}”失败，退出码 {code}")]
    Failed { title: String, code: i32 },
}

#[cfg(windows)]
pub fn execute(plan: &Plan, mut on_event: impl FnMut(Event<'_>)) -> Result<(), ExecError> {
    use crate::wsl;
    use std::collections::HashMap;

    let user_check = |script: &str| {
        wsl::run_quiet(&shell_args(&plan.instance, Some(&plan.user), script)).unwrap_or(false)
    };
    let total = plan.steps.len();
    let mut already_installed: HashMap<&str, bool> = HashMap::new();

    for (index, step) in plan.steps.iter().enumerate() {
        if step.phase == Phase::Install
            && let Some(agent) = step.agent.as_deref()
        {
            let installed = *already_installed.entry(agent).or_insert_with(|| {
                plan.installed_checks
                    .get(agent)
                    .is_some_and(|check| user_check(check))
            });
            if installed {
                on_event(Event::Skipped {
                    index,
                    total,
                    step,
                    reason: "已安装，跳过（加 --reinstall 可强制重装）",
                });
                continue;
            }
        }
        if let Some(check) = &step.check
            && user_check(check)
        {
            on_event(Event::Skipped {
                index,
                total,
                step,
                reason: "检查已满足，跳过",
            });
            continue;
        }

        on_event(Event::Start { index, total, step });
        let args = match &step.action {
            Action::Wsl(args) => args.clone(),
            Action::Shell {
                as_root, script, ..
            } => {
                let user = if *as_root { "root" } else { plan.user.as_str() };
                shell_args(&plan.instance, Some(user), script)
            }
        };
        let status = wsl::run_inherited(&args).map_err(|source| ExecError::Spawn {
            title: step.title.clone(),
            source,
        })?;
        if !status.success() {
            return Err(ExecError::Failed {
                title: step.title.clone(),
                code: status.code().unwrap_or(-1),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(id: &str, apt: &str) -> Recipe {
        let text = format!(
            r#"
schema: 1
id: {id}
name: {id}-name
vendor: Example
category: coding-agent
status: stable
homepage: https://example.com
docs: https://example.com/docs
summary: {{ zh: 示例, en: Demo }}
requires:
  packages:
    apt: [{apt}]
install:
  method: script
  steps:
    - run: curl -fsSL https://get.example.com/{id}.sh | bash
  post_install:
    - run: {id} onboard
      interactive: true
bin: {id}
path: ~/.{id}/bin
verify: {id} --version
uninstall:
  - rm -f ~/.local/bin/{id}
purge:
  - rm -rf ~/.{id}
launch: {id}
verified_at: 2026-12-02
"#
        );
        serde_norway::from_str(&text).unwrap()
    }

    fn opts() -> Options {
        Options {
            env: DEFAULT_ENV.to_owned(),
            distro: DEFAULT_DISTRO.to_owned(),
            user: "alice".to_owned(),
            isolation: Isolation::Standard,
            location: PathBuf::from(r"C:\wsl\default"),
            web_download: false,
            include_interactive: false,
            reinstall: false,
            proxy: None,
        }
    }

    #[test]
    fn proxy_is_configured_before_packages_or_removed() {
        let a = recipe("alpha", "bzip2");
        let with_proxy = Options {
            proxy: Some("http://127.0.0.1:10808".into()),
            ..opts()
        };
        let p = plan(&[&a], &with_proxy, true).unwrap();
        assert_eq!(p.steps[0].title, "配置网络代理");
        assert_eq!(p.steps[1].title, "安装基础依赖");
        let Action::Shell {
            script, as_root, ..
        } = &p.steps[0].action
        else {
            panic!("proxy step should be a shell step");
        };
        assert!(as_root);
        assert!(script.contains(PROXY_PROFILE));
        assert!(script.contains("export http_proxy='http://127.0.0.1:10808'"));
        assert_eq!(p.proxy.as_deref(), Some("http://127.0.0.1:10808"));

        let p = plan(&[&a], &opts(), true).unwrap();
        let Action::Shell { script, .. } = &p.steps[0].action else {
            panic!("proxy step should be a shell step");
        };
        assert_eq!(script, &format!("rm -f {PROXY_PROFILE}\n"));
    }

    #[test]
    fn proxy_urls_are_validated() {
        assert!(is_valid_proxy("http://127.0.0.1:10808"));
        assert!(is_valid_proxy("socks5h://user:pass@proxy.local:1080"));
        assert!(is_valid_proxy("http://[::1]:8080"));
        assert!(!is_valid_proxy("127.0.0.1:10808"));
        assert!(!is_valid_proxy("ftp://x"));
        assert!(!is_valid_proxy("http://x;rm -rf /"));
        assert!(!is_valid_proxy("http://"));
    }

    #[test]
    fn new_env_plan_sets_up_once_then_installs_each_agent() {
        let (a, b) = (recipe("alpha", "bzip2"), recipe("beta", "jq"));
        let plan = plan(&[&a, &b], &opts(), false).unwrap();
        assert!(plan.creates_instance);
        assert_eq!(plan.instance, "wslagent-default");
        assert_eq!(plan.agents, ["alpha", "beta"]);

        let summary: Vec<(Phase, Option<&str>)> = plan
            .steps
            .iter()
            .map(|s| (s.phase, s.agent.as_deref()))
            .collect();
        let setup = (Phase::Setup, None);
        assert_eq!(
            summary,
            [
                setup,
                setup,
                setup,
                setup,
                setup,
                setup,
                setup,
                (Phase::Install, Some("alpha")),
                (Phase::Verify, Some("alpha")),
                (Phase::Install, Some("beta")),
                (Phase::Verify, Some("beta")),
            ]
        );
        assert!(plan.steps[0].display.contains("--name wslagent-default"));
        assert!(plan.steps[0].display.contains("--no-launch"));
        assert_eq!(plan.deferred.len(), 2);
        assert_eq!(plan.deferred[0].command, "alpha onboard");
        assert!(plan.installed_checks.is_empty());
    }

    #[test]
    fn existing_env_skips_creation_and_checks_each_agent() {
        let a = recipe("alpha", "bzip2");
        let plan = plan(&[&a], &opts(), true).unwrap();
        assert!(!plan.creates_instance);
        assert!(!plan.steps[0].display.starts_with("wsl --install"));
        assert!(plan.installed_checks.contains_key("alpha"));

        let reinstall = Options {
            reinstall: true,
            include_interactive: true,
            ..opts()
        };
        let plan = super::plan(&[&a], &reinstall, true).unwrap();
        assert!(plan.installed_checks.is_empty());
        assert!(plan.deferred.is_empty());
        assert!(plan.steps.iter().any(|s| s.phase == Phase::PostInstall));
    }

    #[test]
    fn rejects_empty_selection_and_runtime_requirements() {
        assert!(matches!(
            plan(&[], &opts(), false),
            Err(PlanError::NothingSelected)
        ));
        let mut r = recipe("alpha", "bzip2");
        r.requires.runtime.insert("node".into(), ">=20".into());
        assert!(matches!(
            plan(&[&r], &opts(), false),
            Err(PlanError::UnsupportedRuntime { .. })
        ));
    }

    #[test]
    fn package_lists_merge_all_recipes_without_duplicates() {
        let (a, b, c) = (
            recipe("alpha", "bzip2"),
            recipe("beta", "jq"),
            recipe("gamma", "bzip2"),
        );
        assert_eq!(
            package_list(&[&a, &b, &c], "apt"),
            [
                "curl",
                "ca-certificates",
                "git",
                "bash",
                "sudo",
                "bzip2",
                "jq"
            ]
        );
        assert!(package_list(&[&a], "apk").contains(&"shadow".to_owned()));
        assert!(
            packages_script(&[&a])
                .contains("apt-get install -y -q curl ca-certificates git bash sudo bzip2")
        );
    }

    #[test]
    fn wsl_conf_per_isolation_level() {
        let permissive = wsl_conf(Isolation::Permissive, "alice");
        assert!(permissive.contains("systemd=true") && permissive.contains("default=alice"));
        assert!(!permissive.contains("[automount]"));
        let standard = wsl_conf(Isolation::Standard, "alice");
        assert!(standard.contains("[automount]\nenabled=false"));
        assert!(standard.contains("appendWindowsPath=false"));
        assert!(!standard.contains("[interop]\nenabled=false"));
        assert!(wsl_conf(Isolation::Strict, "alice").contains("[interop]\nenabled=false"));
    }

    #[test]
    fn agent_script_sets_path_and_env() {
        let mut r = recipe("demo", "bzip2");
        r.install.env.insert("EMPTY".into(), String::new());
        r.install.env.insert("MODE".into(), "it's".into());
        let s = agent_script(&r, "demo --version");
        assert!(s.contains("export PATH=\"$HOME/.local/bin:$HOME/bin:$HOME/.demo/bin:$PATH\""));
        assert!(s.contains(r"export MODE='it'\''s'"));
        assert!(!s.contains("EMPTY"));
        assert!(s.ends_with("demo --version\n"));
    }

    #[test]
    fn launch_script_quotes_arguments() {
        let s = launch_script(
            &recipe("demo", "bzip2"),
            &["-p".into(), "fix the bug; rm -rf /".into()],
        );
        assert!(s.contains("exec demo '-p' 'fix the bug; rm -rf /'"));
        assert!(s.contains("cd \"$HOME/workspace\""));
    }

    #[test]
    fn uninstall_script_optionally_purges() {
        let r = recipe("demo", "bzip2");
        let plain = uninstall_script(&r, false).unwrap();
        assert!(plain.contains("rm -f ~/.local/bin/demo") && !plain.contains("rm -rf ~/.demo"));
        assert!(
            uninstall_script(&r, true)
                .unwrap()
                .contains("rm -rf ~/.demo")
        );
        let mut none = r.clone();
        none.uninstall.clear();
        assert!(uninstall_script(&none, true).is_none());
    }

    #[test]
    fn env_record_merges_agents() {
        let (a, b) = (recipe("alpha", "x"), recipe("beta", "y"));
        let first = EnvRecord::after_install(None, &plan(&[&a], &opts(), false).unwrap());
        assert_eq!(first.agents.keys().collect::<Vec<_>>(), ["alpha"]);
        let strict = Options {
            isolation: Isolation::Strict,
            ..opts()
        };
        let second = EnvRecord::after_install(Some(first), &plan(&[&b], &strict, true).unwrap());
        assert_eq!(second.agents.keys().collect::<Vec<_>>(), ["alpha", "beta"]);
        assert_eq!(second.isolation, Isolation::Strict);
    }

    #[test]
    fn shell_args_encode_script() {
        let args = shell_args("wslagent-default", Some("root"), "echo hi\n");
        assert_eq!(&args[..4], ["-d", "wslagent-default", "-u", "root"]);
        assert_eq!(
            args.last().unwrap(),
            "source <(printf %s ZWNobyBoaQo= | base64 -d)"
        );
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn names_are_validated_and_sanitized() {
        assert!(is_valid_env_name("default"));
        assert!(is_valid_env_name("sandbox-2"));
        assert!(!is_valid_env_name("My Env"));
        assert_eq!(sanitize_user("Administrator"), "administrator");
        assert_eq!(sanitize_user("张三"), "agent");
        assert_eq!(sanitize_user("1Bob.Smith"), "bobsmith");
        assert_eq!(sanitize_user("root"), "agent");
    }
}
