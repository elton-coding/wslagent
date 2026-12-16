//! Guided mode: what runs when `wslagent` starts without arguments, e.g. by
//! double-clicking `wslagent.exe`. Walks through WSL setup, picking agents,
//! network/proxy and launching, using the same code as the subcommands.

use crate::manage::{self, InstallArgs, UpdateArgs, confirm, prompt};
use crate::selfupdate::{self, BackgroundCheck, SelfUpdateArgs};
use anyhow::Result;
use std::process::ExitCode;
use wslagent_core::preflight::{self, SetupAction};
use wslagent_core::provision::{self, DEFAULT_ENV};
use wslagent_core::recipe::Recipe;
use wslagent_core::wsl;

pub fn run(recipes: &[Recipe]) -> Result<ExitCode> {
    println!(
        "WSLAgent {} —— 在 Windows 上使用 Linux 版 AI Agent\n",
        env!("CARGO_PKG_VERSION")
    );

    let mut update = BackgroundCheck::start();
    if !ensure_wsl()? {
        return Ok(ExitCode::SUCCESS);
    }
    if manage::live_envs().is_empty() {
        println!("还没有安装任何 Agent，先选几个装上吧。\n");
        let _ = install(recipes)?;
    }
    loop {
        let installed = installed_agents(recipes);
        println!("\n请选择要做的事：");
        let mut items: Vec<(&str, Action)> = Vec::new();
        for r in &installed {
            items.push((r.name.as_str(), Action::Launch(r)));
        }
        items.extend([
            ("安装更多 Agent", Action::Install),
            ("更新所有 Agent", Action::Update),
            ("打开 Linux 终端", Action::Shell),
            ("体检（含网络检测）", Action::Doctor),
            ("查看环境", Action::Envs),
        ]);
        let update_label = update
            .newer()
            .map(|v| format!("更新 WSLAgent 到 {v}（当前 {}）", env!("CARGO_PKG_VERSION")));
        if let Some(label) = &update_label {
            items.push((label, Action::SelfUpdate));
        }
        for (i, (label, action)) in items.iter().enumerate() {
            let verb = if matches!(action, Action::Launch(_)) {
                "启动 "
            } else {
                ""
            };
            println!("  {:>2}. {verb}{label}", i + 1);
        }
        println!("   0. 退出");
        let choice = prompt("\n输入编号：")?;
        if choice.is_empty() || choice == "0" {
            // The answer may have come after the menu was printed.
            if update_label.is_none()
                && let Some(v) = update.newer()
            {
                println!("\nWSLAgent 有新版本 {v}，运行 wslagent self-update 即可更新。");
            }
            return Ok(ExitCode::SUCCESS);
        }
        let Some((_, action)) = choice
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| items.get(i))
        else {
            println!("没有这个选项。");
            continue;
        };
        let result = match action {
            Action::Launch(r) => {
                println!("\n启动 {}（退出 Agent 后回到这里）……\n", r.name);
                manage::run(recipes, &r.id, None, &[])
            }
            Action::Install => install(recipes),
            Action::Update => manage::update(
                recipes,
                &UpdateArgs {
                    ids: Vec::new(),
                    env: None,
                },
            ),
            Action::Shell => manage::env_shell(DEFAULT_ENV),
            Action::Doctor => crate::doctor(crate::network_hosts(recipes), true, false),
            Action::Envs => manage::env_list(),
            Action::SelfUpdate => selfupdate::self_update(&SelfUpdateArgs {
                yes: true,
                ..Default::default()
            }),
        };
        // This process is still the old version.
        if matches!(action, Action::SelfUpdate) && result.is_ok() {
            println!("请重新打开 WSLAgent。");
            return Ok(ExitCode::SUCCESS);
        }
        if let Err(e) = result {
            println!("\n出错了：{e:#}");
        }
    }
}

enum Action<'a> {
    Launch(&'a Recipe),
    Install,
    Update,
    Shell,
    Doctor,
    Envs,
    SelfUpdate,
}

/// Recipes installed in any environment, in recipe order.
fn installed_agents(recipes: &[Recipe]) -> Vec<&Recipe> {
    let envs = manage::live_envs();
    recipes
        .iter()
        .filter(|r| envs.iter().any(|e| e.agents.contains_key(&r.id)))
        .collect()
}

/// Make sure WSL2 works, running setup when needed. `false` means stop here
/// (blocked, declined, or a reboot is pending).
fn ensure_wsl() -> Result<bool> {
    let action = preflight::setup_action(&preflight::run(&preflight::Options::default()));
    if action == SetupAction::Ready {
        return Ok(true);
    }
    println!("第一步：开启 WSL2。\n");
    let _ = crate::setup::setup(false)?;
    let ready = preflight::setup_action(&preflight::run(&preflight::Options::default()))
        == SetupAction::Ready;
    Ok(ready)
}

/// Pick agents and install them into the default environment, offering a
/// detected local proxy for a new environment.
fn install(recipes: &[Recipe]) -> Result<ExitCode> {
    let installed: Vec<String> = provision::load_env(DEFAULT_ENV)
        .map(|r| r.agents.keys().cloned().collect())
        .unwrap_or_default();
    let ids = manage::pick_agents(recipes, &installed)?;
    if ids.is_empty() {
        println!("没有选择任何 Agent。");
        return Ok(ExitCode::SUCCESS);
    }
    // An existing environment keeps its proxy and mirror settings.
    let new_env = !wsl::exists(&provision::instance_name(DEFAULT_ENV));
    let proxy = if new_env { suggest_proxy()? } else { None };
    let mirror = if new_env && proxy.is_none() {
        suggest_mirror()?
    } else {
        None
    };
    manage::install(
        recipes,
        &InstallArgs {
            ids,
            env: DEFAULT_ENV.to_owned(),
            distro: None,
            isolation: None,
            user: None,
            location: None,
            proxy,
            mirror,
            web_download: false,
            reinstall: false,
            skip_onboard: false,
            dry_run: false,
            yes: false,
        },
    )
}

/// Without a proxy on a Chinese-language Windows, offer the TUNA mirror for
/// apt, Node.js, npm and PyPI.
fn suggest_mirror() -> Result<Option<String>> {
    #[cfg(windows)]
    let chinese = wslagent_core::sys::locale_name().is_some_and(|l| l.starts_with("zh"));
    #[cfg(not(windows))]
    let chinese = false;
    if !chinese {
        return Ok(None);
    }
    println!(
        "\n在国内网络下，可以让 Linux 软件源、Node.js、npm 和 PyPI 使用清华大学镜像加速下载\
         （Agent 本身仍从官网下载）。"
    );
    Ok(confirm("使用国内镜像吗？", true)?.then(|| "tuna".to_owned()))
}

/// Offer the first local proxy port found, when WSL can reach it.
fn suggest_proxy() -> Result<Option<String>> {
    let Some(port) = preflight::local_proxy_ports().first().copied() else {
        return Ok(None);
    };
    if preflight::wsl_networking_mode() != "mirrored" {
        return Ok(None);
    }
    let url = format!("http://127.0.0.1:{port}");
    println!(
        "\n检测到本机 {port} 端口可能是代理软件。如果你访问外网需要代理，\
         建议让 Linux 环境也通过它联网（之后可用 wslagent env proxy 修改）。"
    );
    Ok(confirm(&format!("使用代理 {url} 吗？"), true)?.then_some(url))
}
