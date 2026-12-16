use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use wslagent_core::preflight::{self, Status};
use wslagent_core::recipe::{self, Recipe};

mod keys;
mod manage;
mod selfupdate;
mod setup;
mod wizard;

#[derive(Parser)]
#[command(
    name = "wslagent",
    version,
    about = "在 Windows 上一键搭建 WSL2 环境，安装并管理 Linux 版 AI Agent",
    long_about = "在 Windows 上一键搭建 WSL2 环境，安装并管理 Linux 版 AI Agent。\n\n不带参数运行（或双击 wslagent.exe）进入引导模式。"
)]
struct Cli {
    /// 配方目录（默认依次查找 $WSLAGENT_RECIPES、程序所在目录下的 recipes/，都没有时使用内置配方）
    #[arg(long, global = true, value_name = "DIR")]
    recipes: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// 体检：检查本机是否满足运行 WSL2 和 Agent 的条件
    Doctor {
        /// 同时检测各 Agent 下载地址能否访问（Windows 上和每个环境内部），并查找本机代理
        #[arg(long)]
        network: bool,
        /// 以 JSON 输出
        #[arg(long)]
        json: bool,
    },
    /// 开启 WSL2：没有安装时以管理员身份安装，版本过旧时更新
    Setup {
        /// 不询问，直接执行
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// 列出可安装的 Agent
    List {
        /// 包括已淘汰的 Agent
        #[arg(long)]
        all: bool,
        /// 以 JSON 输出
        #[arg(long)]
        json: bool,
    },
    /// 查看某个 Agent 的详细信息和安装步骤
    Show {
        /// Agent 的 id，例如 claude-code
        id: String,
    },
    /// 安装 Agent（可选多个）；默认装进共用环境 default，不存在时自动创建
    Install(manage::InstallArgs),
    /// 把 Agent 更新到最新版本
    Update(manage::UpdateArgs),
    /// 从环境中卸载 Agent
    Uninstall(manage::UninstallArgs),
    /// 启动已安装的 Agent；-- 之后的参数原样传给 Agent
    Run {
        /// Agent 的 id
        id: String,
        /// Agent 所在的环境（只装在一个环境里时可省略）
        #[arg(long)]
        env: Option<String>,
        /// 传给 Agent 的参数
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// 用 VS Code 打开环境里的 ~/workspace（需要 VS Code 和它的 WSL 扩展）
    Code {
        /// 环境名
        #[arg(long, default_value = wslagent_core::provision::DEFAULT_ENV)]
        env: String,
        /// 要打开的 Linux 路径 [默认: ~/workspace]
        path: Option<String>,
    },
    /// 管理环境（每个环境是一个独立的 WSL 实例）
    Env {
        #[command(subcommand)]
        command: manage::EnvCommand,
    },
    /// 管理 API Key（保存在 Windows 凭据管理器，启动 Agent 时自动传入）
    Key {
        #[command(subcommand)]
        command: keys::KeyCommand,
    },
    /// 重新生成开始菜单快捷方式和 Windows Terminal 配置（安装、卸载后会自动更新）
    Shortcuts,
    /// 把 WSLAgent 自己更新到最新版本（安装配方也随程序一起更新）
    SelfUpdate(selfupdate::SelfUpdateArgs),
    /// 校验配方文件（供配方贡献者和 CI 使用）
    Validate,
    /// 生成测试某个配方的 bash 脚本：在全新的 Linux（容器或临时 WSL 实例）中以 root 运行，
    /// 安装、验证、卸载并检查是否卸载干净（供配方贡献者和 CI 使用）
    TestScript {
        /// Agent 的 id
        id: String,
        /// 使用国内下载镜像：tuna、ustc、aliyun
        #[arg(long, value_name = "镜像")]
        mirror: Option<String>,
        /// 写入文件而不是输出到屏幕
        #[arg(short = 'o', long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Ok(exe) = std::env::current_exe() {
        wslagent_core::selfupdate::cleanup(&exe);
    }
    let code = match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("错误：{e:#}");
            ExitCode::from(2)
        }
    };
    // Started by double-click: keep the window open so the output can be read.
    #[cfg(windows)]
    if wslagent_core::sys::owns_console() {
        let _ = manage::prompt("\n按回车键关闭窗口……");
    }
    code
}

fn run(cli: Cli) -> Result<ExitCode> {
    let source = recipe::find_source(cli.recipes.as_deref());
    let recipes = || -> Result<Vec<Recipe>> {
        recipe::load(&source).with_context(|| format!("无法加载配方（{source}）"))
    };
    let Some(command) = &cli.command else {
        if !manage::interactive() {
            bail!("请指定子命令，运行 wslagent --help 查看用法");
        }
        return wizard::run(&recipes()?);
    };
    match command {
        Command::Doctor { network, json } => {
            let hosts = if *network {
                network_hosts(&recipes()?)
            } else {
                Vec::new()
            };
            doctor(hosts, *network, *json)
        }
        Command::Setup { yes } => setup::setup(*yes),
        Command::List { all, json } => list(recipes()?, *all, *json),
        Command::Show { id } => show(&recipes()?, id),
        Command::Install(args) => manage::install(&recipes()?, args),
        Command::Update(args) => manage::update(&recipes()?, args),
        Command::Uninstall(args) => manage::uninstall(&recipes()?, args),
        Command::Run { id, env, args } => manage::run(&recipes()?, id, env.as_deref(), args),
        Command::Code { env, path } => manage::code(env, path.as_deref()),
        Command::Env { command } => manage::env(&recipes()?, command),
        Command::Key { command } => keys::key(&recipes()?, command),
        Command::Shortcuts => {
            manage::refresh_launchers(&recipes()?);
            Ok(ExitCode::SUCCESS)
        }
        Command::SelfUpdate(args) => selfupdate::self_update(args),
        Command::Validate => validate(&source),
        Command::TestScript { id, mirror, output } => {
            manage::test_script(&recipes()?, id, mirror.as_deref(), output.as_deref())
        }
    }
}

pub(crate) fn network_hosts(recipes: &[Recipe]) -> Vec<String> {
    let mut hosts: Vec<String> = recipes
        .iter()
        .filter(|r| r.is_listed_by_default())
        .flat_map(Recipe::install_hosts)
        .chain(["github.com", "registry.npmjs.org", "nodejs.org"].map(String::from))
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

pub(crate) fn doctor(network_hosts: Vec<String>, network: bool, json: bool) -> Result<ExitCode> {
    if !json {
        println!("WSLAgent 环境体检\n");
    }
    let mut report = preflight::run(&preflight::Options {
        network_hosts: network_hosts.clone(),
    });
    if network {
        report.checks.push(selfupdate::version_check());
        report
            .checks
            .extend(manage::env_network_checks(&network_hosts));
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let width = report
            .checks
            .iter()
            .map(|c| display_width(&c.title))
            .max()
            .unwrap_or(0);
        for check in &report.checks {
            let mark = match check.status {
                Status::Pass => "✔",
                Status::Warn => "!",
                Status::Fail => "✘",
                Status::Info => "·",
            };
            println!("  {mark} {}  {}", pad(&check.title, width), check.detail);
            if let Some(fix) = &check.fix {
                println!("    {}  修复：{fix}", pad("", width));
            }
        }
        let (fails, warns) = (report.count(Status::Fail), report.count(Status::Warn));
        println!();
        match (fails, warns) {
            (0, 0) => println!("全部通过，可以安装 Agent。"),
            (0, w) => println!("基本满足条件，有 {w} 项提醒。"),
            (f, _) => println!("发现 {f} 个问题需要先处理。"),
        }
    }
    Ok(if report.ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn list(recipes: Vec<Recipe>, all: bool, json: bool) -> Result<ExitCode> {
    let recipes: Vec<Recipe> = recipes
        .into_iter()
        .filter(|r| all || r.is_listed_by_default())
        .collect();
    if json {
        println!("{}", serde_json::to_string_pretty(&recipes)?);
        return Ok(ExitCode::SUCCESS);
    }
    let envs = manage::live_envs();
    let header: Vec<String> = ["ID", "名称", "厂商", "状态", "已装在", "简介"]
        .map(String::from)
        .to_vec();
    let rows: Vec<Vec<String>> = recipes
        .iter()
        .map(|r| {
            let installed_in: Vec<&str> = envs
                .iter()
                .filter(|e| e.agents.contains_key(&r.id))
                .map(|e| e.env.as_str())
                .collect();
            vec![
                r.id.clone(),
                r.name.clone(),
                r.vendor.clone(),
                r.status.to_string(),
                installed_in.join(","),
                r.summary.zh.clone(),
            ]
        })
        .collect();
    print_table(&header, &rows);
    if !all {
        println!("\n共 {} 个。加 --all 可显示已淘汰的 Agent。", rows.len());
    }
    Ok(ExitCode::SUCCESS)
}

/// Print rows with every column but the last padded to a common width.
fn print_table(header: &[String], rows: &[Vec<String>]) {
    let last = header.len() - 1;
    let widths: Vec<usize> = (0..last)
        .map(|i| {
            rows.iter()
                .map(Vec::as_slice)
                .chain([header])
                .map(|row| display_width(&row[i]))
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let padded: Vec<String> = (0..last).map(|i| pad(&row[i], widths[i])).collect();
        println!("{}  {}", padded.join("  "), row[last]);
    }
}

fn show(recipes: &[Recipe], id: &str) -> Result<ExitCode> {
    let Some(r) = recipes.iter().find(|r| r.id == id) else {
        let ids: Vec<&str> = recipes.iter().map(|r| r.id.as_str()).collect();
        bail!("没有 id 为 {id} 的 Agent。可选：{}", ids.join(", "));
    };
    println!("{}（{}）  [{}]", r.name, r.vendor, r.status);
    println!("{}\n", r.summary.zh);
    println!("官网：{}", r.homepage);
    println!("文档：{}", r.docs);
    if let Some(source) = &r.source {
        println!("源码：{source}");
    }
    if let Some(target) = &r.replaced_by {
        println!("已被 {target} 取代");
    }
    for note in &r.notes {
        println!("注意：{note}");
    }
    if !r.requires.packages.is_empty() {
        println!("\n系统依赖：");
        for (manager, pkgs) in &r.requires.packages {
            println!("  {manager}: {}", pkgs.join(" "));
        }
    }
    if let Some(opt) = &r.requires.optional_packages {
        println!("\n可选依赖（{}）：", opt.reason);
        for (manager, pkgs) in &opt.packages {
            println!("  {manager}: {}", pkgs.join(" "));
        }
    }
    if !r.requires.runtime.is_empty() || r.requires.systemd {
        println!("\n运行环境：");
        for (name, version) in &r.requires.runtime {
            println!("  {name} {version}");
        }
        if r.requires.systemd {
            println!("  需要启用 systemd");
        }
    }
    println!("\n安装步骤：");
    for step in &r.install.steps {
        println!("  $ {}", step.run);
    }
    for step in &r.install.post_install {
        let tag = if step.interactive { "（交互）" } else { "" };
        println!("  $ {}{tag}", step.run);
    }
    if !r.install.alternatives.is_empty() {
        println!("\n备用安装方式：");
        for alt in &r.install.alternatives {
            println!("  [{}] $ {}", alt.name, alt.run);
        }
    }
    println!("\n验证：$ {}", r.verify);
    if let Some(update) = &r.update {
        println!("更新：$ {update}");
    }
    println!("启动：$ {}", r.launch);
    if let Some(auth) = &r.auth {
        if let Some(how) = &auth.interactive {
            println!("登录：{how}");
        }
        if !auth.env.is_empty() {
            let names: Vec<&str> = auth.env.iter().map(|e| e.name.as_str()).collect();
            println!("凭据环境变量：{}", names.join(", "));
        }
    }
    println!("\n核对日期：{}", r.verified_at);
    Ok(ExitCode::SUCCESS)
}

fn validate(source: &recipe::Source) -> Result<ExitCode> {
    let issues = recipe::validate(source)?;
    if issues.is_empty() {
        let count = recipe::load(source)?.len();
        println!("{count} 个配方全部通过校验（{source}）");
        return Ok(ExitCode::SUCCESS);
    }
    for issue in &issues {
        println!("✘ {}：{}", issue.file, issue.message);
    }
    println!("\n共 {} 个问题。", issues.len());
    Ok(ExitCode::FAILURE)
}

/// Terminal column width: CJK and other wide characters take two columns.
fn display_width(s: &str) -> usize {
    s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

fn pad(s: &str, width: usize) -> String {
    let fill = width.saturating_sub(display_width(s));
    format!("{s}{}", " ".repeat(fill))
}
