# Agent 配方（Recipes）

每个 YAML 文件描述一个 Agent 如何在 WSL 发行版中**安装、验证、更新、卸载和登录**。
WSLAgent 的安装引擎只读取这些配方，不在代码里写死任何 Agent，因此新增 Agent 只需要提交一个 YAML 文件。

## 已收录

| 配方 | Agent | 厂商 | 类型 | 状态 |
|---|---|---|---|---|
| [claude-code](claude-code.yaml) | Claude Code | Anthropic | 编程 | stable |
| [codex](codex.yaml) | Codex CLI | OpenAI | 编程 | stable |
| [antigravity-cli](antigravity-cli.yaml) | Antigravity CLI | Google | 编程 | stable |
| [copilot-cli](copilot-cli.yaml) | GitHub Copilot CLI | GitHub | 编程 | stable |
| [opencode](opencode.yaml) | OpenCode | Anomaly | 编程 | stable |
| [qwen-code](qwen-code.yaml) | Qwen Code | 阿里通义 | 编程 | stable |
| [kimi-code](kimi-code.yaml) | Kimi Code | 月之暗面 | 编程 | stable |
| [openclaw](openclaw.yaml) | OpenClaw | OpenClaw | 个人助理 | stable |
| [aider](aider.yaml) | Aider | Aider | 编程 | stable |
| [goose](goose.yaml) | goose | AAIF / Linux 基金会 | 通用 | stable |
| [grok-build](grok-build.yaml) | Grok Build CLI（原 Cursor CLI） | xAI | 编程 | beta |
| [gemini-cli](gemini-cli.yaml) | Gemini CLI | Google | 编程 | deprecated |

安装命令全部取自各 Agent 官网或官方仓库，核对日期见每个文件的 `verified_at`。
调研过程和来源见 [docs/agents-research.md](../docs/agents-research.md)。

## 字段说明（schema 1）

| 字段 | 必填 | 说明 |
|---|---|---|
| `schema` | 是 | 配方格式版本，目前为 `1` |
| `id` | 是 | 唯一标识，与文件名一致，小写加连字符 |
| `name` / `vendor` | 是 | 显示名称、厂商 |
| `category` | 是 | `coding-agent`、`personal-assistant` 等 |
| `status` | 是 | `stable`、`beta`（安装方式可能变化）、`deprecated`（默认隐藏） |
| `homepage` / `docs` / `source` | 部分 | 官网、安装文档、源码仓库（开源项目才有 `source`） |
| `summary.zh` / `summary.en` | 是 | 一句话介绍，用于界面卡片 |
| `notes` | 否 | 需要提醒用户的事项 |
| `requires.packages` | 否 | 按包管理器（`apt` / `dnf` / `pacman` / `apk`）列出的系统依赖 |
| `requires.optional_packages` | 否 | 可选依赖，`reason` 说明用途 |
| `requires.runtime` | 否 | 运行时版本要求。目前支持 `node: ">=N"`：WSLAgent 会自动安装 Node.js LTS（主版本 ≥ N），npm 全局包装到 `~/.local` |
| `requires.systemd` | 否 | 为 `true` 时，引擎确保 `/etc/wsl.conf` 中开启 systemd |
| `install.steps` | 是 | 按顺序执行的命令，以普通用户身份运行 |
| `install.post_install` | 否 | 安装后步骤，`interactive: true` 表示需要在终端里与用户交互 |
| `install.alternatives` | 否 | 备用安装方式（npm、uv 等），主方式失败时可供用户选择 |
| `bin` / `path` | 是 / 否 | 可执行文件名，以及需要加入 PATH 的目录。`~/.local/bin` 始终在 PATH 中；其他目录由 WSLAgent 写进 `~/.profile`（带 `# wslagent:<id>` 标记），卸载时删除 |
| `verify` | 是 | 安装是否成功的检查命令（退出码为 0 即成功） |
| `doctor` / `health` | 否 | 自带的诊断、健康检查命令 |
| `update` / `uninstall` / `purge` | 否 | 更新、卸载、彻底清除（含配置）命令。没有 `update` 时，`wslagent update` 会重新运行安装步骤 |
| `auth.interactive` | 否 | 交互式登录方式说明 |
| `auth.env` | 否 | 可注入的凭据环境变量，由 WSLAgent 存放在 Windows 凭据管理器中 |
| `launch` | 是 | 启动命令 |
| `verified_at` | 是 | 最近一次对照官方文档核对的日期 |

所有发行版共用的基础依赖（`curl`、`ca-certificates`、`git`、`bash`）由引擎统一安装，配方里不必重复列出。

## 贡献新配方

1. 复制一个现有配方，改成新的 `id.yaml`。
2. **安装命令必须来自官方文档或官方仓库**，在 PR 描述中附上链接。
3. 用 `wslagent test-script <id> -o test.sh` 生成测试脚本，在全新的 WSL 实例或容器里以 root 运行（步骤见 [CONTRIBUTING.md](../CONTRIBUTING.md)）。它会安装、`verify`、`uninstall --purge`，并检查卸载后 `verify` 失败、`~/.profile` 里的 PATH 行已删除。安装脚本写进 `~/.bashrc` 的内容和下载缓存要自己再确认一下是否清理干净。安装脚本如果会提问（读 `/dev/tty`），在 `install.env` 里用它提供的环境变量关掉（测试脚本和 WSLAgent 一样在没有终端的情况下运行，会提问的安装脚本会失败或卡住）。
4. 不确定的字段写上 `# TODO:` 注释，不要猜。
