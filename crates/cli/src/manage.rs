//! Managing agents and the environments (WSL instances) they live in:
//! `install`, `uninstall`, `run` and `env`.

use crate::{display_width, pad};
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand, ValueEnum};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use wslagent_core::provision::{self, Action, DEFAULT_ENV, EnvRecord, Event, Isolation, Phase};
use wslagent_core::recipe::{self, Recipe, RecipeStatus};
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

fn prompt(question: &str) -> Result<String> {
    print!("{question}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

fn confirm(question: &str, default_yes: bool) -> Result<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    let answer = prompt(&format!("{question} {hint} "))?.to_lowercase();
    Ok(if answer.is_empty() {
        default_yes
    } else {
        matches!(answer.as_str(), "y" | "yes" | "是")
    })
}

/// Ask for confirmation unless `--yes`; refuses to guess when there is no terminal.
fn confirmed(yes: bool, question: &str, default_yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("当前不是交互式终端，请加 --yes 确认执行");
    }
    let ok = confirm(question, default_yes)?;
    if !ok {
        println!("已取消。");
    }
    Ok(ok)
}

fn require_wsl() -> Result<()> {
    if wsl::version().is_none() {
        bail!("没有检测到可用的 WSL。请先运行 wslagent doctor 查看如何安装");
    }
    Ok(())
}

fn check_env_name(name: &str) -> Result<()> {
    if !provision::is_valid_env_name(name) {
        bail!("环境名 {name} 不合法：只能包含小写字母、数字和连字符");
    }
    Ok(())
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
fn pick_agents(recipes: &[Recipe], installed: &[String]) -> Result<Vec<String>> {
    if !std::io::stdin().is_terminal() {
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

pub fn install(dir: &Path, args: &InstallArgs) -> Result<ExitCode> {
    check_env_name(&args.env)?;
    let recipes = recipe::load_dir(dir)?;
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
        ids = pick_agents(&recipes, &installed)?;
        if ids.is_empty() {
            println!("没有选择任何 Agent，已取消。");
            return Ok(ExitCode::SUCCESS);
        }
    }
    let mut selected: Vec<&Recipe> = Vec::new();
    for id in &ids {
        let r = find_recipe(&recipes, id)?;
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
        Some("none") => None,
        Some(url) => {
            if !provision::is_valid_proxy(url) {
                bail!(
                    "代理地址 {url} 不合法，应形如 http://127.0.0.1:10808 或 socks5h://127.0.0.1:1080"
                );
            }
            Some(url.to_owned())
        }
        None => record.as_ref().and_then(|r| r.proxy.clone()),
    };
    if exists && args.distro.is_some() {
        println!("注意：环境 {} 已存在，忽略 --distro。", args.env);
    }
    let interactive_terminal = std::io::stdin().is_terminal();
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
        reinstall: args.reinstall,
        proxy,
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
    println!("\n将依次执行：");
    for (i, step) in plan.steps.iter().enumerate() {
        println!("  {:>2}. {}", i + 1, step.title);
        // Root setup scripts are shown as a description, everything else as the real command.
        let prompt = match step.action {
            Action::Shell { as_root: true, .. } => "",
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

    let result = provision::execute(&plan, |event| match event {
        Event::Start { index, total, step } => {
            println!("\n[{}/{total}] {}", index + 1, step.title);
            if step.phase != Phase::Setup {
                println!("$ {}", step.display);
            }
        }
        Event::Skipped {
            index,
            total,
            step,
            reason,
        } => println!("\n[{}/{total}] {}：{reason}", index + 1, step.title),
    });
    if let Err(e) = result {
        eprintln!("\n安装没有完成：{e}");
        eprintln!("问题解决后重新运行同一条命令，已完成的部分会自动跳过。");
        return Ok(ExitCode::FAILURE);
    }

    provision::save_env(&EnvRecord::after_install(record, &plan))
        .context("安装已完成，但保存安装记录失败")?;

    let env_flag = if plan.env == DEFAULT_ENV {
        String::new()
    } else {
        format!(" --env {}", plan.env)
    };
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

pub fn run(dir: &Path, id: &str, env: Option<&str>, agent_args: &[String]) -> Result<ExitCode> {
    let recipes = recipe::load_dir(dir)?;
    let recipe = find_recipe(&recipes, id)?;
    require_wsl()?;
    let record = resolve_env(&recipe.id, env)?;
    ensure_instance(&record)?;
    let script = provision::launch_script(recipe, agent_args);
    let status = wsl::run_inherited(&provision::shell_args(
        &record.instance,
        Some(&record.user),
        &script,
    ))
    .context("无法启动 wsl.exe")?;
    Ok(exit_code(status))
}

pub fn uninstall(dir: &Path, args: &UninstallArgs) -> Result<ExitCode> {
    let recipes = recipe::load_dir(dir)?;
    require_wsl()?;
    let mut tasks = Vec::new();
    for id in &args.ids {
        let recipe = find_recipe(&recipes, id)?;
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
        let status = wsl::run_inherited(&provision::shell_args(
            &record.instance,
            Some(&record.user),
            script,
        ))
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
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

pub fn env(command: &EnvCommand) -> Result<ExitCode> {
    match command {
        EnvCommand::List => env_list(),
        EnvCommand::Shell { name } => env_shell(name),
        EnvCommand::Remove { name, yes } => env_remove(name, *yes),
    }
}

fn env_list() -> Result<ExitCode> {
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

fn env_shell(name: &str) -> Result<ExitCode> {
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

fn env_remove(name: &str, yes: bool) -> Result<ExitCode> {
    check_env_name(name)?;
    require_wsl()?;
    let instance = provision::instance_name(name);
    let record = provision::load_env(name);
    if !wsl::exists(&instance) {
        provision::delete_env(name);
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
    println!("已删除环境 {name}。");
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
