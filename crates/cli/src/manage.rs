//! Managing agents and the environments (WSL instances) they live in:
//! `install`, `uninstall`, `run` and `env`.

use crate::{display_width, pad};
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use wslagent_core::preflight::{self, Check, Status};
use wslagent_core::provision::{
    self, Action, DEFAULT_ENV, EnvRecord, Event, Isolation, Mirror, Phase,
};
use wslagent_core::recipe::{Recipe, RecipeStatus};
use wslagent_core::snapshot::{self, Snapshot};
use wslagent_core::wsl;

#[derive(Clone, Copy, ValueEnum)]
pub enum IsolationArg {
    /// 宽松：可访问 Windows 磁盘和程序
    Permissive,
    /// 标准：不挂载 Windows 磁盘（新环境的默认值）
    Standard,
    /// 严格：不挂载 Windows 磁盘，也不能调用 Windows 程序
    Strict,
}

impl From<IsolationArg> for Isolation {
    fn from(arg: IsolationArg) -> Self {
        match arg {
            IsolationArg::Permissive => Isolation::Permissive,
            IsolationArg::Standard => Isolation::Standard,
            IsolationArg::Strict => Isolation::Strict,
        }
    }
}

#[derive(Args)]
pub struct InstallArgs {
    /// 要安装的 Agent，可以写多个，例如 claude-code codex；不写则从列表中选择
    pub ids: Vec<String>,
    /// 安装到哪个环境；不存在时自动创建
    #[arg(long, default_value = DEFAULT_ENV)]
    pub env: String,
    /// 新建环境时使用的发行版，名称见 wsl --list --online [默认: Ubuntu-24.04]
    #[arg(long)]
    pub distro: Option<String>,
    /// 隔离等级 [新环境默认: standard；已有环境默认沿用原设置]
    #[arg(long, value_enum)]
    pub isolation: Option<IsolationArg>,
    /// Linux 用户名 [默认由 Windows 用户名生成；已有环境沿用原用户]
    #[arg(long)]
    pub user: Option<String>,
    /// 新建环境的存放目录 [默认: %LOCALAPPDATA%\wslagent\instances\<实例名>]
    #[arg(long, value_name = "DIR")]
    pub location: Option<PathBuf>,
    /// 环境内联网使用的代理，例如 http://127.0.0.1:10808；none 表示不用代理 [已有环境默认沿用原设置]
    #[arg(long, value_name = "URL")]
    pub proxy: Option<String>,
    /// 国内下载镜像（apt 软件源、Node.js、npm 和 PyPI）：tuna、ustc、aliyun；none 表示用官方源 [已有环境默认沿用原设置]
    #[arg(long, value_name = "镜像")]
    pub mirror: Option<String>,
    /// 从网络下载发行版，而不是从 Microsoft Store
    #[arg(long)]
    pub web_download: bool,
    /// Agent 已安装时也重新执行安装步骤
    #[arg(long)]
    pub reinstall: bool,
    /// 跳过需要交互的初始化步骤（例如 OpenClaw 的配置向导），稍后手动运行
    #[arg(long)]
    pub skip_onboard: bool,
    /// 只显示将要执行的步骤，不实际执行
    #[arg(long)]
    pub dry_run: bool,
    /// 不询问，直接执行
    #[arg(short = 'y', long)]
    pub yes: bool,
}

#[derive(Args)]
pub struct UninstallArgs {
    /// 要卸载的 Agent，可以写多个
    #[arg(required = true)]
    pub ids: Vec<String>,
    /// 从哪个环境卸载（Agent 只装在一个环境里时可省略）
    #[arg(long)]
    pub env: Option<String>,
    /// 同时删除配置和登录信息
    #[arg(long)]
    pub purge: bool,
    /// 不询问，直接执行
    #[arg(short = 'y', long)]
    pub yes: bool,
}

#[derive(Args)]
pub struct UpdateArgs {
    /// 要更新的 Agent，可以写多个；不写则更新环境里的所有 Agent
    pub ids: Vec<String>,
    /// Agent 所在的环境 [不写 Agent 时默认: default]
    #[arg(long)]
    pub env: Option<String>,
}

#[derive(Subcommand)]
pub enum EnvCommand {
    /// 列出所有环境及其中的 Agent
    List,
    /// 打开环境的 Linux 终端
    Shell {
        /// 环境名
        #[arg(default_value = DEFAULT_ENV)]
        name: String,
    },
    /// 查看或设置环境内联网使用的代理
    Proxy {
        /// 代理地址，例如 http://127.0.0.1:10808；none 表示不用代理；不写则显示当前设置
        url: Option<String>,
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
    },
    /// 把 Windows 上的文件夹共享到环境的 ~/workspace/<名字>；不写文件夹则列出已共享的
    Share {
        /// Windows 文件夹，例如 D:\code\my-project
        path: Option<PathBuf>,
        /// 在 ~/workspace 下的名字 [默认: 文件夹名]
        #[arg(long)]
        name: Option<String>,
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
    },
    /// 取消共享（只断开挂载，不会删除 Windows 上的文件）
    Unshare {
        /// 共享的名字（见 wslagent env share）
        name: String,
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
    },
    /// 给环境拍快照（保存整个 Linux 系统，之后可以恢复到这个状态）
    Snapshot {
        /// 快照名 [默认: 当前日期时间]
        #[arg(long)]
        name: Option<String>,
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
        /// 环境正在运行时不询问，直接停止后拍快照
        #[arg(short, long)]
        yes: bool,
    },
    /// 列出环境的快照
    Snapshots {
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
        /// 删除这个快照
        #[arg(long, value_name = "快照名")]
        delete: Option<String>,
    },
    /// 把环境恢复到某个快照（快照之后的改动都会丢失；环境已删除也能恢复）
    Restore {
        /// 快照名（见 wslagent env snapshots）
        snapshot: String,
        /// 环境名
        #[arg(long, default_value = DEFAULT_ENV)]
        env: String,
        /// 不询问，直接恢复
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// 删除环境，连同其中的所有 Agent 和文件（无法恢复）
    Remove {
        /// 环境名
        name: String,
        /// 不询问，直接删除
        #[arg(short = 'y', long)]
        yes: bool,
    },
}

fn find_recipe<'a>(recipes: &'a [Recipe], id: &str) -> Result<&'a Recipe> {
    recipes.iter().find(|r| r.id == id).with_context(|| {
        let ids: Vec<&str> = recipes.iter().map(|r| r.id.as_str()).collect();
        format!("没有 id 为 {id} 的 Agent。可选：{}", ids.join(", "))
    })
}

/// `wslagent test-script`: print or save the standalone test script for one recipe.
pub fn test_script(
    recipes: &[Recipe],
    id: &str,
    mirror: Option<&str>,
    output: Option<&Path>,
) -> Result<ExitCode> {
    let recipe = find_recipe(recipes, id)?;
    let mirror = mirror
        .filter(|m| *m != "none")
        .map(str::parse::<Mirror>)
        .transpose()
        .map_err(anyhow::Error::msg)?;
    let script = wslagent_core::selftest::test_script(recipe, mirror)?;
    match output {
        Some(path) => {
            std::fs::write(path, script).with_context(|| format!("无法写入 {}", path.display()))?;
            eprintln!("已写入 {}", path.display());
        }
        None => {
            std::io::stdout().write_all(script.as_bytes())?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Whether we can ask the user questions: stdin is a terminal, or
/// `WSLAGENT_INTERACTIVE=1` (lets scripts and tests answer through a pipe).
pub(crate) fn interactive() -> bool {
    std::io::stdin().is_terminal()
        || std::env::var_os("WSLAGENT_INTERACTIVE").is_some_and(|v| v == "1")
}

pub(crate) fn prompt(question: &str) -> Result<String> {
    print!("{question}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line)? == 0 {
        bail!("输入已结束");
    }
    Ok(line.trim().to_owned())
}

pub(crate) fn confirm(question: &str, default_yes: bool) -> Result<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    let answer = prompt(&format!("{question} {hint} "))?.to_lowercase();
    Ok(if answer.is_empty() {
        default_yes
    } else {
        matches!(answer.as_str(), "y" | "yes" | "是")
    })
}

/// Ask for confirmation unless `--yes`; refuses to guess when there is no terminal.
pub(crate) fn confirmed(yes: bool, question: &str, default_yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !interactive() {
        bail!("当前不是交互式终端，请加 --yes 确认执行");
    }
    let ok = confirm(question, default_yes)?;
    if !ok {
        println!("已取消。");
    }
    Ok(ok)
}

pub(crate) fn require_wsl() -> Result<()> {
    if wsl::version().is_none() {
        bail!("没有检测到可用的 WSL。请先运行 wslagent setup 开启 WSL2");
    }
    Ok(())
}

fn check_env_name(name: &str) -> Result<()> {
    if !provision::is_valid_env_name(name) {
        bail!("环境名 {name} 不合法：只能包含小写字母、数字和连字符");
    }
    Ok(())
}

/// `none` → no proxy; anything else must be a valid proxy URL.
pub(crate) fn parse_proxy_arg(arg: &str) -> Result<Option<String>> {
    if arg == "none" {
        return Ok(None);
    }
    if !provision::is_valid_proxy(arg) {
        bail!("代理地址 {arg} 不合法，应形如 http://127.0.0.1:10808 或 socks5h://127.0.0.1:1080");
    }
    Ok(Some(arg.to_owned()))
}

/// `--env NAME` for commands that default to the default environment.
pub(crate) fn env_flag(env: &str) -> String {
    if env == DEFAULT_ENV {
        String::new()
    } else {
        format!(" --env {env}")
    }
}

/// Regenerate the Windows Terminal profiles and Start menu shortcuts from
/// the installed agents. Prints one line; failures never fail the command.
pub(crate) fn refresh_launchers(recipes: &[Recipe]) {
    #[cfg(windows)]
    {
        use wslagent_core::integrate;
        // With stored API keys, launchers go through `wslagent run` to receive them.
        let exe = (!wslagent_core::secrets::list().is_empty())
            .then(|| std::env::current_exe().ok())
            .flatten();
        let launchers = integrate::launchers(&live_envs(), recipes, exe.as_deref());
        let report = integrate::sync(&launchers);
        if launchers.is_empty() {
            return;
        }
        let mut places = Vec::new();
        if report.start_menu {
            places.push("开始菜单（WSLAgent 文件夹）");
        }
        if report.terminal {
            places.push("Windows Terminal 的下拉菜单");
        }
        if !places.is_empty() {
            println!(
                "已更新{}中的 Agent 快捷启动项（共 {} 个）。",
                places.join("和 "),
                launchers.len()
            );
        }
    }
    #[cfg(not(windows))]
    let _ = recipes;
}

/// Recorded environments whose WSL instance still exists.
pub fn live_envs() -> Vec<EnvRecord> {
    if wsl::version().is_none() {
        return Vec::new();
    }
    let instances: Vec<String> = wsl::list().into_iter().map(|d| d.name).collect();
    provision::list_envs()
        .into_iter()
        .filter(|r| {
            instances
                .iter()
                .any(|i| i.eq_ignore_ascii_case(&r.instance))
        })
        .collect()
}

/// Let the user pick agents from a numbered list.
pub(crate) fn pick_agents(recipes: &[Recipe], installed: &[String]) -> Result<Vec<String>> {
    if !interactive() {
        bail!("请指定要安装的 Agent，例如：wslagent install claude-code codex");
    }
    let choices: Vec<&Recipe> = recipes
        .iter()
        .filter(|r| r.is_listed_by_default())
        .collect();
    let name_width = choices
        .iter()
        .map(|r| display_width(&r.name))
        .max()
        .unwrap_or(0);
    let vendor_width = choices
        .iter()
        .map(|r| display_width(&r.vendor))
        .max()
        .unwrap_or(0);
    println!("可安装的 Agent：\n");
    for (i, r) in choices.iter().enumerate() {
        let mark = if installed.contains(&r.id) {
            "（已安装）"
        } else {
            ""
        };
        let beta = if r.status == RecipeStatus::Beta {
            " [beta]"
        } else {
            ""
        };
        println!(
            "  {:>2}. {}  {}  {}{beta}{mark}",
            i + 1,
            pad(&r.name, name_width),
            pad(&r.vendor, vendor_width),
            r.summary.zh
        );
    }
    println!();
    for _ in 0..3 {
        let input = prompt("输入编号选择，多个用逗号或空格分隔（例如 1,3,5），直接回车取消：")?;
        if input.is_empty() {
            return Ok(Vec::new());
        }
        match parse_selection(&input, choices.len()) {
            Ok(indexes) => return Ok(indexes.into_iter().map(|i| choices[i].id.clone()).collect()),
            Err(e) => println!("{e}"),
        }
    }
    bail!("输入无效次数过多");
}

/// Parse "1,3 5" into zero-based indexes, rejecting anything outside 1..=count.
fn parse_selection(input: &str, count: usize) -> Result<Vec<usize>, String> {
    let mut picked = Vec::new();
    for token in input
        .split([',', '，', '、', ' '])
        .filter(|t| !t.is_empty())
    {
        let n: usize = token
            .parse()
            .map_err(|_| format!("“{token}”不是编号，请输入 1 到 {count} 之间的数字"))?;
        if !(1..=count).contains(&n) {
            return Err(format!("编号 {n} 超出范围，请输入 1 到 {count} 之间的数字"));
        }
        if !picked.contains(&(n - 1)) {
            picked.push(n - 1);
        }
    }
    Ok(picked)
}

pub fn install(recipes: &[Recipe], args: &InstallArgs) -> Result<ExitCode> {
    check_env_name(&args.env)?;
    let instance = provision::instance_name(&args.env);
    if !args.dry_run {
        require_wsl()?;
    }
    let exists = wsl::version().is_some() && wsl::exists(&instance);
    let record = provision::load_env(&args.env).filter(|_| exists);

    let mut ids = args.ids.clone();
    if ids.is_empty() {
        let installed: Vec<String> = record
            .as_ref()
            .map(|r| r.agents.keys().cloned().collect())
            .unwrap_or_default();
        ids = pick_agents(recipes, &installed)?;
        if ids.is_empty() {
            println!("没有选择任何 Agent，已取消。");
            return Ok(ExitCode::SUCCESS);
        }
    }
    let mut selected: Vec<&Recipe> = Vec::new();
    for id in &ids {
        let r = find_recipe(recipes, id)?;
        if !selected.iter().any(|s| s.id == r.id) {
            selected.push(r);
        }
    }
    for r in &selected {
        match r.status {
            RecipeStatus::Deprecated => {
                let hint = r
                    .replaced_by
                    .as_ref()
                    .map(|n| format!("，建议改用 {n}"))
                    .unwrap_or_default();
                println!("注意：{} 已被标记为淘汰{hint}。", r.name);
            }
            RecipeStatus::Beta => {
                println!(
                    "注意：{} 的安装方式仍在变化（beta），可能安装失败。",
                    r.name
                )
            }
            RecipeStatus::Stable => {}
        }
    }

    let user = match &args.user {
        Some(user) => {
            if provision::sanitize_user(user) != *user {
                bail!("用户名 {user} 不合法：只能用小写字母开头，包含小写字母、数字、- 和 _");
            }
            user.clone()
        }
        None => record
            .as_ref()
            .map(|r| r.user.clone())
            .unwrap_or_else(provision::default_user),
    };
    let proxy = match args.proxy.as_deref() {
        Some(arg) => parse_proxy_arg(arg)?,
        None => record.as_ref().and_then(|r| r.proxy.clone()),
    };
    let mirror = match args.mirror.as_deref() {
        Some("none") => None,
        Some(name) => Some(name.parse::<Mirror>().map_err(anyhow::Error::msg)?),
        None => record.as_ref().and_then(|r| r.mirror),
    };
    if exists && args.distro.is_some() {
        println!("注意：环境 {} 已存在，忽略 --distro。", args.env);
    }
    let interactive_terminal = interactive();
    let opts = provision::Options {
        env: args.env.clone(),
        distro: match (&record, &args.distro) {
            (Some(r), _) => r.distro.clone(),
            (None, Some(d)) => d.clone(),
            (None, None) => provision::DEFAULT_DISTRO.to_owned(),
        },
        user,
        isolation: args
            .isolation
            .map(Into::into)
            .or(record.as_ref().map(|r| r.isolation))
            .unwrap_or(Isolation::Standard),
        location: args
            .location
            .clone()
            .or(record.as_ref().map(|r| r.location.clone()))
            .unwrap_or_else(|| provision::default_location(&instance)),
        web_download: args.web_download,
        include_interactive: !args.skip_onboard && interactive_terminal,
        unattended: !interactive_terminal,
        reinstall: args.reinstall,
        proxy,
        mirror,
    };
    let plan = provision::plan(&selected, &opts, exists)?;
    let names: Vec<&str> = selected.iter().map(|r| r.name.as_str()).collect();

    println!(
        "\n安装 {} 到环境 {}（WSL 实例 {}）",
        names.join("、"),
        plan.env,
        plan.instance
    );
    if plan.creates_instance {
        println!("  发行版：{}", plan.distro);
        println!("  位置：  {}", plan.location.display());
    } else {
        println!("  环境已存在，沿用现有环境");
    }
    println!("  用户：  {}", plan.user);
    println!("  隔离：  {}", plan.isolation.label());
    println!("  代理：  {}", plan.proxy.as_deref().unwrap_or("不使用"));
    println!(
        "  镜像：  {}",
        plan.mirror.map_or("不使用（官方源）", Mirror::label)
    );
    println!("\n将依次执行：");
    for (i, step) in plan.steps.iter().enumerate() {
        println!("  {:>2}. {}", i + 1, step.title);
        // Root setup scripts and the runtime step are shown as a description,
        // everything else as the real command.
        let prompt = match step.action {
            Action::Shell { as_root: true, .. } => "",
            _ if step.phase == Phase::Runtime => "",
            _ => "$ ",
        };
        println!("      {prompt}{}", step.display);
    }
    if !plan.deferred.is_empty() {
        println!("\n需要交互的初始化步骤将留到安装后手动运行：");
        for d in &plan.deferred {
            println!("      $ {}", d.command);
        }
    }
    println!();

    if args.dry_run {
        println!("（--dry-run：未执行任何操作）");
        return Ok(ExitCode::SUCCESS);
    }
    if !confirmed(args.yes, "开始安装吗？", true)? {
        return Ok(ExitCode::SUCCESS);
    }
    if plan.creates_instance {
        std::fs::create_dir_all(&plan.location)
            .with_context(|| format!("无法创建目录 {}", plan.location.display()))?;
    }
    // Remember the settings now, so re-running after a failure keeps them.
    provision::save_env(&EnvRecord::with_settings(record, &plan)).context("保存环境记录失败")?;

    let result = provision::execute(&plan, |event| match event {
        Event::Start { index, total, step } => {
            println!("\n[{}/{total}] {}", index + 1, step.title);
            if !matches!(step.phase, Phase::Setup | Phase::Runtime) {
                println!("$ {}", step.display);
            }
        }
        Event::Skipped {
            index,
            total,
            step,
            reason,
        } => println!("\n[{}/{total}] {}：{reason}", index + 1, step.title),
        Event::Note(note) => println!("  {note}"),
    });
    if let Err(e) = result {
        eprintln!("\n安装没有完成：{e}");
        eprintln!("问题解决后重新运行同一条命令，已完成的部分会自动跳过。");
        eprintln!(
            "如果是下载失败，可以运行 wslagent doctor --network 检查环境内能否联网，必要时用 --proxy 指定代理。"
        );
        return Ok(ExitCode::FAILURE);
    }

    provision::save_env(&EnvRecord::after_install(
        provision::load_env(&plan.env),
        &plan,
    ))
    .context("安装已完成，但保存安装记录失败")?;
    refresh_launchers(recipes);

    let env_flag = env_flag(&plan.env);
    let shell_env = if plan.env == DEFAULT_ENV {
        String::new()
    } else {
        format!(" {}", plan.env)
    };
    println!("\n✔ 已安装到环境 {}：{}\n", plan.env, names.join("、"));
    for r in &selected {
        println!("启动 {}：wslagent run {}{env_flag}", r.name, r.id);
    }
    println!("打开 Linux 终端：wslagent env shell{shell_env}");
    for d in &plan.deferred {
        println!("完成初始化：在 Linux 终端中运行 {}", d.command);
    }
    let logins: Vec<String> = selected
        .iter()
        .filter_map(|r| {
            let how = r.auth.as_ref()?.interactive.as_ref()?;
            Some(format!("  {}：{how}", r.name))
        })
        .collect();
    if !logins.is_empty() {
        println!("\n首次使用需要登录：\n{}", logins.join("\n"));
    }
    if plan.isolation != Isolation::Permissive {
        println!(
            "\n提示：当前隔离等级下 Agent 可能无法自动打开 Windows 浏览器，登录时请复制终端里显示的链接到浏览器中打开。"
        );
    }
    println!("代码建议放在 Linux 里的 ~/workspace 目录，Agent 启动时默认进入这里。");
    Ok(ExitCode::SUCCESS)
}

/// Find the environment an agent is installed in.
fn resolve_env(agent: &str, env: Option<&str>) -> Result<EnvRecord> {
    if let Some(name) = env {
        let record = provision::load_env(name).with_context(|| format!("环境 {name} 不存在"))?;
        if !record.agents.contains_key(agent) {
            bail!("环境 {name} 中没有安装 {agent}");
        }
        return Ok(record);
    }
    let mut hits: Vec<EnvRecord> = provision::list_envs()
        .into_iter()
        .filter(|r| r.agents.contains_key(agent))
        .collect();
    match hits.len() {
        0 => bail!("{agent} 还没有安装，请先运行 wslagent install {agent}"),
        1 => Ok(hits.remove(0)),
        _ => match hits.iter().position(|r| r.env == DEFAULT_ENV) {
            Some(pos) => Ok(hits.remove(pos)),
            None => {
                let names: Vec<&str> = hits.iter().map(|r| r.env.as_str()).collect();
                bail!(
                    "{agent} 装在多个环境中（{}），请用 --env 指定",
                    names.join("、")
                )
            }
        },
    }
}

fn ensure_instance(record: &EnvRecord) -> Result<()> {
    if !wsl::exists(&record.instance) {
        bail!(
            "环境 {} 的 WSL 实例 {} 不存在（可能已被手动删除）。重新运行 wslagent install 可以重建",
            record.env,
            record.instance
        );
    }
    Ok(())
}

fn exit_code(status: std::process::ExitStatus) -> ExitCode {
    ExitCode::from(
        status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1),
    )
}

pub fn run(
    recipes: &[Recipe],
    id: &str,
    env: Option<&str>,
    agent_args: &[String],
) -> Result<ExitCode> {
    let recipe = find_recipe(recipes, id)?;
    require_wsl()?;
    let record = resolve_env(&recipe.id, env)?;
    ensure_instance(&record)?;
    let script = provision::launch_script(recipe, agent_args);
    let args = provision::shell_args(&record.instance, Some(&record.user), &script);
    let status = wsl::run_inherited_env(&args, &stored_keys()).context("无法启动 wsl.exe")?;
    Ok(exit_code(status))
}

/// API keys from Credential Manager plus the `WSLENV` entry that passes them
/// into Linux. Empty when none are stored.
fn stored_keys() -> Vec<(String, String)> {
    #[cfg(windows)]
    {
        use wslagent_core::secrets;
        let mut vars: Vec<(String, String)> = secrets::list()
            .into_iter()
            .filter_map(|name| Some((name.clone(), secrets::get(&name)?)))
            .collect();
        if !vars.is_empty() {
            let names: Vec<String> = vars.iter().map(|(n, _)| n.clone()).collect();
            let existing = std::env::var("WSLENV").ok();
            vars.push((
                "WSLENV".to_owned(),
                secrets::wslenv(existing.as_deref(), &names),
            ));
        }
        vars
    }
    #[cfg(not(windows))]
    Vec::new()
}

pub fn update(recipes: &[Recipe], args: &UpdateArgs) -> Result<ExitCode> {
    require_wsl()?;
    let mut tasks: Vec<(&Recipe, EnvRecord)> = Vec::new();
    if args.ids.is_empty() {
        let name = args.env.as_deref().unwrap_or(DEFAULT_ENV);
        check_env_name(name)?;
        let record = provision::load_env(name).with_context(|| {
            format!("环境 {name} 不存在。运行 wslagent install 安装 Agent 时会自动创建")
        })?;
        ensure_instance(&record)?;
        if record.agents.is_empty() {
            println!("环境 {name} 里还没有安装 Agent。");
            return Ok(ExitCode::SUCCESS);
        }
        for id in record.agents.keys() {
            match recipes.iter().find(|r| &r.id == id) {
                Some(recipe) => tasks.push((recipe, record.clone())),
                None => println!("跳过 {id}：当前版本的配方里已没有它"),
            }
        }
    } else {
        for id in &args.ids {
            let recipe = find_recipe(recipes, id)?;
            let record = resolve_env(&recipe.id, args.env.as_deref())?;
            ensure_instance(&record)?;
            tasks.push((recipe, record));
        }
    }

    let mut failed = Vec::new();
    for (recipe, record) in &tasks {
        let how = recipe
            .update
            .as_deref()
            .map(|u| format!("$ {u}"))
            .unwrap_or_else(|| "重新运行官方安装脚本".to_owned());
        println!("\n更新 {}（环境 {}）：{how}", recipe.name, record.env);
        let status = wsl::run_inherited(&attended(provision::shell_args(
            &record.instance,
            Some(&record.user),
            &provision::update_script(recipe),
        )))
        .context("无法启动 wsl.exe")?;
        if status.success() {
            if let Some(mut latest) = provision::load_env(&record.env) {
                latest.touch_agent(&recipe.id);
                provision::save_env(&latest).context("保存安装记录失败")?;
            }
        } else {
            failed.push(recipe.name.as_str());
        }
    }
    println!();
    if failed.is_empty() {
        println!("✔ 已更新 {} 个 Agent。", tasks.len());
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("更新失败：{}", failed.join("、"));
        Ok(ExitCode::FAILURE)
    }
}

pub fn uninstall(recipes: &[Recipe], args: &UninstallArgs) -> Result<ExitCode> {
    require_wsl()?;
    let mut tasks = Vec::new();
    for id in &args.ids {
        let recipe = find_recipe(recipes, id)?;
        let record = resolve_env(&recipe.id, args.env.as_deref())?;
        ensure_instance(&record)?;
        match provision::uninstall_script(recipe, args.purge) {
            Some(script) => tasks.push((recipe, record, script)),
            None => println!(
                "{} 的配方没有提供卸载命令，无法自动卸载。可以用 wslagent env remove 删除整个环境。",
                recipe.name
            ),
        }
    }
    if tasks.is_empty() {
        return Ok(ExitCode::FAILURE);
    }
    for (recipe, record, _) in &tasks {
        let extra = if args.purge {
            "，同时删除配置和登录信息"
        } else {
            ""
        };
        println!("将从环境 {} 卸载 {}{extra}", record.env, recipe.name);
    }
    if !confirmed(args.yes, "继续吗？", !args.purge)? {
        return Ok(ExitCode::SUCCESS);
    }
    let mut failed = false;
    for (recipe, record, script) in &tasks {
        println!("\n卸载 {}……", recipe.name);
        let status = wsl::run_inherited(&attended(provision::shell_args(
            &record.instance,
            Some(&record.user),
            script,
        )))
        .context("无法启动 wsl.exe")?;
        if !status.success() {
            eprintln!("卸载 {} 失败", recipe.name);
            failed = true;
            continue;
        }
        if let Some(mut latest) = provision::load_env(&record.env) {
            latest.agents.remove(&recipe.id);
            provision::save_env(&latest).context("保存安装记录失败")?;
        }
        println!("已卸载 {}。", recipe.name);
    }
    refresh_launchers(recipes);
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

pub fn env(recipes: &[Recipe], command: &EnvCommand) -> Result<ExitCode> {
    match command {
        EnvCommand::List => env_list(),
        EnvCommand::Shell { name } => env_shell(name),
        EnvCommand::Proxy { url, env } => env_proxy(env, url.as_deref()),
        EnvCommand::Share { path, name, env } => env_share(env, path.as_deref(), name.as_deref()),
        EnvCommand::Unshare { name, env } => env_unshare(env, name),
        EnvCommand::Snapshot { name, env, yes } => env_snapshot(env, name.as_deref(), *yes),
        EnvCommand::Snapshots { env, delete } => env_snapshots(env, delete.as_deref()),
        EnvCommand::Restore { snapshot, env, yes } => {
            let code = env_restore(env, snapshot, *yes)?;
            refresh_launchers(recipes);
            Ok(code)
        }
        EnvCommand::Remove { name, yes } => {
            let code = env_remove(name, *yes)?;
            refresh_launchers(recipes);
            Ok(code)
        }
    }
}

pub(crate) fn env_list() -> Result<ExitCode> {
    require_wsl()?;
    let instances = wsl::list();
    let records = provision::list_envs();
    let header: Vec<String> = [
        "环境",
        "WSL 实例",
        "发行版",
        "用户",
        "隔离",
        "状态",
        "Agent",
    ]
    .map(String::from)
    .to_vec();
    let mut rows: Vec<Vec<String>> = records
        .iter()
        .map(|r| {
            let state = instances
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(&r.instance))
                .map(|d| d.state.clone())
                .unwrap_or_else(|| "实例不存在".to_owned());
            let agents: Vec<&str> = r.agents.keys().map(String::as_str).collect();
            vec![
                r.env.clone(),
                r.instance.clone(),
                r.distro.clone(),
                r.user.clone(),
                r.isolation.to_string(),
                state,
                if agents.is_empty() {
                    "（无）".to_owned()
                } else {
                    agents.join(", ")
                },
            ]
        })
        .collect();
    // Managed-looking instances without a record (e.g. state was deleted).
    for d in instances.iter().filter(|d| d.is_managed()) {
        if !records
            .iter()
            .any(|r| r.instance.eq_ignore_ascii_case(&d.name))
        {
            let env = d.name.trim_start_matches(wsl::MANAGED_PREFIX).to_owned();
            rows.push(vec![
                env,
                d.name.clone(),
                "?".into(),
                "?".into(),
                "?".into(),
                d.state.clone(),
                "（无记录）".into(),
            ]);
        }
    }
    if rows.is_empty() {
        println!("还没有任何环境。运行 wslagent install 安装 Agent 时会自动创建。");
        return Ok(ExitCode::SUCCESS);
    }
    crate::print_table(&header, &rows);
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn env_shell(name: &str) -> Result<ExitCode> {
    check_env_name(name)?;
    require_wsl()?;
    let instance = provision::instance_name(name);
    if !wsl::exists(&instance) {
        bail!("环境 {name} 不存在。运行 wslagent install 安装 Agent 时会自动创建");
    }
    let mut args = vec!["-d".to_owned(), instance, "--cd".to_owned(), "~".to_owned()];
    if let Some(record) = provision::load_env(name) {
        args.extend(["-u".to_owned(), record.user]);
    }
    let status = wsl::run_inherited(&args).context("无法启动 wsl.exe")?;
    Ok(exit_code(status))
}

fn env_proxy(name: &str, url: Option<&str>) -> Result<ExitCode> {
    check_env_name(name)?;
    require_wsl()?;
    let instance = provision::instance_name(name);
    if !wsl::exists(&instance) {
        bail!("环境 {name} 不存在。运行 wslagent install 安装 Agent 时会自动创建");
    }
    let mut record = provision::load_env(name);
    let Some(url) = url else {
        match record.as_ref().and_then(|r| r.proxy.as_deref()) {
            Some(p) => println!("环境 {name} 的代理：{p}"),
            None => println!("环境 {name} 没有设置代理。"),
        }
        return Ok(ExitCode::SUCCESS);
    };
    let proxy = parse_proxy_arg(url)?;
    let script = provision::proxy_setup_script(proxy.as_deref());
    let status = wsl::run_inherited(&provision::shell_args(&instance, Some("root"), &script))
        .context("无法启动 wsl.exe")?;
    if !status.success() {
        bail!("写入代理设置失败");
    }
    match record.as_mut() {
        Some(r) => {
            r.proxy = proxy.clone();
            provision::save_env(r).context("保存环境记录失败")?;
        }
        None => println!(
            "注意：环境 {name} 没有安装记录（可能是第一次安装没有完成），下次运行 install 时请同时加上 --proxy {url}。"
        ),
    }
    match &proxy {
        Some(p) => {
            println!("已设置环境 {name} 的代理：{p}。之后打开的终端和启动的 Agent 都会使用它。")
        }
        None => println!("已取消环境 {name} 的代理。"),
    }
    Ok(ExitCode::SUCCESS)
}

/// Without anyone at the terminal, run the command detached from it so an
/// installer prompt cannot block (see [`provision::without_terminal`]).
fn attended(args: Vec<String>) -> Vec<String> {
    if interactive() {
        args
    } else {
        provision::without_terminal(args)
    }
}

/// `wslagent code`: open the environment in VS Code's WSL remote.
pub fn code(env: &str, path: Option<&str>) -> Result<ExitCode> {
    let record = recorded_env(env)?;
    let home = format!("/home/{}", record.user);
    let target = match path {
        Some(p) if p.starts_with('/') => p.to_owned(),
        Some(p) => format!("{home}/workspace/{}", p.trim_start_matches("~/workspace/")),
        None => format!("{home}/workspace"),
    };
    // `code` is a .cmd script, so it has to go through cmd.exe.
    let status = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "code", "--remote"])
        .arg(format!("wsl+{}", record.instance))
        .arg(&target)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("已在 VS Code 中打开 {target}（环境 {env}）。");
            Ok(ExitCode::SUCCESS)
        }
        _ => bail!(
            "无法启动 VS Code。请先安装 VS Code（https://code.visualstudio.com）和 WSL 扩展（ms-vscode-remote.remote-wsl），并确认 code 命令在 PATH 中"
        ),
    }
}

/// An environment that must have a record (we need its Linux user) and a live instance.
fn recorded_env(name: &str) -> Result<EnvRecord> {
    check_env_name(name)?;
    require_wsl()?;
    let record = provision::load_env(name).with_context(|| {
        format!("环境 {name} 不存在或没有安装记录。先运行 wslagent install 安装 Agent")
    })?;
    ensure_instance(&record)?;
    Ok(record)
}

fn env_share(env: &str, path: Option<&Path>, name: Option<&str>) -> Result<ExitCode> {
    let mut record = recorded_env(env)?;
    let Some(path) = path else {
        if record.shares.is_empty() {
            println!("环境 {env} 没有共享任何 Windows 文件夹。");
        } else {
            for (name, dir) in &record.shares {
                println!("~/workspace/{name}  ←  {}", dir.display());
            }
        }
        return Ok(ExitCode::SUCCESS);
    };
    let dir =
        std::path::absolute(path).with_context(|| format!("无效的路径 {}", path.display()))?;
    if !dir.is_dir() {
        bail!("{} 不是一个存在的文件夹", dir.display());
    }
    let source = provision::fstab_source(&dir).with_context(|| {
        format!(
            "无法共享 {}：只支持本机磁盘上的文件夹（如 D:\\code），路径中不能有 # $ ` ' \" 等字符",
            dir.display()
        )
    })?;
    let name = name
        .map(str::to_owned)
        .unwrap_or_else(|| provision::default_share_name(&dir));
    if !provision::is_valid_share_name(&name) {
        bail!("名字 {name} 不合法：只能包含字母、数字、. _ -，且不能以 . 开头");
    }
    let script = provision::share_script(&record.user, &source, &name);
    let status = wsl::run_inherited(&provision::shell_args(
        &record.instance,
        Some("root"),
        &script,
    ))
    .context("无法启动 wsl.exe")?;
    if !status.success() {
        bail!("挂载失败");
    }
    record.shares.insert(name.clone(), dir.clone());
    provision::save_env(&record).context("保存环境记录失败")?;
    println!(
        "已把 {} 共享到环境 {env} 的 ~/workspace/{name}，重启后自动挂载。\n\
         Agent 可以读写这个文件夹里的文件；在 Linux 文件系统中操作通常更快，大项目建议 git clone 到 ~/workspace。",
        dir.display()
    );
    Ok(ExitCode::SUCCESS)
}

fn env_unshare(env: &str, name: &str) -> Result<ExitCode> {
    let mut record = recorded_env(env)?;
    if !record.shares.contains_key(name) {
        let names: Vec<&str> = record.shares.keys().map(String::as_str).collect();
        bail!(
            "环境 {env} 没有名为 {name} 的共享。已有：{}",
            if names.is_empty() {
                "无".to_owned()
            } else {
                names.join(", ")
            }
        );
    }
    let script = provision::unshare_script(&record.user, name);
    let status = wsl::run_inherited(&provision::shell_args(
        &record.instance,
        Some("root"),
        &script,
    ))
    .context("无法启动 wsl.exe")?;
    if !status.success() {
        bail!("取消挂载失败");
    }
    record.shares.remove(name);
    provision::save_env(&record).context("保存环境记录失败")?;
    println!("已取消共享 ~/workspace/{name}（Windows 上的文件没有改动）。");
    Ok(ExitCode::SUCCESS)
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

fn env_snapshot(env: &str, name: Option<&str>, yes: bool) -> Result<ExitCode> {
    let record = recorded_env(env)?;
    #[cfg(windows)]
    let default_name = wslagent_core::sys::local_timestamp();
    #[cfg(not(windows))]
    let default_name = provision::now_unix().to_string();
    let name = name.map(str::to_owned).unwrap_or(default_name);
    if !snapshot::is_valid_name(&name) {
        bail!("快照名 {name} 不合法：只能包含字母、数字、. _ -");
    }
    if snapshot::load(env, &name).is_some() {
        bail!(
            "环境 {env} 已有名为 {name} 的快照，请换个名字，或先删除：wslagent env snapshots --delete {name}"
        );
    }
    let snap = Snapshot {
        name: name.clone(),
        env: env.to_owned(),
        created_at_unix: provision::now_unix(),
        record,
    };
    // Exporting the disk needs the instance stopped (the .vhdx is in use otherwise).
    if wsl::is_running(&snap.record.instance) {
        println!("拍快照需要先停止环境 {env}，其中正在运行的 Agent 和终端会被关闭。");
        if !confirmed(yes, "现在停止并拍快照吗？", true)? {
            return Ok(ExitCode::SUCCESS);
        }
        let stop = ["--terminate".to_owned(), snap.record.instance.clone()];
        if !wsl::run_quiet(&stop).unwrap_or(false) {
            bail!("无法停止环境 {env}");
        }
    }
    wait_for_disk_release(&snap.record.location.join("ext4.vhdx"));
    std::fs::create_dir_all(snapshot::dir(env)).context("无法创建快照目录")?;
    println!("正在给环境 {env} 拍快照 {name}（可能需要几分钟）……");
    let status = wsl::run_inherited(&snapshot::export_args(&snap)).context("无法启动 wsl.exe")?;
    if !status.success() {
        let _ = std::fs::remove_file(snap.disk());
        bail!("导出失败");
    }
    snapshot::save(&snap).context("保存快照信息失败")?;
    println!(
        "✔ 已保存快照 {name}（{}）：{}\n恢复：wslagent env restore {name}{}",
        gib(snap.size()),
        snap.disk().display(),
        env_flag(env)
    );
    Ok(ExitCode::SUCCESS)
}

/// WSL keeps a stopped instance's disk attached for a minute or so, and
/// exporting it meanwhile fails with ERROR_SHARING_VIOLATION. Wait (up to
/// three minutes) until the file can be opened.
fn wait_for_disk_release(disk: &std::path::Path) {
    const SHARING_VIOLATION: i32 = 32;
    // Deny other writers (share read only): fails while WSL has it open.
    let locked = || {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1); // FILE_SHARE_READ
        options
            .open(disk)
            .is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
    };
    if !locked() {
        return;
    }
    println!("等待 WSL 释放环境的磁盘文件（停止后通常需要一分钟左右）……");
    let start = std::time::Instant::now();
    while locked() && start.elapsed() < std::time::Duration::from_secs(180) {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

fn env_snapshots(env: &str, delete: Option<&str>) -> Result<ExitCode> {
    check_env_name(env)?;
    if let Some(name) = delete {
        let snap = snapshot::load(env, name)
            .with_context(|| format!("环境 {env} 没有名为 {name} 的快照"))?;
        snapshot::delete(&snap).context("删除快照失败")?;
        println!("已删除快照 {name}。");
        return Ok(ExitCode::SUCCESS);
    }
    let snaps = snapshot::list(env);
    if snaps.is_empty() {
        println!(
            "环境 {env} 还没有快照。拍一个：wslagent env snapshot{}",
            env_flag(env)
        );
        return Ok(ExitCode::SUCCESS);
    }
    let header: Vec<String> = ["快照", "大小", "Agent"].map(String::from).to_vec();
    let rows: Vec<Vec<String>> = snaps
        .iter()
        .map(|s| {
            let agents: Vec<&str> = s.record.agents.keys().map(String::as_str).collect();
            vec![s.name.clone(), gib(s.size()), agents.join(", ")]
        })
        .collect();
    crate::print_table(&header, &rows);
    Ok(ExitCode::SUCCESS)
}

fn env_restore(env: &str, name: &str, yes: bool) -> Result<ExitCode> {
    check_env_name(env)?;
    require_wsl()?;
    let snap = snapshot::load(env, name)
        .filter(|s| s.disk().is_file())
        .with_context(|| {
            format!(
                "环境 {env} 没有名为 {name} 的快照，可用 wslagent env snapshots{} 查看",
                env_flag(env)
            )
        })?;
    let instance = &snap.record.instance;
    let exists = wsl::exists(instance);
    if exists {
        println!(
            "将把环境 {env} 恢复到快照 {name}。快照之后的所有改动（包括 ~/workspace 里的文件）都会丢失。"
        );
        if !confirmed(yes, "确定恢复吗？", false)? {
            return Ok(ExitCode::SUCCESS);
        }
        let status = wsl::run_inherited(&["--unregister".to_owned(), instance.clone()])
            .context("无法启动 wsl.exe")?;
        if !status.success() {
            bail!("wsl --unregister {instance} 失败");
        }
    } else {
        println!("环境 {env} 当前不存在，将从快照 {name} 重新创建。");
    }
    std::fs::create_dir_all(&snap.record.location)
        .with_context(|| format!("无法创建目录 {}", snap.record.location.display()))?;
    let status = wsl::run_inherited(&snapshot::import_args(&snap)).context("无法启动 wsl.exe")?;
    if !status.success() {
        bail!(
            "导入失败。快照文件没有改动，可以重新运行 wslagent env restore {name}{}",
            env_flag(env)
        );
    }
    let status = wsl::run_inherited(&[
        "--manage".to_owned(),
        instance.clone(),
        "--set-default-user".to_owned(),
        snap.record.user.clone(),
    ])
    .context("无法启动 wsl.exe")?;
    if !status.success() {
        eprintln!("注意：设置默认用户失败，打开终端时可能以 root 登录。");
    }
    provision::save_env(&snap.record).context("保存环境记录失败")?;
    println!("✔ 已把环境 {env} 恢复到快照 {name}。");
    Ok(ExitCode::SUCCESS)
}

/// `doctor --network`: check HTTPS access to `hosts` from inside every environment.
pub fn env_network_checks(hosts: &[String]) -> Vec<Check> {
    if wsl::version().is_none() {
        return Vec::new();
    }
    // Every WSLAgent instance, recorded or not (a failed first install may
    // have left an instance without a record).
    let envs: Vec<(String, String, Option<String>)> = wsl::list()
        .into_iter()
        .filter(|d| d.is_managed())
        .map(|d| {
            let env = d.name[wsl::MANAGED_PREFIX.len()..].to_owned();
            let user = provision::load_env(&env).map(|r| r.user);
            (env, d.name, user)
        })
        .collect();
    if envs.is_empty() {
        return Vec::new();
    }
    let local_ports = preflight::local_proxy_ports();
    let mirrored = preflight::wsl_networking_mode() == "mirrored";
    let script = provision::network_probe_script(hosts);
    envs.iter()
        .map(|(env, instance, user)| {
            let title = format!("环境 {env} 联网");
            let args = provision::shell_args(instance, user.as_deref(), &script);
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let output = match wsl::run(&refs) {
                Ok((_, text)) => text,
                Err(e) => {
                    return Check::new("env_network", title, Status::Fail, format!("无法启动 wsl.exe：{e}"));
                }
            };
            let (proxy, ok, failed) = provision::parse_network_probe(&output);
            let via = proxy
                .as_deref()
                .map(|p| format!("（代理 {p}）"))
                .unwrap_or_else(|| "（未设置代理）".to_owned());
            if ok.is_empty() && failed.is_empty() {
                return Check::new("env_network", title, Status::Fail, "检测没有输出，环境可能无法启动");
            }
            if failed.is_empty() {
                return Check::new(
                    "env_network",
                    title,
                    Status::Pass,
                    format!("{} 个下载地址均可访问{via}", ok.len()),
                );
            }
            let status = if ok.is_empty() { Status::Fail } else { Status::Warn };
            let check = Check::new(
                "env_network",
                title,
                status,
                format!(
                    "{}/{} 个地址无法访问{via}：{}",
                    failed.len(),
                    ok.len() + failed.len(),
                    failed.join("、")
                ),
            );
            let flag = env_flag(env);
            match (&proxy, local_ports.first()) {
                (Some(_), _) => check.fix(format!(
                    "确认代理软件正在运行、端口正确；换代理用 wslagent env proxy <地址>{flag}，不用代理用 wslagent env proxy none{flag}"
                )),
                (None, Some(port)) if mirrored => check.fix(format!(
                    "本机 {port} 端口像是代理软件，可以试试：wslagent env proxy http://127.0.0.1:{port}{flag}"
                )),
                (None, Some(port)) => check.fix(format!(
                    "本机 {port} 端口像是代理软件。先在 %USERPROFILE%\\.wslconfig 的 [wsl2] 下设置 networkingMode=mirrored 并运行 wsl --shutdown，再运行 wslagent env proxy http://127.0.0.1:{port}{flag}"
                )),
                (None, None) => check.fix(format!(
                    "检查网络；需要代理时运行 wslagent env proxy <代理地址>{flag}"
                )),
            }
        })
        .collect()
}

fn env_remove(name: &str, yes: bool) -> Result<ExitCode> {
    check_env_name(name)?;
    require_wsl()?;
    let instance = provision::instance_name(name);
    let record = provision::load_env(name);
    if !wsl::exists(&instance) {
        provision::delete_env(name);
        wslagent_core::integrate::cleanup_instance_folder(&instance);
        println!("没有找到环境 {name} 的 WSL 实例 {instance}，已清理记录。");
        return Ok(ExitCode::SUCCESS);
    }
    let agents = record
        .as_ref()
        .map(|r| r.agents.keys().cloned().collect::<Vec<_>>().join("、"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "无".to_owned());
    println!("将删除环境 {name}（WSL 实例 {instance}），其中的 Agent：{agents}。");
    println!("环境里的所有文件（包括 ~/workspace 里的代码）都会被删除，无法恢复。");
    if !confirmed(yes, "确定删除吗？", false)? {
        return Ok(ExitCode::SUCCESS);
    }
    let status = wsl::run_inherited(&["--unregister".to_owned(), instance.clone()])
        .context("无法启动 wsl.exe")?;
    if !status.success() {
        bail!("wsl --unregister {instance} 失败");
    }
    let location = record
        .map(|r| r.location)
        .unwrap_or_else(|| provision::default_location(&instance));
    provision::cleanup_location(&location);
    provision::delete_env(name);
    wslagent_core::integrate::cleanup_instance_folder(&instance);
    println!("已删除环境 {name}。");
    let snaps = snapshot::list(name);
    if !snaps.is_empty() {
        println!(
            "它的 {} 个快照仍然保留，可以用 wslagent env restore <快照名>{} 恢复；不需要的话用 wslagent env snapshots{} --delete <快照名> 删除。",
            snaps.len(),
            env_flag(name),
            env_flag(name)
        );
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::parse_selection;

    #[test]
    fn parses_numbers_with_mixed_separators() {
        assert_eq!(parse_selection("1,3 5", 5), Ok(vec![0, 2, 4]));
        assert_eq!(parse_selection("2，2、1", 3), Ok(vec![1, 0]));
        assert!(parse_selection("0", 3).is_err());
        assert!(parse_selection("4", 3).is_err());
        assert!(parse_selection("a", 3).is_err());
    }
}
