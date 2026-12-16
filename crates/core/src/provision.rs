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
    /// Nobody is at the terminal: run steps without one, so an installer
    /// that asks a question on /dev/tty gets "no" instead of waiting forever.
    pub unattended: bool,
    /// Run the install steps even for agents that already verify.
    pub reinstall: bool,
    /// Proxy for everything inside the environment (package managers,
    /// installers and the agents themselves), e.g. `http://127.0.0.1:10808`.
    pub proxy: Option<String>,
    /// Download mirror for apt, Node.js, npm and PyPI (for networks in mainland China).
    pub mirror: Option<Mirror>,
}

/// Download mirrors in mainland China. Used for apt (Ubuntu / Debian),
/// Node.js downloads, the npm registry and PyPI (pip, uv); agent installers still download
/// from their official sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mirror {
    /// 清华大学 TUNA
    Tuna,
    /// 中国科学技术大学
    Ustc,
    /// 阿里云
    Aliyun,
}

impl Mirror {
    pub fn as_str(self) -> &'static str {
        match self {
            Mirror::Tuna => "tuna",
            Mirror::Ustc => "ustc",
            Mirror::Aliyun => "aliyun",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mirror::Tuna => "清华大学 TUNA 镜像",
            Mirror::Ustc => "中科大镜像",
            Mirror::Aliyun => "阿里云镜像",
        }
    }

    /// Base URL under which `ubuntu/`, `debian/` etc. live.
    pub fn apt_base(self) -> &'static str {
        match self {
            Mirror::Tuna => "https://mirrors.tuna.tsinghua.edu.cn",
            Mirror::Ustc => "https://mirrors.ustc.edu.cn",
            Mirror::Aliyun => "https://mirrors.aliyun.com",
        }
    }

    /// Mirror of `https://nodejs.org/dist` (same layout, incl. index.tab and SHASUMS256.txt).
    pub fn node_dist(self) -> &'static str {
        match self {
            Mirror::Tuna => "https://mirrors.tuna.tsinghua.edu.cn/nodejs-release",
            Mirror::Ustc | Mirror::Aliyun => "https://npmmirror.com/mirrors/node",
        }
    }

    /// PyPI simple index, used by pip and uv (Aider's installer).
    pub fn pypi_index(self) -> &'static str {
        match self {
            Mirror::Tuna => "https://pypi.tuna.tsinghua.edu.cn/simple",
            Mirror::Ustc => "https://mirrors.ustc.edu.cn/pypi/simple",
            Mirror::Aliyun => "https://mirrors.aliyun.com/pypi/simple",
        }
    }
}

/// npm registry used with any [`Mirror`].
pub const NPM_MIRROR: &str = "https://registry.npmmirror.com";

impl fmt::Display for Mirror {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Mirror {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "tuna" => Ok(Mirror::Tuna),
            "ustc" => Ok(Mirror::Ustc),
            "aliyun" => Ok(Mirror::Aliyun),
            other => Err(format!("未知的镜像 {other}，可选 tuna、ustc、aliyun")),
        }
    }
}

/// apt source files WSLAgent may rewrite (a `.wslagent-orig` backup is kept).
const APT_SOURCES: &str = "/etc/apt/sources.list.d/ubuntu.sources /etc/apt/sources.list.d/debian.sources /etc/apt/sources.list.d/0000debian.sources /etc/apt/sources.list";

/// Where the PyPI mirror settings live; sourced by every login shell.
pub const MIRROR_PROFILE: &str = "/etc/profile.d/wslagent-mirror.sh";

/// dnf5 (Fedora 41 and later) applies the files in this directory on top of
/// the distro's own repository files, wherever those live.
const DNF_OVERRIDE: &str = "/etc/dnf/repos.override.d/99-wslagent.repo";
/// Backed up like the apt source files.
const PACMAN_MIRRORLIST: &str = "/etc/pacman.d/mirrorlist";

/// Root script that points apt, dnf (Fedora), pacman (Arch Linux), pip and uv
/// at `mirror`, or with `None` restores the original sources if WSLAgent
/// changed them and drops the PyPI settings. Other package managers and
/// distros are left alone.
pub fn mirror_script(mirror: Option<Mirror>) -> String {
    match mirror {
        Some(m) => format!(
            r#"set -e
for f in {APT_SOURCES}; do
  [ -f "$f" ] || continue
  [ -f "$f.wslagent-orig" ] || cp "$f" "$f.wslagent-orig"
  sed -E 's#https?://(archive|security|ports)\.ubuntu\.com/ubuntu(-ports)?/?#{base}/ubuntu\2/#g; s#https?://(deb|security)\.debian\.org/debian(-security)?/?#{base}/debian\2/#g' "$f.wslagent-orig" > "$f"
done
if [ -d /etc/dnf/repos.override.d ] && grep -q '^ID=fedora$' /etc/os-release; then
  cat > {DNF_OVERRIDE} <<'WSLAGENT_EOF'
# 由 WSLAgent 生成：dnf 使用 {label}
[fedora]
baseurl={base}/fedora/releases/$releasever/Everything/$basearch/os/
metalink=
[updates]
baseurl={base}/fedora/updates/$releasever/Everything/$basearch/
metalink=
WSLAGENT_EOF
fi
f={PACMAN_MIRRORLIST}
if [ -f "$f" ] && grep -q '^ID=arch$' /etc/os-release; then
  [ -f "$f.wslagent-orig" ] || cp "$f" "$f.wslagent-orig"
  echo 'Server = {base}/archlinux/$repo/os/$arch' > "$f"
fi
cat > {MIRROR_PROFILE} <<'WSLAGENT_EOF'
# 由 WSLAgent 生成：pip 和 uv 使用 {label}
export PIP_INDEX_URL={pypi} UV_DEFAULT_INDEX={pypi}
WSLAGENT_EOF
"#,
            base = m.apt_base(),
            label = m.label(),
            pypi = m.pypi_index(),
        ),
        None => format!(
            r#"for f in {APT_SOURCES} {PACMAN_MIRRORLIST}; do
  if [ -f "$f.wslagent-orig" ]; then mv -f "$f.wslagent-orig" "$f"; fi
done
rm -f {MIRROR_PROFILE} {DNF_OVERRIDE}
"#
        ),
    }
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

/// Root script that writes (or, with `None`, removes) the environment's proxy settings.
pub fn proxy_setup_script(proxy: Option<&str>) -> String {
    match proxy {
        Some(url) => proxy_script(url),
        None => format!("rm -f {PROXY_PROFILE}\n"),
    }
}

/// Share names become directory names under `~/workspace`.
pub fn is_valid_share_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Default share name for a Windows folder: its last path component,
/// reduced to the characters [`is_valid_share_name`] allows.
pub fn default_share_name(windows_path: &Path) -> String {
    let base = windows_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches(['-', '.'])
        .to_owned();
    if name.is_empty() {
        "windows".to_owned()
    } else {
        name
    }
}

/// `C:\Users\me\My Code` → `C:/Users/me/My\040Code` for the fstab source field.
/// `None` unless it is an absolute drive path.
pub fn fstab_source(windows_path: &Path) -> Option<String> {
    let s = windows_path.to_str()?.trim_end_matches(['\\', '/']);
    let b = s.as_bytes();
    if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' {
        return None;
    }
    let s = if s.len() == 2 {
        format!("{s}/")
    } else {
        s.to_owned()
    };
    // Characters bash or fstab would interpret inside the generated line.
    if s.chars().any(|c| c.is_control() || "#$`\"'".contains(c)) {
        return None;
    }
    Some(
        s.replace('\\', "/")
            .replace(' ', "\\040")
            .replace('\t', "\\011"),
    )
}

fn share_marker(name: &str) -> String {
    format!("# wslagent-share:{name}")
}

/// [`share_marker`] as a sed regex (dots in names matched literally).
/// sed address for the marker line. Used as `\|...|`: the marker contains
/// `#`, and share names cannot contain `|`.
fn share_marker_regex(name: &str) -> String {
    share_marker(name).replace('.', "\\.")
}

/// Root script that mounts a Windows folder at `~user/workspace/<name>` now
/// and on every boot (an `/etc/fstab` entry, which WSL processes even with
/// automount disabled).
pub fn share_script(user: &str, source: &str, name: &str) -> String {
    let marker = share_marker(name);
    let pattern = share_marker_regex(name);
    format!(
        r#"set -e
U={user}
H=$(getent passwd "$U" | cut -d: -f6)
T="$H/workspace/{name}"
if mountpoint -q "$T"; then umount "$T"; fi
sed -i '\|^{pattern}$|,+1d' /etc/fstab
mkdir -p "$T"
chown "$U": "$T"
printf '%s\n%s\n' '{marker}' "{source} $T drvfs metadata,uid=$(id -u "$U"),gid=$(id -g "$U"),noatime,x-mount.mkdir 0 0" >> /etc/fstab
mount "$T"
echo "已挂载到 $T"
"#
    )
}

/// Root script that unmounts a share and removes its `/etc/fstab` entry.
pub fn unshare_script(user: &str, name: &str) -> String {
    let pattern = share_marker_regex(name);
    format!(
        r#"set -e
H=$(getent passwd {user} | cut -d: -f6)
T="$H/workspace/{name}"
if mountpoint -q "$T"; then umount "$T"; fi
sed -i '\|^{pattern}$|,+1d' /etc/fstab
rmdir "$T" 2>/dev/null || true
"#
    )
}

/// Script that checks HTTPS access to each host from inside the environment,
/// in parallel. Prints `PROXY <url>` and then `OK <host>` or `FAIL <host>`
/// per host. Any HTTP response counts as reachable.
pub fn network_probe_script(hosts: &[String]) -> String {
    let hosts: Vec<String> = hosts
        .iter()
        .filter(|h| {
            !h.is_empty()
                && h.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
        .cloned()
        .collect();
    format!(
        r#"echo "PROXY ${{https_proxy:-}}"
for h in {}; do
  ( if curl -sS -o /dev/null -m 10 "https://$h" 2>/dev/null; then echo "OK $h"; else echo "FAIL $h"; fi ) &
done
wait
"#,
        hosts.join(" ")
    )
}

/// Parse [`network_probe_script`] output into (proxy, reachable, unreachable).
pub fn parse_network_probe(output: &str) -> (Option<String>, Vec<String>, Vec<String>) {
    let (mut proxy, mut ok, mut failed) = (None, Vec::new(), Vec::new());
    for line in output.lines().map(str::trim) {
        if let Some(p) = line.strip_prefix("PROXY") {
            let p = p.trim();
            proxy = (!p.is_empty()).then(|| p.to_owned());
        } else if let Some(h) = line.strip_prefix("OK ") {
            ok.push(h.to_owned());
        } else if let Some(h) = line.strip_prefix("FAIL ") {
            failed.push(h.to_owned());
        }
    }
    ok.sort();
    failed.sort();
    (proxy, ok, failed)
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
    /// Language runtimes (Node.js) shared by the agents that need them.
    Runtime,
    Install,
    PostInstall,
    Verify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run `wsl.exe` with these arguments.
    Wsl(Vec<String>),
    /// Create the instance: download the distro image ourselves (see
    /// [`crate::distro`]) and, if that fails, run `wsl.exe` with these
    /// `--install` arguments. Used when a mirror or proxy is set, which
    /// `wsl --install` knows nothing about.
    CreateInstance(Vec<String>),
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
    pub mirror: Option<Mirror>,
    pub unattended: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("没有选择任何 Agent")]
    NothingSelected,
    #[error("{agent} 需要运行环境 {runtime}，目前只能自动安装 Node.js（写法如 node: \">=20\"）")]
    UnsupportedRuntime { agent: String, runtime: String },
}

/// Build the plan that installs `recipes` into the environment `opts.env`.
pub fn plan(recipes: &[&Recipe], opts: &Options, instance_exists: bool) -> Result<Plan, PlanError> {
    if recipes.is_empty() {
        return Err(PlanError::NothingSelected);
    }
    let node_major = node_requirement(recipes)?;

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
        let mut step = setup_wsl_step(format!("创建 WSL 实例 {instance}（{}）", opts.distro), args);
        let source = match (opts.mirror, &opts.proxy) {
            (Some(m), _) => Some(format!("优先从{}下载发行版镜像", m.label())),
            (None, Some(_)) => Some("通过代理下载发行版镜像".to_owned()),
            (None, None) => None,
        };
        if let Some(source) = source {
            let Action::Wsl(args) = step.action else {
                unreachable!("setup_wsl_step builds a Wsl action")
            };
            step.display = format!("（{source}）{}", step.display);
            step.action = Action::CreateInstance(args);
        }
        steps.push(step);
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
            proxy_setup_script(None),
        )),
    }
    steps.push(match opts.mirror {
        Some(m) => root_step(
            "配置软件源镜像",
            format!(
                "系统软件源、pip 和 uv 使用{}（{}）",
                m.label(),
                m.apt_base()
            ),
            mirror_script(Some(m)),
        ),
        None => root_step(
            "检查软件源设置",
            "使用发行版官方软件源".to_owned(),
            mirror_script(None),
        ),
    });
    let mut packages = root_step(
        "安装基础依赖",
        format!(
            "{}（按发行版的包管理器安装）",
            package_list(recipes, "apt").join(" ")
        ),
        packages_script(recipes),
    );
    // Skip the package index refresh entirely when everything is there.
    packages.check = Some(packages_installed_check(recipes));
    steps.push(packages);
    steps.push(root_step(
        &format!("创建用户 {}", opts.user),
        format!("useradd -m {}，加入 sudo 组并免密码 sudo", opts.user),
        user_script(&opts.user),
    ));
    steps.push(root_step(
        "写入 /etc/wsl.conf",
        format!(
            "隔离等级：{}；启用 systemd（内容不变时不改动）",
            opts.isolation.label()
        ),
        wsl_conf_script(&wsl_conf(opts.isolation, &opts.user)),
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
    let mut restart = setup_wsl_step(
        "重启实例，使配置生效".to_owned(),
        vec!["--terminate".to_owned(), instance.clone()],
    );
    // Only when /etc/wsl.conf changed since the instance booted, so adding an
    // agent to an environment does not kill the agents running in it.
    restart.display = format!("{}（仅在 /etc/wsl.conf 有变化时）", restart.display);
    restart.check = Some(format!("! test -e {RESTART_MARKER}"));
    steps.push(restart);
    if opts.isolation != Isolation::Permissive {
        // The first boot (before /etc/wsl.conf existed) mounted the Windows
        // drives, leaving empty /mnt/c etc. behind once automount is off.
        steps.push(root_step(
            "清理 Windows 磁盘挂载点",
            "删除 /mnt 下已不再挂载的空盘符目录（如 /mnt/c）".to_owned(),
            CLEAN_MOUNTS_SCRIPT.to_owned(),
        ));
    }

    if let Some(min) = node_major {
        steps.push(Step {
            phase: Phase::Runtime,
            agent: None,
            title: format!("安装 Node.js（≥ {}）", version_label(min)),
            display: format!(
                "从 {} 下载 Node.js LTS 到 {NODE_HOME}，校验 SHA-256；已有合适版本时跳过",
                opts.mirror.map_or("nodejs.org", Mirror::node_dist)
            ),
            action: Action::Shell {
                as_root: false,
                script: as_user(
                    None,
                    &BTreeMap::new(),
                    &node_install_script(min, opts.mirror),
                ),
                interactive: false,
            },
            // The script skips the download itself when Node.js is new enough,
            // but always (re)applies the npm prefix and PATH settings.
            check: None,
        });
    }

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
        mirror: opts.mirror,
        unattended: opts.unattended,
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
    if let Some(line) = profile_path_line(recipe) {
        // Not an Install-phase step: environments that already have the
        // agent get the line too.
        let command = format!(
            "grep -qxF {q} ~/.profile 2>/dev/null || printf '%s\\n' {q} >> ~/.profile",
            q = shell_quote(&line)
        );
        steps.push(Step {
            display: format!("在 ~/.profile 中加入：{line}"),
            ..user_step(
                Phase::Verify,
                format!("把 {} 加入 PATH", recipe.name),
                &command,
                false,
                None,
            )
        });
    }
    let title = format!("验证 {}", recipe.name);
    steps.push(user_step(Phase::Verify, title, &recipe.verify, false, None));
}

/// For a recipe whose binary lives outside `~/.local/bin` (always on PATH),
/// the `~/.profile` line that puts it on PATH in every login shell. Ends in a
/// `# wslagent:<id>` marker so uninstalling can remove it.
pub fn profile_path_line(recipe: &Recipe) -> Option<String> {
    let path = recipe.path.as_deref()?.trim_end_matches('/');
    let path = path.replacen('~', "$HOME", 1);
    if path == "$HOME/.local/bin" {
        return None;
    }
    Some(format!(
        "export PATH=\"{path}:$PATH\"  # wslagent:{}",
        recipe.id
    ))
}

/// Where WSLAgent installs Node.js for the user (`~/.local/share/wslagent/node`).
pub const NODE_HOME: &str = "~/.local/share/wslagent/node";

/// The highest Node.js major version any selected recipe asks for, or an
/// error for runtimes WSLAgent cannot install.
fn node_requirement(recipes: &[&Recipe]) -> Result<Option<[u32; 3]>, PlanError> {
    let mut major = None;
    for recipe in recipes {
        for (name, version) in &recipe.requires.runtime {
            let parsed = (name == "node")
                .then(|| parse_min_version(version))
                .flatten();
            let Some(m) = parsed else {
                return Err(PlanError::UnsupportedRuntime {
                    agent: recipe.name.clone(),
                    runtime: format!("{name} {version}"),
                });
            };
            major = major.max(Some(m));
        }
    }
    Ok(major)
}

/// `">=20"` → `[20, 0, 0]`, `">= 24.16.0"` → `[24, 16, 0]`, `"v20.3"` → `[20, 3, 0]`.
fn parse_min_version(spec: &str) -> Option<[u32; 3]> {
    let spec = spec.trim();
    let spec = spec.strip_prefix(">=").unwrap_or(spec).trim();
    let spec = spec.strip_prefix('v').unwrap_or(spec);
    let mut version = [0; 3];
    let mut parts = spec.split('.');
    for (i, part) in parts.by_ref().take(3).enumerate() {
        version[i] = part.parse().ok()?;
    }
    parts.next().is_none().then_some(version)
}

/// `[24, 0, 0]` → `24`, `[24, 16, 0]` → `24.16.0`.
fn version_label([major, minor, patch]: [u32; 3]) -> String {
    if minor == 0 && patch == 0 {
        major.to_string()
    } else {
        format!("{major}.{minor}.{patch}")
    }
}

/// Unless `node` (at least version `major`) is already on PATH, download the
/// newest Node.js LTS release (at least `major`) from nodejs.org, verify it
/// against SHASUMS256.txt and unpack it into [`NODE_HOME`]. Then, always,
/// point global npm packages at `~/.local` (they survive Node upgrades and
/// land on PATH via `~/.local/bin`) and put Node on PATH in `~/.profile`.
fn node_install_script(min: [u32; 3], mirror: Option<Mirror>) -> String {
    let [major, minor, patch] = min;
    let min_label = version_label(min);
    let base = mirror.map_or("https://nodejs.org/dist", Mirror::node_dist);
    let registry = match mirror {
        Some(_) => format!("npm config set registry {NPM_MIRROR}"),
        None => "npm config delete registry".to_owned(),
    };
    format!(
        r#"set -euo pipefail
case "$(uname -m)" in
  x86_64) arch=x64 ;;
  aarch64) arch=arm64 ;;
  *) echo "不支持的 CPU 架构：$(uname -m)" >&2; exit 1 ;;
esac
dest="$HOME/.local/share/wslagent/node"
have=$(node -v 2>/dev/null || true)
have=${{have#v}}
min={major}.{minor}.{patch}
if [ -n "$have" ] && [ "$(printf '%s\n%s\n' "$min" "$have" | sort -V | head -n1)" = "$min" ]; then
  echo "已有 Node.js v$have，跳过下载"
else
base={base}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# index.tab 按版本从新到旧排列；第 10 列是 LTS 代号，非 LTS 为 "-"。
# 先存成文件再查找：awk 找到后提前退出，直接接管道会让 curl 写入失败。
curl -fsSL -o "$tmp/index.tab" "$base/index.tab"
ver=$(awk -F'\t' -v M={major} -v m={minor} -v P={patch} '
  NR > 1 {{ if ($1 ~ /-/) next   # 跳过 alpha / rc 等预发布版本
           split(substr($1, 2), p, ".")
           if (p[1] + 0 < M || (p[1] + 0 == M && (p[2] + 0 < m || (p[2] + 0 == m && p[3] + 0 < P)))) next
           if ($10 != "-") {{ print $1; found = 1; exit }}
           if (any == "") any = $1 }}
  END {{ if (!found && any != "") print any }}' "$tmp/index.tab")
if [ -z "$ver" ]; then echo "$base 上没有找到 ≥ {min_label} 的 Node.js 版本" >&2; exit 1; fi
file="node-$ver-linux-$arch.tar.gz"
echo "下载 Node.js $ver ($file)"
curl -fsSL -o "$tmp/$file" "$base/$ver/$file"
curl -fsSL -o "$tmp/SHASUMS256.all" "$base/$ver/SHASUMS256.txt"
grep "  $file\$" "$tmp/SHASUMS256.all" > "$tmp/SHASUMS256.txt"
(cd "$tmp" && sha256sum -c --quiet SHASUMS256.txt)
rm -rf "$dest.new"
mkdir -p "$dest.new"
tar -xzf "$tmp/$file" -C "$dest.new" --strip-components=1
"$dest.new/bin/node" -v >/dev/null   # 确认能运行（依赖库齐全）再替换旧版本
rm -rf "$dest"
mv "$dest.new" "$dest"
fi
export PATH="$dest/bin:$PATH"
npm config set prefix "$HOME/.local"
{registry}
line='export PATH="$HOME/.local/bin:$HOME/.local/share/wslagent/node/bin:$PATH"'
grep -qF "$line" "$HOME/.profile" 2>/dev/null || printf '\n# 由 WSLAgent 添加\n%s\n' "$line" >> "$HOME/.profile"
echo "Node.js $(node -v)，npm $(npm -v)"
"#
    )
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

/// Left by [`wsl_conf_script`] when /etc/wsl.conf changed. /run is a tmpfs,
/// so the marker disappears once the instance restarts.
const RESTART_MARKER: &str = "/run/wslagent-restart-needed";

/// Root script that writes `/etc/wsl.conf` only if its content differs, and
/// then leaves [`RESTART_MARKER`].
fn wsl_conf_script(conf: &str) -> String {
    format!(
        r#"set -e
new=$(mktemp)
cat > "$new" <<'WSLAGENT_EOF'
{conf}WSLAGENT_EOF
if cmp -s "$new" /etc/wsl.conf; then
  rm -f "$new"
  echo "/etc/wsl.conf 没有变化"
else
  chmod 644 "$new"
  mv "$new" /etc/wsl.conf
  touch {RESTART_MARKER}
  echo "/etc/wsl.conf 已更新，需要重启实例"
fi
"#
    )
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

/// Remove `/mnt/<drive letter>` directories that are empty and not mounted.
/// `rmdir` only removes empty directories, so nothing with content is touched.
const CLEAN_MOUNTS_SCRIPT: &str = r#"for d in /mnt/?; do
  [ -d "$d" ] || continue
  mountpoint -q "$d" || rmdir "$d" 2>/dev/null || true
done
"#;

/// Base packages plus every selected recipe's required and optional packages
/// for one package manager, without duplicates.
fn package_list(recipes: &[&Recipe], manager: &str) -> Vec<String> {
    let mut pkgs: Vec<String> = BASE_PACKAGES.iter().map(|p| (*p).to_owned()).collect();
    if manager == "apk" {
        pkgs.push("shadow".to_owned()); // provides useradd on Alpine
    }
    if recipes
        .iter()
        .any(|r| r.requires.runtime.contains_key("node"))
    {
        // tar/gzip unpack Node.js; recent Node.js builds link against libatomic.
        pkgs.extend(["tar".to_owned(), "gzip".to_owned()]);
        let libatomic = match manager {
            "apt" | "zypper" => Some("libatomic1"),
            "dnf" | "apk" => Some("libatomic"),
            _ => None, // pacman: part of gcc-libs, always installed
        };
        pkgs.extend(libatomic.map(str::to_owned));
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
  # Arch Linux 的 WSL 镜像把生成签名密钥环留给首次启动向导，WSLAgent 不运行它
  # （中断过的 pacman 会留下空的密钥环，所以看里面有没有密钥）
  if [ -z "$(ls /etc/pacman.d/gnupg/private-keys-v1.d 2>/dev/null)" ] ||
    ! pacman-key --list-keys 2>/dev/null | grep -q '@archlinux.org'; then
    pacman-key --init
    pacman-key --populate
  fi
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

/// Succeeds when every package [`packages_script`] would install is
/// already installed (same package manager order).
fn packages_installed_check(recipes: &[&Recipe]) -> String {
    let p = |m| package_list(recipes, m).join(" ");
    format!(
        r#"if command -v apt-get >/dev/null 2>&1; then
  dpkg -s {apt} >/dev/null 2>&1
elif command -v dnf >/dev/null 2>&1; then
  rpm -q {dnf} >/dev/null 2>&1
elif command -v zypper >/dev/null 2>&1; then
  rpm -q {zypper} >/dev/null 2>&1
elif command -v pacman >/dev/null 2>&1; then
  pacman -Q {pacman} >/dev/null 2>&1
elif command -v apk >/dev/null 2>&1; then
  apk info -e {apk} >/dev/null 2>&1
else
  false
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
    as_user(recipe.path.as_deref(), &recipe.install.env, command)
}

/// Wrap a command run as the environment's user: PATH covers `~/.local/bin`,
/// `~/bin`, the WSLAgent-managed Node.js and `extra_path`.
fn as_user(extra_path: Option<&str>, env: &BTreeMap<String, String>, command: &str) -> String {
    let mut paths = vec![
        "$HOME/.local/bin".to_owned(),
        "$HOME/bin".to_owned(),
        NODE_HOME.replacen('~', "$HOME", 1) + "/bin",
    ];
    if let Some(path) = extra_path {
        paths.push(path.replacen('~', "$HOME", 1));
    }
    let mut script = format!(
        "set -o pipefail\nexport PATH=\"{}:$PATH\"\n",
        paths.join(":")
    );
    for (key, value) in env {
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

/// Script that updates an agent to the latest version: the recipe's `update`
/// command, or its install steps again when it has none (the official
/// installers fetch the latest release). Ends with `verify`, which prints the
/// new version for most agents.
pub fn update_script(recipe: &Recipe) -> String {
    let commands: Vec<&str> = match &recipe.update {
        Some(update) => vec![update.as_str()],
        None => recipe
            .install
            .steps
            .iter()
            .filter(|s| !s.interactive)
            .map(|s| s.run.as_str())
            .collect(),
    };
    agent_script(
        recipe,
        &format!("set -e\n{}\n{}", commands.join("\n"), recipe.verify),
    )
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
    let marker_cleanup;
    if profile_path_line(recipe).is_some() {
        marker_cleanup = format!(
            "if [ -f ~/.profile ]; then sed -i '/  # wslagent:{}$/d' ~/.profile; fi",
            recipe.id
        );
        commands.push(&marker_cleanup);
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

/// Turn [`shell_args`] into a command that runs in a new session without a
/// controlling terminal and with stdin from /dev/null, so installers cannot
/// open /dev/tty to ask questions. Falls back to plain stdin redirection
/// where `setsid -w` is unavailable (e.g. BusyBox).
pub fn without_terminal(mut args: Vec<String>) -> Vec<String> {
    const WRAPPER: &str = "if setsid -w true 2>/dev/null; then exec setsid -w \"$@\" </dev/null; \
                           else exec \"$@\" </dev/null; fi";
    if let Some(at) = args.iter().position(|a| a == "-e") {
        let wrap = ["sh", "-c", WRAPPER, "sh"].map(str::to_owned);
        args.splice(at + 1..at + 1, wrap);
    }
    args
}

pub(crate) fn base64(data: &[u8]) -> String {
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

pub fn now_unix() -> u64 {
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
    /// Windows folders mounted into `~/workspace/<name>`, by name.
    #[serde(default)]
    pub shares: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub mirror: Option<Mirror>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRecord {
    pub installed_at_unix: u64,
}

impl EnvRecord {
    /// Record that an agent was (re)installed or updated just now.
    pub fn touch_agent(&mut self, agent: &str) {
        self.agents.insert(
            agent.to_owned(),
            AgentRecord {
                installed_at_unix: now_unix(),
            },
        );
    }

    /// Merge a successfully executed plan into the existing record (if any).
    pub fn after_install(existing: Option<EnvRecord>, plan: &Plan) -> EnvRecord {
        let mut record = Self::with_settings(existing, plan);
        for agent in &plan.agents {
            record.touch_agent(agent);
        }
        record
    }

    /// The environment's settings from `plan` (user, isolation, proxy), with
    /// the installed agents unchanged. Saved before a plan runs, so a failed
    /// install still remembers e.g. `--proxy` when the user runs it again.
    pub fn with_settings(existing: Option<EnvRecord>, plan: &Plan) -> EnvRecord {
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
            shares: BTreeMap::new(),
            mirror: None,
        });
        record.user = plan.user.clone();
        record.isolation = plan.isolation;
        record.proxy = plan.proxy.clone();
        record.mirror = plan.mirror;
        record.wslagent_version = env!("CARGO_PKG_VERSION").to_owned();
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
    /// Progress worth telling the user about, e.g. falling back from a mirror.
    Note(String),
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

/// Create the instance from the distro's official `.wsl` image, downloaded
/// from the mirror if it has a copy, else from the official address (through
/// the proxy, if one is set). `Err` explains why the caller should fall back
/// to a plain `wsl --install`.
#[cfg(windows)]
fn install_from_image(plan: &Plan, on_event: &mut impl FnMut(Event<'_>)) -> Result<(), String> {
    use crate::{distro, wsl};
    use std::process::Command;

    // The proxy is meant for the environment, but usually listens on Windows.
    let proxy_args: Vec<&str> = match &plan.proxy {
        Some(p) => vec!["--proxy", p],
        None => vec![],
    };
    let fetch_info = |proxy: &[&str]| {
        let out = Command::new("curl.exe")
            .args(["-fsSL", "--connect-timeout", "15", "--max-time", "60"])
            .args(proxy)
            .arg(distro::DISTRIBUTION_INFO_URL)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        out.status.success().then_some(text)
    };
    let info = fetch_info(&proxy_args)
        .or_else(|| plan.proxy.as_ref().and_then(|_| fetch_info(&[])))
        .ok_or("无法获取微软的发行版列表")?;
    let image = distro::find_image(&info, &plan.distro)
        .ok_or_else(|| format!("发行版列表中没有 {}", plan.distro))?;

    // Mirrors are tried directly first, then, like the official address,
    // through the proxy. A partial download carries over between sources.
    let mut sources = Vec::new();
    if let Some(mirror) = plan.mirror
        && let Some(url) = distro::mirror_url(&image.url, mirror)
    {
        sources.push((url.clone(), mirror.label().to_owned(), vec![]));
        if plan.proxy.is_some() {
            let label = format!("{}（经代理）", mirror.label());
            sources.push((url, label, proxy_args.clone()));
        }
    }
    sources.push((image.url.clone(), "官方地址".to_owned(), proxy_args));

    let name = image.url.rsplit('/').next().unwrap_or("distro.wsl");
    let dir = data_dir().join("downloads");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(name);
    let mut result = Err(String::new());
    for (url, label, proxy) in &sources {
        on_event(Event::Note(format!("从{label}下载 {name}")));
        result = distro::download(
            &file,
            &image.sha256,
            |part| {
                Command::new("curl.exe")
                    .args(["-fL", "--progress-bar", "--connect-timeout", "20"])
                    // Give up on a stalled connection so it can be resumed.
                    .args(["--speed-limit", "1024", "--speed-time", "30"])
                    .args(["-C", "-"])
                    .args(proxy)
                    .arg("-o")
                    .arg(part)
                    .arg(url)
                    .status()
                    .ok()
                    .map(|s| s.code().unwrap_or(-1))
            },
            |n| {
                on_event(Event::Note("下载中断，接着已下载的部分继续".into()));
                std::thread::sleep(std::time::Duration::from_secs(u64::from(n.min(5)) * 2));
            },
        );
        match &result {
            Ok(()) => break,
            Err(reason) => on_event(Event::Note(format!("从{label}下载失败：{reason}"))),
        }
    }
    result?;

    on_event(Event::Note("SHA-256 校验通过，开始安装".into()));
    let args: Vec<String> = vec![
        "--install".into(),
        "--from-file".into(),
        file.display().to_string(),
        "--name".into(),
        plan.instance.clone(),
        "--location".into(),
        plan.location.display().to_string(),
        "--no-launch".into(),
    ];
    if wsl::run_inherited(&args).is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_file(&file);
        Ok(())
    } else {
        Err("wsl --install --from-file 失败".into())
    }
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
            Action::CreateInstance(args) => {
                match install_from_image(plan, &mut on_event) {
                    Ok(()) => continue,
                    Err(reason) => on_event(Event::Note(format!(
                        "{reason}。改用 wsl --install 下载安装"
                    ))),
                }
                args.clone()
            }
            Action::Shell {
                as_root,
                script,
                interactive,
            } => {
                let user = if *as_root { "root" } else { plan.user.as_str() };
                let args = shell_args(&plan.instance, Some(user), script);
                if plan.unattended && !interactive {
                    without_terminal(args)
                } else {
                    args
                }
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
            unattended: false,
            reinstall: false,
            proxy: None,
            mirror: None,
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
        assert_eq!(p.steps[1].title, "检查软件源设置");
        assert_eq!(p.steps[2].title, "安装基础依赖");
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
    fn network_probe_round_trip() {
        let script = network_probe_script(&["github.com".into(), "bad host;rm".into()]);
        assert!(script.contains("for h in github.com; do"));
        let (proxy, ok, failed) =
            parse_network_probe("PROXY http://127.0.0.1:10808\nOK b.com\nFAIL c.com\nOK a.com\n");
        assert_eq!(proxy.as_deref(), Some("http://127.0.0.1:10808"));
        assert_eq!(ok, ["a.com", "b.com"]);
        assert_eq!(failed, ["c.com"]);
        assert_eq!(parse_network_probe("PROXY \n").0, None);
    }

    #[test]
    fn mirror_rewrites_apt_and_node_sources() {
        let a = recipe("alpha", "bzip2");
        let p = plan(&[&a], &opts(), true).unwrap();
        let step = p
            .steps
            .iter()
            .find(|s| s.title == "检查软件源设置")
            .unwrap();
        let Action::Shell { script, .. } = &step.action else {
            panic!("mirror step should be a shell step");
        };
        assert!(script.contains("mv -f \"$f.wslagent-orig\" \"$f\""));
        assert!(script.contains(&format!("rm -f {MIRROR_PROFILE} {DNF_OVERRIDE}")));

        let mut node = recipe("beta", "jq");
        node.requires.runtime.insert("node".into(), ">=20".into());
        let tuna = Options {
            mirror: Some(Mirror::Tuna),
            ..opts()
        };
        let p = plan(&[&node], &tuna, true).unwrap();
        assert_eq!(p.mirror, Some(Mirror::Tuna));
        let titles: Vec<&str> = p.steps.iter().map(|s| s.title.as_str()).collect();
        let at = |t: &str| titles.iter().position(|x| *x == t).unwrap();
        assert!(at("配置软件源镜像") < at("安装基础依赖"));
        let Action::Shell { script, .. } = &p.steps[at("配置软件源镜像")].action else {
            panic!();
        };
        assert!(script.contains("#https://mirrors.tuna.tsinghua.edu.cn/ubuntu\\2/#g"));
        assert!(script.contains(&format!("cat > {MIRROR_PROFILE}")));
        assert!(script.contains("0000debian.sources"));
        assert!(script.contains("baseurl=https://mirrors.tuna.tsinghua.edu.cn/fedora/"));
        assert!(script.contains("tsinghua.edu.cn/archlinux/$repo/os/$arch"));
        assert!(script.contains("UV_DEFAULT_INDEX=https://pypi.tuna.tsinghua.edu.cn/simple"));
        let Action::Shell { script, .. } = &p.steps[at("安装 Node.js（≥ 20）")].action else {
            panic!();
        };
        assert!(script.contains("base=https://mirrors.tuna.tsinghua.edu.cn/nodejs-release"));
        assert!(script.contains("npm config set registry https://registry.npmmirror.com"));
        assert!(script.contains("if ($1 ~ /-/) next"));
        assert_eq!("aliyun".parse::<Mirror>(), Ok(Mirror::Aliyun));
        assert!("163".parse::<Mirror>().is_err());
    }

    #[test]
    fn mirror_makes_instance_creation_try_the_mirror() {
        let a = recipe("alpha", "bzip2");
        let tuna = Options {
            mirror: Some(Mirror::Tuna),
            ..opts()
        };
        let p = plan(&[&a], &tuna, false).unwrap();
        let Action::CreateInstance(args) = &p.steps[0].action else {
            panic!("expected CreateInstance, got {:?}", p.steps[0].action);
        };
        assert_eq!(args[..2], ["--install", "Ubuntu-24.04"]);
        assert!(p.steps[0].display.contains("清华大学 TUNA 镜像"));
        let proxied = Options {
            proxy: Some("http://127.0.0.1:10808".into()),
            ..opts()
        };
        let p = plan(&[&a], &proxied, false).unwrap();
        assert!(matches!(p.steps[0].action, Action::CreateInstance(_)));
        let p = plan(&[&a], &opts(), false).unwrap();
        assert!(matches!(p.steps[0].action, Action::Wsl(_)));
    }

    #[test]
    fn agents_outside_local_bin_get_a_profile_path_line() {
        let mut a = recipe("alpha", "bzip2");
        a.path = None;
        assert_eq!(profile_path_line(&a), None);
        a.path = Some("~/.local/bin".into());
        assert_eq!(profile_path_line(&a), None);
        a.path = Some("~/.alpha/bin/".into());
        let line = profile_path_line(&a).unwrap();
        assert_eq!(
            line,
            "export PATH=\"$HOME/.alpha/bin:$PATH\"  # wslagent:alpha"
        );
        let p = plan(&[&a], &opts(), true).unwrap();
        let step = p
            .steps
            .iter()
            .find(|s| s.title.ends_with(" 加入 PATH"))
            .unwrap();
        assert_eq!(step.phase, Phase::Verify);
        a.uninstall = vec!["rm -f ~/.alpha/bin/alpha".into()];
        let script = uninstall_script(&a, false).unwrap();
        assert!(script.contains("sed -i '/  # wslagent:alpha$/d' ~/.profile"));
    }

    #[test]
    fn restart_only_when_wsl_conf_changed() {
        let a = recipe("alpha", "bzip2");
        let p = plan(&[&a], &opts(), true).unwrap();
        let conf = p
            .steps
            .iter()
            .find(|s| s.title == "写入 /etc/wsl.conf")
            .unwrap();
        let Action::Shell { script, .. } = &conf.action else {
            panic!();
        };
        assert!(script.contains("cmp -s \"$new\" /etc/wsl.conf"));
        assert!(script.contains("touch /run/wslagent-restart-needed"));
        let restart = p
            .steps
            .iter()
            .find(|s| s.title.starts_with("重启实例"))
            .unwrap();
        assert!(matches!(&restart.action, Action::Wsl(args) if args[0] == "--terminate"));
        assert_eq!(
            restart.check.as_deref(),
            Some("! test -e /run/wslagent-restart-needed")
        );
        let packages = p.steps.iter().find(|s| s.title == "安装基础依赖").unwrap();
        let check = packages.check.as_deref().unwrap();
        assert!(check.contains("dpkg -s curl ca-certificates git bash sudo bzip2 "));
    }

    #[test]
    fn unattended_steps_run_without_a_terminal() {
        let args = without_terminal(shell_args("inst", Some("root"), "echo hi"));
        let e = args.iter().position(|a| a == "-e").unwrap();
        assert_eq!(args[e + 1..e + 3], ["sh", "-c"]);
        assert!(args[e + 3].contains("setsid -w"));
        assert_eq!(args[e + 4..e + 7], ["sh", "bash", "-lc"]);
    }

    #[test]
    fn share_sed_address_is_not_cut_short_by_the_marker() {
        for script in [
            share_script("u", "D:/x", "my.proj"),
            unshare_script("u", "my.proj"),
        ] {
            assert!(
                script.contains("sed -i '\\|^# wslagent-share:my\\.proj$|,+1d' /etc/fstab"),
                "{script}"
            );
        }
    }

    #[test]
    fn share_paths_and_names() {
        assert_eq!(
            fstab_source(Path::new(r"C:\Users\me\My Code\")).as_deref(),
            Some(r"C:/Users/me/My\040Code")
        );
        assert_eq!(fstab_source(Path::new("D:")).as_deref(), Some("D:/"));
        assert_eq!(fstab_source(Path::new(r"relative\dir")), None);
        assert_eq!(fstab_source(Path::new(r"\\server\share")), None);
        assert_eq!(fstab_source(Path::new(r"C:\a#b")), None);
        assert_eq!(fstab_source(Path::new(r"C:\a$b")), None);
        assert!(unshare_script("alice", "a.b").contains(r"\|^# wslagent-share:a\.b$|"));
        assert_eq!(
            default_share_name(Path::new(r"C:\Users\me\My Code")),
            "My-Code"
        );
        assert_eq!(default_share_name(Path::new(r"C:\")), "windows");
        assert!(is_valid_share_name("my-repo.v2"));
        assert!(!is_valid_share_name("../x") && !is_valid_share_name(".git"));

        let s = share_script("alice", "C:/code", "code");
        assert!(s.contains(r"sed -i '\|^# wslagent-share:code$|,+1d' /etc/fstab"));
        assert!(s.contains("\"C:/code $T drvfs metadata,uid=$(id -u \"$U\")"));
        // Recreate a deleted mount point at boot instead of failing `mount -a`.
        assert!(s.contains(",noatime,x-mount.mkdir 0 0\""));
        assert!(unshare_script("alice", "code").contains("umount \"$T\""));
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
                setup,
                setup,
                (Phase::Install, Some("alpha")),
                (Phase::Verify, Some("alpha")), // PATH line
                (Phase::Verify, Some("alpha")),
                (Phase::Install, Some("beta")),
                (Phase::Verify, Some("beta")), // PATH line
                (Phase::Verify, Some("beta")),
            ]
        );
        assert!(plan.steps[0].display.contains("--name wslagent-default"));
        assert!(plan.steps[0].display.contains("--no-launch"));
        assert_eq!(plan.deferred.len(), 2);
        assert_eq!(plan.deferred[0].command, "alpha onboard");
        assert!(plan.installed_checks.is_empty());
        assert_eq!(plan.steps[8].title, "清理 Windows 磁盘挂载点");

        let permissive = Options {
            isolation: Isolation::Permissive,
            ..opts()
        };
        let p = super::plan(&[&a], &permissive, false).unwrap();
        assert!(p.steps.iter().all(|s| s.title != "清理 Windows 磁盘挂载点"));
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
            unattended: false,
            ..opts()
        };
        let plan = super::plan(&[&a], &reinstall, true).unwrap();
        assert!(plan.installed_checks.is_empty());
        assert!(plan.deferred.is_empty());
        assert!(plan.steps.iter().any(|s| s.phase == Phase::PostInstall));
    }

    #[test]
    fn rejects_empty_selection_and_unknown_runtimes() {
        assert!(matches!(
            plan(&[], &opts(), false),
            Err(PlanError::NothingSelected)
        ));
        let mut r = recipe("alpha", "bzip2");
        r.requires.runtime.insert("python".into(), ">=3.12".into());
        assert!(matches!(
            plan(&[&r], &opts(), false),
            Err(PlanError::UnsupportedRuntime { .. })
        ));
    }

    #[test]
    fn node_runtime_is_installed_once_before_agents() {
        let mut a = recipe("alpha", "bzip2");
        a.requires.runtime.insert("node".into(), ">=20".into());
        let mut b = recipe("beta", "jq");
        b.requires.runtime.insert("node".into(), ">= 22.3".into());
        let c = recipe("gamma", "jq");
        let p = plan(&[&a, &b, &c], &opts(), true).unwrap();
        let runtime: Vec<&Step> = p
            .steps
            .iter()
            .filter(|s| s.phase == Phase::Runtime)
            .collect();
        assert_eq!(runtime.len(), 1);
        assert_eq!(runtime[0].title, "安装 Node.js（≥ 22.3.0）");
        let first_install = p
            .steps
            .iter()
            .position(|s| s.phase == Phase::Install)
            .unwrap();
        let runtime_at = p
            .steps
            .iter()
            .position(|s| s.phase == Phase::Runtime)
            .unwrap();
        assert!(runtime_at < first_install);
        assert!(runtime[0].check.is_none());
        let Action::Shell {
            script, as_root, ..
        } = &runtime[0].action
        else {
            panic!("runtime step should be a shell step");
        };
        assert!(!as_root);
        assert!(script.contains("-v M=22 -v m=3 -v P=0") && script.contains("sha256sum -c"));
        assert!(script.contains("min=22.3.0\n"));
        assert!(script.contains("sort -V | head -n1)\" = \"$min\" ]; then"));
        // Configuration runs even when the download is skipped.
        let after_download = &script[script.find("\nfi\n").unwrap()..];
        assert!(after_download.contains("npm config set prefix"));
        assert!(package_list(&[&a], "apt").contains(&"tar".to_owned()));
        assert!(package_list(&[&a], "apt").contains(&"libatomic1".to_owned()));
        assert!(package_list(&[&a], "dnf").contains(&"libatomic".to_owned()));
        assert!(!package_list(&[&c], "apt").contains(&"tar".to_owned()));

        assert!(
            plan(&[&c], &opts(), true)
                .unwrap()
                .steps
                .iter()
                .all(|s| s.phase != Phase::Runtime)
        );
    }

    #[test]
    fn min_major_parsing() {
        assert_eq!(parse_min_version(">=20"), Some([20, 0, 0]));
        assert_eq!(parse_min_version(">= 22.3.1"), Some([22, 3, 1]));
        assert_eq!(parse_min_version("v18.4"), Some([18, 4, 0]));
        assert_eq!(parse_min_version("^20"), None);
        assert_eq!(parse_min_version("lts"), None);
        assert_eq!(parse_min_version("1.2.3.4"), None);
        assert_eq!(version_label([24, 0, 0]), "24");
        assert_eq!(version_label([24, 16, 0]), "24.16.0");
    }

    #[test]
    fn update_script_prefers_update_command() {
        let mut r = recipe("demo", "bzip2");
        let reinstall = update_script(&r);
        assert!(
            reinstall
                .contains("curl -fsSL https://get.example.com/demo.sh | bash\ndemo --version\n")
        );
        r.update = Some("demo self-update".into());
        let s = update_script(&r);
        assert!(s.contains("set -e\ndemo self-update\ndemo --version\n"));
        assert!(!s.contains("get.example.com"));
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
        assert!(s.contains(
            "export PATH=\"$HOME/.local/bin:$HOME/bin:$HOME/.local/share/wslagent/node/bin:$HOME/.demo/bin:$PATH\""
        ));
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
