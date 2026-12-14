//! Standalone recipe tests: turn the install plan WSLAgent would run for one
//! agent into a bash script that runs in a throwaway Linux (a container or a
//! scratch WSL instance) — install, verify, `uninstall --purge`, and check that
//! nothing is left behind. CI runs it daily against every recipe.

use crate::provision::{self, Action, Isolation, Mirror, Options, Plan, PlanError};
use crate::recipe::Recipe;
use std::fmt::Write as _;
use std::path::PathBuf;

/// Linux user the test creates.
pub const TEST_USER: &str = "agent";

/// The plan a fresh default environment would get for `recipe`.
pub fn test_plan(recipe: &Recipe, mirror: Option<Mirror>) -> Result<Plan, PlanError> {
    let opts = Options {
        env: provision::DEFAULT_ENV.to_owned(),
        distro: provision::DEFAULT_DISTRO.to_owned(),
        user: TEST_USER.to_owned(),
        isolation: Isolation::Standard,
        location: PathBuf::new(),
        web_download: false,
        include_interactive: false,
        unattended: true,
        reinstall: false,
        proxy: None,
        mirror,
    };
    provision::plan(&[recipe], &opts, false)
}

/// Bash script, run as root in a fresh Linux, that tests `recipe`'s install
/// plan end to end. Exits non-zero naming the first step that failed.
pub fn test_script(recipe: &Recipe, mirror: Option<Mirror>) -> Result<String, PlanError> {
    let plan = test_plan(recipe, mirror)?;
    let mut s = format!(
        r#"#!/usr/bin/env bash
# 由 `wslagent test-script {id}` 生成。
# 在全新的 Linux（容器或临时 WSL 实例）中以 root 运行：按 WSLAgent 的安装计划安装
# {name}，验证后执行 uninstall --purge，并检查是否卸载干净。
# 会创建用户 {user}、安装软件包，不要在日常使用的环境中运行。
set -uo pipefail
if [ "$(id -u)" != 0 ]; then
  echo "请以 root 运行" >&2
  exit 2
fi
U={user}
W=$(mktemp -d)
chmod 755 "$W"
trap 'rm -rf "$W"' EXIT
# 与 WSLAgent 无人值守安装一致：登录 shell、没有控制终端、stdin 为 /dev/null。
detach() {{
  if setsid -w true 2>/dev/null; then setsid -w "$@" </dev/null; else "$@" </dev/null; fi
}}
as_root() {{ (cd ~root && detach bash -lc ". '$1'"); }}
as_user() {{ detach sudo -H -u "$U" bash -lc "cd ~ && . '$1'"; }}
begin() {{
  if [ -n "${{GITHUB_ACTIONS:-}}" ]; then echo "::group::$1"; else echo "==> $1"; fi
}}
end() {{
  if [ -n "${{GITHUB_ACTIONS:-}}" ]; then echo "::endgroup::"; fi
}}
fail() {{
  end
  echo "✘ 失败：$1" >&2
  exit 1
}}
"#,
        id = recipe.id,
        name = recipe.name,
        user = TEST_USER,
    );

    let mut n = 0;
    let mut file = |s: &mut String, script: &str| {
        n += 1;
        let path = format!("\"$W/{n}.sh\"");
        let _ = writeln!(
            s,
            "printf %s {} | base64 -d > {path}",
            provision::base64(script.replace('\r', "").as_bytes())
        );
        path
    };

    for step in &plan.steps {
        let title = provision::shell_quote(&step.title);
        let Action::Shell {
            as_root, script, ..
        } = &step.action
        else {
            let _ = writeln!(s, "begin {title}\necho '（WSL 专用步骤，测试中跳过）'\nend");
            continue;
        };
        let _ = writeln!(s, "begin {title}");
        let _ = writeln!(s, "echo {}", provision::shell_quote(&step.display));
        if let Some(check) = &step.check {
            let path = file(&mut s, check);
            let _ = writeln!(
                s,
                "if id -u \"$U\" >/dev/null 2>&1 && as_user {path} >/dev/null 2>&1; then\n  \
                 echo \"已满足，跳过\"\nelse"
            );
        } else {
            s.push_str("if true; then\n");
        }
        let path = file(&mut s, script);
        let runner = if *as_root { "as_root" } else { "as_user" };
        let _ = writeln!(s, "  {runner} {path} || fail {title}\nfi\nend");
    }
    for d in &plan.deferred {
        let _ = writeln!(
            s,
            "echo {}",
            provision::shell_quote(&format!("（需要交互，测试中跳过）{}", d.command))
        );
    }

    let uninstall = provision::uninstall_script(recipe, true);
    let _ = writeln!(s, "begin '卸载（--purge）'");
    match &uninstall {
        Some(script) => {
            let path = file(&mut s, script);
            let _ = writeln!(s, "as_user {path} || fail '卸载（--purge）'\nend");
        }
        None => s.push_str("fail '配方没有 uninstall 命令'\n"),
    }

    let verify = provision::agent_script(recipe, &recipe.verify);
    let verify_path = file(&mut s, &verify);
    let _ = writeln!(
        s,
        "begin '检查是否卸载干净'\n\
         if as_user {verify_path} >/dev/null 2>&1; then fail '卸载后 verify 仍然成功'; fi"
    );
    if provision::profile_path_line(recipe).is_some() {
        let _ = writeln!(
            s,
            "if grep -q '# wslagent:{}$' ~{TEST_USER}/.profile 2>/dev/null; then \
             fail '~/.profile 中的 PATH 行没有删除'; fi",
            recipe.id
        );
    }
    let _ = writeln!(s, "end\necho \"✔ {} 安装、验证、卸载全部通过\"", recipe.id);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(uninstall: &str) -> Recipe {
        let text = format!(
            r#"
schema: 1
id: demo
name: Demo
vendor: Example
category: coding-agent
status: stable
homepage: https://example.com
docs: https://example.com/docs
summary: {{ zh: 示例, en: Demo }}
install:
  method: script
  steps:
    - run: curl -fsSL https://get.example.com/demo.sh | bash
  post_install:
    - run: demo onboard
      interactive: true
bin: demo
path: ~/.demo/bin
verify: demo --version
{uninstall}
launch: demo
verified_at: 2026-12-02
"#
        );
        serde_norway::from_str(&text).unwrap()
    }

    fn contains_script(script: &str, inner: &str) -> bool {
        script.contains(&provision::base64(inner.as_bytes()))
    }

    #[test]
    fn script_installs_verifies_and_purges() {
        let r = recipe("uninstall: [rm -f ~/.demo/bin/demo]\npurge: [rm -rf ~/.demo]");
        let s = test_script(&r, None).unwrap();
        assert!(s.starts_with("#!/usr/bin/env bash\n"));
        assert!(!s.contains('\r'));
        let install =
            provision::agent_script(&r, "curl -fsSL https://get.example.com/demo.sh | bash");
        assert!(contains_script(&s, &install));
        assert!(contains_script(
            &s,
            &provision::uninstall_script(&r, true).unwrap()
        ));
        // Install before uninstall, uninstall before the leftover check.
        let at = |needle: &str| s.find(needle).unwrap();
        assert!(at("begin '安装 Demo'") < at("begin '验证 Demo'"));
        assert!(at("begin '验证 Demo'") < at("begin '卸载（--purge）'"));
        assert!(at("begin '卸载（--purge）'") < at("begin '检查是否卸载干净'"));
        // The interactive onboarding step is listed, not run.
        assert!(s.contains("（需要交互，测试中跳过）demo onboard"));
        // ~/.demo/bin is not ~/.local/bin, so the PATH line must be gone afterwards.
        assert!(s.contains("# wslagent:demo$"));
        // wsl.exe steps cannot run outside WSL.
        assert!(s.contains("（WSL 专用步骤，测试中跳过）"));
    }

    #[test]
    fn script_fails_without_uninstall_commands() {
        let s = test_script(&recipe(""), None).unwrap();
        assert!(s.contains("fail '配方没有 uninstall 命令'"));
    }
}
