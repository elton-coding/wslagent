//! `wslagent key`: API keys in Windows Credential Manager.

use crate::manage::refresh_launchers;
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use std::process::ExitCode;
use wslagent_core::recipe::Recipe;
use wslagent_core::secrets;

#[derive(Subcommand)]
pub enum KeyCommand {
    /// 保存一个 API Key（输入时不显示），例如 wslagent key set ANTHROPIC_API_KEY
    Set {
        /// 环境变量名
        name: String,
    },
    /// 列出已保存的 Key（只显示名字）和各 Agent 使用的变量
    List,
    /// 删除一个已保存的 Key
    Rm {
        /// 环境变量名
        name: String,
    },
}

pub fn key(recipes: &[Recipe], command: &KeyCommand) -> Result<ExitCode> {
    match command {
        KeyCommand::Set { name } => set(recipes, name),
        KeyCommand::List => list(recipes),
        KeyCommand::Rm { name } => rm(recipes, name),
    }
}

fn check_name(name: &str) -> Result<()> {
    if !secrets::is_valid_var(name) {
        bail!("{name} 不是合法的环境变量名：只能用大写字母、数字和下划线，例如 ANTHROPIC_API_KEY");
    }
    Ok(())
}

#[cfg(windows)]
fn set(recipes: &[Recipe], name: &str) -> Result<ExitCode> {
    check_name(name)?;
    if !crate::manage::interactive() {
        bail!("请在终端中运行，以便安全地输入 Key");
    }
    print!("粘贴 {name} 的值后按回车（输入内容不会显示）：");
    std::io::Write::flush(&mut std::io::stdout())?;
    let value = wslagent_core::sys::read_secret_line()?;
    println!(); // the Enter key isn't echoed either
    if value.is_empty() {
        println!("没有输入内容，已取消。");
        return Ok(ExitCode::SUCCESS);
    }
    secrets::set(name, &value).context("写入 Windows 凭据管理器失败")?;
    println!("已保存 {name} 到 Windows 凭据管理器。用 wslagent run 启动 Agent 时会自动传入。");
    refresh_launchers(recipes);
    Ok(ExitCode::SUCCESS)
}

#[cfg(windows)]
fn list(recipes: &[Recipe]) -> Result<ExitCode> {
    let stored = secrets::list();
    if stored.is_empty() {
        println!("还没有保存任何 Key。");
    } else {
        println!("已保存的 Key：{}", stored.join(", "));
    }
    println!("\n各 Agent 读取的变量：");
    for r in recipes.iter().filter(|r| r.is_listed_by_default()) {
        let Some(auth) = &r.auth else { continue };
        if auth.env.is_empty() {
            continue;
        }
        let vars: Vec<String> = auth
            .env
            .iter()
            .map(|e| {
                let mark = if stored.contains(&e.name) {
                    "✔"
                } else {
                    "·"
                };
                format!("{mark} {}", e.name)
            })
            .collect();
        println!("  {}：{}", r.name, vars.join("  "));
    }
    println!("\n用账号登录的 Agent 不需要 Key。保存：wslagent key set <变量名>");
    Ok(ExitCode::SUCCESS)
}

#[cfg(windows)]
fn rm(recipes: &[Recipe], name: &str) -> Result<ExitCode> {
    check_name(name)?;
    if !secrets::delete(name) {
        bail!("没有保存名为 {name} 的 Key");
    }
    println!("已删除 {name}。");
    refresh_launchers(recipes);
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(windows))]
fn set(_: &[Recipe], name: &str) -> Result<ExitCode> {
    check_name(name)?;
    bail!("只支持 Windows")
}

#[cfg(not(windows))]
fn list(_: &[Recipe]) -> Result<ExitCode> {
    bail!("只支持 Windows")
}

#[cfg(not(windows))]
fn rm(_: &[Recipe], name: &str) -> Result<ExitCode> {
    check_name(name)?;
    bail!("只支持 Windows")
}
