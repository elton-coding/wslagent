# 主流 Linux Agent 安装方式调研

调研日期：2026-12-02。安装命令以各 Agent 官网或官方仓库为准；第三方博客只用来发现线索，不作为依据。

## 结论

1. **绝大多数 Agent 都提供一行命令的官方安装脚本**（`curl … | bash`），而且安装在用户目录下，不需要 root、不需要预装 Node.js。这对 WSLAgent 很有利：配方引擎只要能在 WSL 里以普通用户身份执行命令即可。
2. npm 仍然是常见的备用方式，但对 Node 版本要求越来越高（多数要求 Node.js 22 及以上，OpenClaw 要求 24.16 及以上）。引擎需要能按需安装指定版本的 Node（计划用 fnm 或 nvm）。
3. 近期变化较大，配方必须带核对日期并定期复查：
   - **Gemini CLI 已进入淘汰期**：2026-06-18 起对个人订阅和免费用户停止服务，官方迁移目标是 **Antigravity CLI**（命令 `agy`）。
   - **Cursor CLI 已并入 Grok Build**（2026-11-30 改名，与 xAI 的 Grok CLI 合并），安装地址各来源不一致，暂列为 beta。
   - **goose** 已从 Block 转到 Linux 基金会的 Agentic AI Foundation，仓库变为 `aaif-goose/goose`。
   - **OpenCode** 的安装地址和 npm 包名已更新为 `opencode.ai/v2/install` 和 `@opencode/cli`。
   - **Kimi CLI** 已演进为 **Kimi Code**，旧的 `uv tool install kimi-cli` 方式不再推荐。
4. 有几个 Agent 的 Windows 原生版本依赖 Git Bash（例如 Kimi Code、Claude Code 的 Bash 工具），OpenClaw 在 Linux/WSL2 上用 systemd 托管后台服务，Claude Code 的沙箱在 Linux 上依赖 bubblewrap。这些都是"在 WSL 里跑 Linux 版 Agent 更合适"的直接证据，可以写进产品介绍。

## 一览表

| Agent | 推荐安装命令（Linux / WSL） | 命令 | 需要 Node | 登录方式 |
|---|---|---|---|---|
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` | `claude` | 否 | 浏览器登录，或 `ANTHROPIC_API_KEY` |
| Codex CLI | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | `codex` | 否 | ChatGPT 账号或 API Key |
| Antigravity CLI | `curl -fsSL https://antigravity.google/cli/install.sh \| bash` | `agy` | 否 | Google 账号 |
| GitHub Copilot CLI | `curl -fsSL https://gh.io/copilot-install \| bash` | `copilot` | 否（npm 方式需 22+） | `/login`，或 `COPILOT_GITHUB_TOKEN` |
| OpenCode | `curl -fsSL https://opencode.ai/v2/install \| bash` | `opencode` | 否 | 界面内 `/connect` |
| Qwen Code | `curl -fsSL https://qwen-code-assets.oss-cn-hangzhou.aliyuncs.com/installation/install-qwen-standalone.sh \| bash` | `qwen` | 否（npm 方式需 22+） | 首次运行选择提供商，`/auth` |
| Kimi Code | `curl -fsSL https://code.kimi.com/kimi-code/install.sh \| bash` | `kimi` | 否（npm 方式需 22.19+） | `/login`（OAuth 或 API Key） |
| OpenClaw | `curl -fsSL --proto '=https' --tlsv1.2 https://openclaw.ai/install.sh \| bash` | `openclaw` | 脚本自动安装 Node 24 | `openclaw onboard` 向导 |
| Aider | `curl -LsSf https://aider.chat/install.sh \| sh` | `aider` | 否（脚本自动准备 Python 3.12） | `--api-key` 参数或环境变量 |
| goose | `curl -fsSL https://github.com/aaif-goose/goose/releases/download/stable/download_cli.sh \| bash` | `goose` | 否 | `goose configure` |
| Grok Build（原 Cursor CLI） | `curl -fsSL https://x.ai/cli/unified/install.sh \| bash`（待复核） | `grok` | 否 | 账号登录 |
| Gemini CLI（淘汰中） | `npm install -g @google/gemini-cli` | `gemini` | 是 | `GEMINI_API_KEY`（仅企业 / 付费 API Key） |

## 待确认事项

以下信息在官方页面上没有找到，配方中已用 `# TODO:` 标出，实现前需在真实环境验证：

- Antigravity CLI、Copilot CLI、OpenCode、Qwen Code、goose、Grok Build 的版本命令（暂用 `command -v <命令>` 检查）。
- goose 安装脚本在精简发行版上是否需要额外安装 `bzip2`。
- Grok Build 的最终安装地址（两个来源不一致）。
- Gemini CLI 当前的 Node 版本要求。
- Codex、Qwen Code、Kimi Code、Aider、goose 的 API Key 环境变量名（先只支持交互式登录）。

## 来源

官方文档和仓库：

- Claude Code：https://code.claude.com/docs/en/setup
- Codex CLI：https://github.com/openai/codex 、https://learn.chatgpt.com/docs/codex/cli
- Gemini CLI 迁移公告：https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/
- Antigravity CLI：https://github.com/google-antigravity/antigravity-cli
- Gemini CLI：https://geminicli.com/docs/get-started/installation
- GitHub Copilot CLI：https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli
- OpenCode：https://opencode.ai/docs 、https://github.com/anomalyco/opencode
- Qwen Code：https://qwenlm.github.io/qwen-code-docs/en/users/overview
- Kimi Code：https://github.com/MoonshotAI/kimi-code 、https://moonshotai.github.io/kimi-code/en/guides/getting-started
- OpenClaw：https://docs.openclaw.ai/install/installer
- Aider：https://aider.chat/docs/install.html
- goose：https://github.com/aaif-goose/goose
- Grok Build：https://docs.grok.com/build/whats-new 、https://cursor.com/cli

用于发现线索的第三方资料：

- https://forum.cursor.com/t/cli-agent-binary-name-collision-with-grok-cli-login-goes-to-wrong-oauth-provider/166249
- https://neurohive.io/en/guides/cursor-ai-grok-build-guide/
- https://kilo.ai/articles/best-cli-coding-agents
- https://dev.to/soulentheo/every-ai-coding-cli-in-2026-the-complete-map-30-tools-compared-4gob
