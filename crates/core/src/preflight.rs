//! Environment checks behind `wslagent doctor`.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Warn,
    Fail,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub title: String,
    pub status: Status,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Check {
    pub fn new(
        id: &'static str,
        title: impl Into<String>,
        status: Status,
        detail: impl Into<String>,
    ) -> Self {
        Check {
            id,
            title: title.into(),
            status,
            detail: detail.into(),
            fix: None,
        }
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub checks: Vec<Check>,
}

impl Report {
    pub fn count(&self, status: Status) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }

    pub fn ok(&self) -> bool {
        self.count(Status::Fail) == 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Hosts to probe on port 443. Empty skips the network check.
    pub network_hosts: Vec<String>,
}

/// Minimum Windows build with WSL2 support (Windows 10 2004).
pub const MIN_BUILD: u32 = 19041;
#[cfg(windows)]
const GIB: u64 = 1024 * 1024 * 1024;

pub fn run(opts: &Options) -> Report {
    let mut checks = platform_checks();
    if !opts.network_hosts.is_empty() {
        checks.push(check_network(&opts.network_hosts));
        checks.push(check_local_proxy());
    }
    Report { checks }
}

#[cfg(not(windows))]
fn platform_checks() -> Vec<Check> {
    vec![Check::new(
        "os",
        "操作系统",
        Status::Fail,
        "WSLAgent 只能在 Windows 上运行",
    )]
}

#[cfg(windows)]
fn platform_checks() -> Vec<Check> {
    let mut checks = vec![check_os(), check_arch(), check_virtualization()];
    checks.push(check_vm_platform());
    let wsl_version = crate::wsl::version();
    checks.push(check_wsl(wsl_version.as_ref()));
    if wsl_version.is_some() {
        checks.push(check_distros());
    }
    checks.push(check_memory());
    checks.push(check_disk());
    checks
}

#[cfg(windows)]
fn check_os() -> Check {
    use crate::sys;
    let Some(os) = sys::os_info() else {
        return Check::new("os", "操作系统", Status::Warn, "无法读取系统版本");
    };
    let build = match os.ubr {
        Some(ubr) => format!("{}.{ubr}", os.build),
        None => os.build.to_string(),
    };
    let name = match &os.display_version {
        Some(v) => format!("{} {v}（build {build}）", os.product),
        None => format!("{}（build {build}）", os.product),
    };
    if os.build >= MIN_BUILD {
        Check::new("os", "操作系统", Status::Pass, name)
    } else {
        Check::new(
            "os",
            "操作系统",
            Status::Fail,
            format!("{name}，低于 WSL2 要求的 build {MIN_BUILD}"),
        )
        .fix("通过 Windows 更新升级到 Windows 10 2004 或更高版本，或升级到 Windows 11")
    }
}

#[cfg(windows)]
fn check_arch() -> Check {
    match std::env::consts::ARCH {
        "x86_64" | "aarch64" => {
            Check::new("arch", "CPU 架构", Status::Pass, std::env::consts::ARCH)
        }
        other => Check::new(
            "arch",
            "CPU 架构",
            Status::Fail,
            format!("{other} 不支持 WSL2"),
        ),
    }
}

#[cfg(windows)]
fn check_virtualization() -> Check {
    use crate::sys;
    let in_vm = sys::system_model().and_then(|(vendor, model)| {
        let text = format!("{vendor} {model}");
        let markers = [
            "VMware",
            "VirtualBox",
            "QEMU",
            "KVM",
            "Parallels",
            "Xen",
            "Virtual Machine",
        ];
        markers.iter().any(|m| text.contains(m)).then_some(text)
    });
    if sys::hypervisor_present() {
        let detail = match &in_vm {
            Some(model) => format!("已启用（当前 Windows 运行在虚拟机中：{model}）"),
            None => "已启用，虚拟机监控程序正在运行".to_owned(),
        };
        return Check::new("virtualization", "CPU 虚拟化", Status::Pass, detail);
    }
    if sys::virtualization_firmware_enabled() {
        return Check::new(
            "virtualization",
            "CPU 虚拟化",
            Status::Pass,
            "BIOS/UEFI 中已开启",
        );
    }
    match in_vm {
        Some(model) => Check::new(
            "virtualization",
            "CPU 虚拟化",
            Status::Fail,
            format!("当前 Windows 运行在虚拟机中（{model}），且未开启嵌套虚拟化"),
        )
        .fix("在宿主机上为这台虚拟机开启嵌套虚拟化（Nested Virtualization）"),
        None => Check::new("virtualization", "CPU 虚拟化", Status::Fail, "BIOS/UEFI 中未开启")
            .fix("重启进入 BIOS/UEFI 设置，开启 Intel VT-x（Intel Virtualization Technology）或 AMD-V（SVM Mode）"),
    }
}

#[cfg(windows)]
fn check_vm_platform() -> Check {
    const VMP: &str = "VirtualMachinePlatform";
    let enable =
        "运行 wslagent setup（以管理员身份执行 wsl --install --no-distribution），完成后重启电脑";
    match crate::sys::optional_features(&[VMP]) {
        Some(states) => match states.iter().find(|(n, _)| n == VMP).map(|(_, s)| *s) {
            Some(1) => Check::new("vm_platform", "虚拟机平台", Status::Pass, "已启用"),
            Some(_) => Check::new(
                "vm_platform",
                "虚拟机平台",
                Status::Fail,
                "Windows 功能“虚拟机平台”未启用",
            )
            .fix(enable),
            None => Check::new(
                "vm_platform",
                "虚拟机平台",
                Status::Warn,
                "未查询到该 Windows 功能",
            ),
        },
        None => Check::new(
            "vm_platform",
            "虚拟机平台",
            Status::Warn,
            "无法查询 Windows 功能状态",
        ),
    }
}

#[cfg(windows)]
fn check_wsl(version: Option<&crate::wsl::WslVersion>) -> Check {
    match version {
        Some(v) => {
            let detail = match &v.kernel {
                Some(k) => format!("WSL {}，内核 {k}", v.wsl),
                None => format!("WSL {}", v.wsl),
            };
            if v.major().unwrap_or(0) >= 2 {
                Check::new("wsl", "WSL", Status::Pass, detail)
            } else {
                Check::new("wsl", "WSL", Status::Warn, format!("{detail}，版本较旧"))
                    .fix("运行 wslagent setup（会执行 wsl --update）")
            }
        }
        None => Check::new(
            "wsl",
            "WSL",
            Status::Fail,
            "未安装，或是不支持 `wsl --version` 的旧版本",
        )
        .fix("运行 wslagent setup，自动以管理员身份开启 WSL2"),
    }
}

#[cfg(windows)]
fn check_distros() -> Check {
    let distros = crate::wsl::list();
    if distros.is_empty() {
        return Check::new(
            "distros",
            "已装发行版",
            Status::Info,
            "还没有安装任何发行版",
        );
    }
    let names: Vec<String> = distros
        .iter()
        .map(|d| {
            let mark = if d.is_default { "*" } else { "" };
            format!("{mark}{}（WSL{}）", d.name, d.version)
        })
        .collect();
    let managed = distros.iter().filter(|d| d.is_managed()).count();
    Check::new(
        "distros",
        "已装发行版",
        Status::Info,
        format!(
            "{} 个，其中 WSLAgent 管理 {managed} 个：{}",
            distros.len(),
            names.join("、")
        ),
    )
}

#[cfg(windows)]
fn check_memory() -> Check {
    match crate::sys::total_memory_bytes() {
        Some(bytes) => {
            let gib = bytes as f64 / GIB as f64;
            let detail = format!("{gib:.1} GB");
            if gib < 3.5 {
                Check::new(
                    "memory",
                    "内存",
                    Status::Fail,
                    format!("{detail}，不足以运行 WSL2 和 Agent"),
                )
            } else if gib < 7.5 {
                Check::new(
                    "memory",
                    "内存",
                    Status::Warn,
                    format!("{detail}，建议 8 GB 以上"),
                )
            } else {
                Check::new("memory", "内存", Status::Pass, detail)
            }
        }
        None => Check::new("memory", "内存", Status::Warn, "无法读取内存大小"),
    }
}

#[cfg(windows)]
fn check_disk() -> Check {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\".into());
    let drive: std::path::PathBuf = base.components().take(2).collect();
    let label = drive.display().to_string();
    match crate::sys::free_disk_bytes(&drive) {
        Some(bytes) => {
            let gib = bytes / GIB;
            let detail = format!("{label} 可用 {gib} GB");
            if gib < 5 {
                Check::new("disk", "磁盘空间", Status::Fail, detail)
                    .fix("清理磁盘，或在安装时选择其他磁盘")
            } else if gib < 20 {
                Check::new(
                    "disk",
                    "磁盘空间",
                    Status::Warn,
                    format!("{detail}，每个 Agent 环境建议预留 5 GB 以上"),
                )
            } else {
                Check::new("disk", "磁盘空间", Status::Pass, detail)
            }
        }
        None => Check::new(
            "disk",
            "磁盘空间",
            Status::Warn,
            format!("无法读取 {label} 的可用空间"),
        ),
    }
}

/// Probe each host with a direct TCP connection on port 443.
fn check_network(hosts: &[String]) -> Check {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;

    let handles: Vec<_> = hosts
        .iter()
        .cloned()
        .map(|host| {
            std::thread::spawn(move || {
                let reachable = (host.as_str(), 443)
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut addrs| addrs.next())
                    .is_some_and(|addr| {
                        TcpStream::connect_timeout(&addr, Duration::from_secs(4)).is_ok()
                    });
                (host, reachable)
            })
        })
        .collect();
    let failed: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().ok())
        .filter(|(_, ok)| !ok)
        .map(|(host, _)| host)
        .collect();

    if failed.is_empty() {
        Check::new(
            "network",
            "网络连通",
            Status::Pass,
            format!("{} 个下载地址均可直连", hosts.len()),
        )
    } else {
        Check::new(
            "network",
            "网络连通",
            Status::Warn,
            format!(
                "{}/{} 个地址无法直连：{}",
                failed.len(),
                hosts.len(),
                failed.join("、")
            ),
        )
        .fix("检查网络或代理设置；使用代理的话，安装时需要让 WSL 也走代理")
    }
}

/// Local ports commonly used by proxy clients: Clash / Clash Verge, v2rayN,
/// v2rayA, sing-box clients and plain SOCKS.
pub const COMMON_PROXY_PORTS: &[u16] = &[7890, 7897, 10808, 10809, 20171, 20172, 2080, 1080];

/// Which of [`COMMON_PROXY_PORTS`] accept connections on 127.0.0.1.
pub fn local_proxy_ports() -> Vec<u16> {
    use std::net::{Ipv4Addr, SocketAddr, TcpStream};
    use std::time::Duration;
    COMMON_PROXY_PORTS
        .iter()
        .copied()
        .filter(|port| {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, *port));
            TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
        })
        .collect()
}

/// `networkingMode` from `%USERPROFILE%\.wslconfig` (`nat` when unset).
pub fn wsl_networking_mode() -> String {
    let path = std::env::var_os("USERPROFILE")
        .map(|home| std::path::PathBuf::from(home).join(".wslconfig"));
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| parse_networking_mode(&text))
        .unwrap_or_else(|| "nat".to_owned())
}

fn parse_networking_mode(wslconfig: &str) -> Option<String> {
    let mut in_wsl2 = false;
    for line in wslconfig.lines().map(str::trim) {
        if line.starts_with('[') {
            in_wsl2 = line.eq_ignore_ascii_case("[wsl2]");
        } else if in_wsl2
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("networkingMode")
        {
            let value = value.split('#').next().unwrap_or("").trim();
            return Some(value.to_ascii_lowercase());
        }
    }
    None
}

fn check_local_proxy() -> Check {
    let ports = local_proxy_ports();
    let mode = wsl_networking_mode();
    if ports.is_empty() {
        return Check::new(
            "local_proxy",
            "本机代理",
            Status::Info,
            format!("没有发现常见代理端口；WSL 网络模式：{mode}"),
        );
    }
    let list: Vec<String> = ports.iter().map(u16::to_string).collect();
    let check = Check::new(
        "local_proxy",
        "本机代理",
        Status::Info,
        format!(
            "127.0.0.1 上的端口 {} 在监听，可能是代理软件；WSL 网络模式：{mode}",
            list.join("、")
        ),
    );
    if mode == "mirrored" {
        check
    } else {
        check.fix(
            "环境内要用 Windows 上的代理，建议在 %USERPROFILE%\\.wslconfig 的 [wsl2] 下设置 networkingMode=mirrored，然后运行 wsl --shutdown",
        )
    }
}

#[cfg(test)]
mod proxy_tests {
    use super::parse_networking_mode;

    #[test]
    fn reads_networking_mode_from_wsl2_section() {
        let text = "[wsl2]\nmemory=8GB\nnetworkingMode = Mirrored # note\n[experimental]\nnetworkingMode=nat\n";
        assert_eq!(parse_networking_mode(text).as_deref(), Some("mirrored"));
        assert_eq!(
            parse_networking_mode("[experimental]\nnetworkingMode=mirrored\n"),
            None
        );
        assert_eq!(parse_networking_mode(""), None);
    }
}

/// What `wslagent setup` has to do to get WSL2 working.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupAction {
    /// WSL2 is installed and up to date.
    Ready,
    /// Something only the user can fix (BIOS, Windows version, nested virtualization).
    Blocked(Vec<String>),
    /// Run `wsl --install --no-distribution` as administrator (may need a reboot).
    Install,
    /// WSL is installed but old: run `wsl --update`.
    Update,
}

/// Decide from a preflight report. Checks that can only be fixed by the
/// user (OS, CPU architecture, virtualization) come first.
pub fn setup_action(report: &Report) -> SetupAction {
    let status = |id: &str| report.checks.iter().find(|c| c.id == id);
    let blockers: Vec<String> = ["os", "arch", "virtualization"]
        .iter()
        .filter_map(|id| status(id))
        .filter(|c| c.status == Status::Fail)
        .map(|c| match &c.fix {
            Some(fix) => format!("{}：{}。{fix}", c.title, c.detail),
            None => format!("{}：{}", c.title, c.detail),
        })
        .collect();
    if !blockers.is_empty() {
        return SetupAction::Blocked(blockers);
    }
    let failed = |id: &str| status(id).is_some_and(|c| c.status == Status::Fail);
    if failed("wsl") || failed("vm_platform") {
        return SetupAction::Install;
    }
    if status("wsl").is_some_and(|c| c.status == Status::Warn) {
        return SetupAction::Update;
    }
    SetupAction::Ready
}

#[cfg(test)]
mod setup_tests {
    use super::*;

    fn report(states: &[(&'static str, Status)]) -> Report {
        Report {
            checks: states
                .iter()
                .map(|(id, s)| Check::new(id, *id, *s, "detail"))
                .collect(),
        }
    }

    #[test]
    fn picks_the_right_setup_action() {
        use Status::*;
        let ok = [
            ("os", Pass),
            ("virtualization", Pass),
            ("vm_platform", Pass),
            ("wsl", Pass),
        ];
        assert_eq!(setup_action(&report(&ok)), SetupAction::Ready);
        let missing = [("os", Pass), ("vm_platform", Fail), ("wsl", Fail)];
        assert_eq!(setup_action(&report(&missing)), SetupAction::Install);
        let old = [("os", Pass), ("vm_platform", Pass), ("wsl", Warn)];
        assert_eq!(setup_action(&report(&old)), SetupAction::Update);
        let bios = [("virtualization", Fail), ("wsl", Fail)];
        assert!(matches!(setup_action(&report(&bios)), SetupAction::Blocked(b) if b.len() == 1));
    }
}
