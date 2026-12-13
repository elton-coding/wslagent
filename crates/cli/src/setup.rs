//! `wslagent setup`: turn on WSL2 when it is missing or outdated.

use crate::manage::{confirm, confirmed};
use anyhow::{Context, Result};
use std::process::ExitCode;
use wslagent_core::preflight::{self, SetupAction};
use wslagent_core::{sys, wsl};

/// Registry value name used to continue setup after a reboot.
const RUN_ONCE_NAME: &str = "WSLAgent";

pub fn setup(yes: bool) -> Result<ExitCode> {
    println!("检查 WSL2……");
    match current_action() {
        SetupAction::Ready => {
            println!("✔ WSL2 已就绪，可以安装 Agent 了：wslagent install");
            Ok(ExitCode::SUCCESS)
        }
        SetupAction::Blocked(problems) => {
            println!("以下问题需要你先手动处理，WSLAgent 无法自动解决：\n");
            for p in &problems {
                println!("  ✘ {p}");
            }
            println!("\n处理完后重新运行 wslagent setup。");
            Ok(ExitCode::FAILURE)
        }
        SetupAction::Update => {
            println!("WSL 版本较旧，需要更新（wsl --update）。");
            if !confirmed(yes, "现在更新吗？", true)? {
                return Ok(ExitCode::SUCCESS);
            }
            let status =
                wsl::run_inherited(&["--update".to_owned()]).context("无法启动 wsl.exe")?;
            if !status.success() {
                eprintln!("wsl --update 失败。可以从 Microsoft Store 搜索 WSL 手动更新。");
                return Ok(ExitCode::FAILURE);
            }
            finish(yes)
        }
        SetupAction::Install => {
            println!(
                "需要开启 WSL2：以管理员身份运行 wsl --install --no-distribution。\n\
                 它会启用 Windows 功能“虚拟机平台”并安装 WSL，不会安装任何 Linux 发行版。\n\
                 接下来 Windows 会弹出“用户账户控制”窗口，请点“是”。"
            );
            if !confirmed(yes, "继续吗？", true)? {
                return Ok(ExitCode::SUCCESS);
            }
            match sys::run_elevated("wsl.exe", &["--install", "--no-distribution"]) {
                Ok(0) => {}
                Ok(code) => println!("wsl --install 返回 {code}，继续检查状态……"),
                Err(e) => {
                    eprintln!("没有以管理员身份运行（{e}）。可以稍后重新运行 wslagent setup。");
                    return Ok(ExitCode::FAILURE);
                }
            }
            finish(yes)
        }
    }
}

fn current_action() -> SetupAction {
    preflight::setup_action(&preflight::run(&preflight::Options::default()))
}

/// After installing or updating: done, or a reboot is needed.
fn finish(yes: bool) -> Result<ExitCode> {
    if current_action() == SetupAction::Ready {
        println!("\n✔ WSL2 已就绪，可以安装 Agent 了：wslagent install");
        return Ok(ExitCode::SUCCESS);
    }
    println!("\n还需要重启电脑，新启用的 Windows 功能才会生效。");
    if let Ok(exe) = std::env::current_exe() {
        // No arguments: guided mode, which continues with setup and then agents.
        let command = format!("\"{}\"", exe.display());
        match sys::register_run_once(RUN_ONCE_NAME, &command) {
            Ok(()) => println!("重启并登录后，WSLAgent 会自动打开，继续完成设置。"),
            Err(e) => {
                println!("（无法设置重启后自动继续：{e}。重启后请手动运行 wslagent setup。）")
            }
        }
    }
    if !yes && crate::manage::interactive() && confirm("现在重启吗？", false)? {
        std::process::Command::new("shutdown.exe")
            .args(["/r", "/t", "5", "/c", "WSLAgent：重启以完成 WSL2 设置"])
            .status()
            .context("无法执行 shutdown.exe")?;
        println!("电脑将在 5 秒后重启。");
    } else {
        println!("请保存好工作后手动重启。");
    }
    Ok(ExitCode::SUCCESS)
}
