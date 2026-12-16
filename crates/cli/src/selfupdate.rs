//! `wslagent self-update` and the "new version available" notices.

use crate::manage::confirmed;
use anyhow::{Context, Result, bail};
use clap::Args;
use std::process::ExitCode;
use std::sync::mpsc;
use wslagent_core::preflight::{self, Check, Status};
use wslagent_core::provision;
use wslagent_core::selfupdate::{self, CURRENT};

const DOWNLOAD_PAGE: &str = "https://github.com/elton-coding/wslagent/releases/latest";

#[derive(Args, Default)]
pub struct SelfUpdateArgs {
    /// 只检查有没有新版本，不下载
    #[arg(long)]
    pub check: bool,
    /// 访问 GitHub 使用的代理，例如 http://127.0.0.1:10808
    #[arg(long, value_name = "URL")]
    pub proxy: Option<String>,
    /// 不询问，直接更新
    #[arg(short = 'y', long)]
    pub yes: bool,
}

pub fn self_update(args: &SelfUpdateArgs) -> Result<ExitCode> {
    let proxy = args.proxy.as_deref();
    if let Some(p) = proxy
        && !provision::is_valid_proxy(p)
    {
        bail!("代理地址 {p} 无效，应类似 http://127.0.0.1:10808");
    }
    let latest = selfupdate::latest_version(proxy).map_err(|e| unreachable(&e, proxy))?;
    if !selfupdate::is_newer(&latest, CURRENT) {
        println!("已经是最新版本（{CURRENT}）。");
        return Ok(ExitCode::SUCCESS);
    }
    println!("发现新版本 {latest}（当前 {CURRENT}）。");
    println!("更新内容：https://github.com/elton-coding/wslagent/releases/tag/v{latest}");
    if args.check {
        println!("运行 wslagent self-update 更新。");
        return Ok(ExitCode::SUCCESS);
    }
    let exe = std::env::current_exe().context("无法确定 wslagent.exe 的位置")?;
    println!("将替换：{}", exe.display());
    if !confirmed(args.yes, "现在更新吗？", true)? {
        return Ok(ExitCode::SUCCESS);
    }
    let dir = provision::data_dir().join("downloads");
    let new = selfupdate::download(&latest, &dir, proxy, |n| {
        println!("下载中断，接着已下载的部分继续");
        std::thread::sleep(std::time::Duration::from_secs(u64::from(n) * 2));
    })
    .map_err(|e| unreachable(&e, proxy))?;
    selfupdate::replace(&exe, &new).with_context(|| {
        format!(
            "无法替换 {}（可能没有写入权限，或旧版本还在运行）。新版本已下载到 {}，可以手动替换",
            exe.display(),
            new.display()
        )
    })?;
    let _ = std::fs::remove_file(&new);
    println!("\n✔ 已更新到 {latest}，下次启动 wslagent 时生效。已安装的 Agent 和环境不受影响。");
    Ok(ExitCode::SUCCESS)
}

/// GitHub could not be reached: name the proxy to try if one is running.
fn unreachable(reason: &str, proxy: Option<&str>) -> anyhow::Error {
    let hint = match (proxy, preflight::local_proxy_ports().first()) {
        (None, Some(port)) => format!(
            "检测到本机 {port} 端口可能是代理软件，可以试试：wslagent self-update --proxy http://127.0.0.1:{port}"
        ),
        _ => format!("也可以在浏览器中下载：{DOWNLOAD_PAGE}"),
    };
    anyhow::anyhow!("更新失败：{reason}\n{hint}")
}

/// The result of `doctor --network`'s look at the latest release.
pub fn version_check() -> Check {
    const TITLE: &str = "WSLAgent 版本";
    match selfupdate::latest_version(None) {
        Ok(latest) if selfupdate::is_newer(&latest, CURRENT) => Check::new(
            "self_version",
            TITLE,
            Status::Warn,
            format!("{CURRENT}，有新版本 {latest}"),
        )
        .fix("wslagent self-update"),
        Ok(_) => Check::new(
            "self_version",
            TITLE,
            Status::Pass,
            format!("{CURRENT}，已是最新"),
        ),
        Err(_) => Check::new(
            "self_version",
            TITLE,
            Status::Info,
            format!("{CURRENT}，没能连上 GitHub 检查新版本"),
        ),
    }
}

/// Looks for a new version in the background so guided mode never waits for it.
pub struct BackgroundCheck {
    rx: Option<mpsc::Receiver<String>>,
    newer: Option<String>,
}

impl BackgroundCheck {
    /// Does nothing when `WSLAGENT_NO_UPDATE_CHECK` is set.
    pub fn start() -> Self {
        let rx = std::env::var_os("WSLAGENT_NO_UPDATE_CHECK")
            .is_none()
            .then(|| {
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    if let Ok(latest) = selfupdate::latest_version(None)
                        && selfupdate::is_newer(&latest, CURRENT)
                    {
                        let _ = tx.send(latest);
                    }
                });
                rx
            });
        BackgroundCheck { rx, newer: None }
    }

    /// The newer version, once found.
    pub fn newer(&mut self) -> Option<&str> {
        if self.newer.is_none() {
            self.newer = self.rx.as_ref().and_then(|rx| rx.try_recv().ok());
        }
        self.newer.as_deref()
    }
}
