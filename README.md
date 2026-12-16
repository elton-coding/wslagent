<div align="center">

# WSLAgent

**一键在 Windows 上拥有 Linux 版 AI Agent**

自动搭好 WSL2 Linux 环境，再把 Claude Code、Codex、Antigravity、Copilot、OpenCode、Qwen Code、Kimi Code、OpenClaw 等主流 Agent 装好、配好，点一下就能用。

![platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![backend](https://img.shields.io/badge/backend-WSL2-E95420)
![license](https://img.shields.io/badge/license-MIT-green)
![release](https://img.shields.io/github/v/release/elton-coding/wslagent)
![recipes](https://github.com/elton-coding/wslagent/actions/workflows/recipes.yml/badge.svg)
![status](https://img.shields.io/badge/status-开发中-orange)

简体中文 | [English](README.en.md)

</div>

> [!NOTE]
> 双击即用的引导模式和完整命令行已经可用；图形窗口界面等功能按[路线图](#路线图)逐步实现。欢迎 Star 关注进度，或参与[贡献 Agent 配方](recipes/README.md)。

---

## 为什么要用 Linux 版的 Agent？

如今几乎所有主流 AI Agent 都同时提供 Windows 和 Linux 版本，但在 Linux 里运行，体验往往明显更好：

| | 在 Windows 上直接运行 | 在 WSLAgent 的 Linux 环境中运行 |
|---|---|---|
| **命令执行** | Agent 生成的多是 bash 命令，常遇到 PowerShell 引号转义、反斜杠路径、CRLF 换行等问题 | 原生 bash 环境，`grep`、`sed`、`find`、`make` 开箱即用，Agent 少走弯路 |
| **额外依赖** | 部分 Agent 需要另装 Git for Windows / Git Bash 才能正常工作 | 不需要 |
| **安全沙箱** | 能力有限 | Claude Code、Codex 等可以使用 Linux 内核提供的沙箱机制，限制 Agent 能访问的文件和网络 |
| **与生产环境一致** | 本地是 Windows，服务器、Docker、CI 却是 Linux | 开发、测试、部署用同一套环境，`apt install` 一行装好工具链 |
| **文件性能** | `git status`、`npm install` 等大量小文件操作较慢 | 项目放在 Linux 文件系统里，通常明显更快 |
| **后台常驻** | 需要自己处理服务管理 | 用 systemd 托管，例如 OpenClaw 的 Gateway 服务 |
| **出问题怎么办** | Agent 改坏的是你的系统 | Agent 运行在独立的 Linux 实例里，删掉重建或回滚快照即可，Windows 不受影响 |

## 那为什么不自己装？

自己在 Windows 上配置一套能用的 Linux Agent 环境，通常要过这些关：

- 进 BIOS 开启 CPU 虚拟化，打开 Windows 功能，重启，再安装 WSL
- 选发行版、建用户、换国内软件源
- 每个 Agent 的安装方式都不一样：有的用安装脚本，有的要特定版本的 Node.js 或 Python
- 配置 PATH、代理，处理 WSL 里的浏览器登录
- 把 Agent 加到 Windows Terminal，让它和 VS Code 配合使用

**WSLAgent 把这些步骤全部自动化。** 你只需要选择想用的 Agent。

## 功能

- 🖱️ **双击即用**：双击 `wslagent.exe` 进入引导模式，按提示开启 WSL、选 Agent、装好就能启动；也有完整的命令行，方便写进脚本
- 🩺 **环境体检与自动修复**：检查系统版本、CPU 虚拟化、WSL 功能和磁盘空间；WSL 没开就自动以管理员身份开启，需要重启时登录后自动继续
- 🤖 **主流 Agent 一键安装**：安装命令全部来自各 Agent 官网，安装前完整展示将要执行的命令；需要 Node.js 的自动装好
- ✅ **想装哪些就选哪些**：一次勾选多个 Agent，统一安装、更新、卸载
- 🧱 **环境可共用也可分开**：默认所有 Agent 装进同一个 Linux 环境，共用代码目录、随时换着用；想隔离的 Agent 可以单独放进另一个环境。都不会弄乱你自己已有的 WSL 发行版
- 🔒 **三档隔离**：宽松 / 标准 / 严格，可禁止 Agent 读写 Windows 磁盘、调用 Windows 程序
- 📂 **只共享你指定的文件夹**：隔离模式下也能把某个 Windows 项目目录挂进 `~/workspace`
- 📸 **快照与回滚**：执行高风险任务前一键拍快照，出问题一键恢复，删掉的环境也能找回
- 🔑 **API Key 安全保管**：存放在 Windows 凭据管理器中，启动 Agent 时注入，不写入 Linux 磁盘
- 🌏 **国内网络友好**：Ubuntu 系统镜像、apt、Node.js、npm 都可以走清华 / 中科大 / 阿里云镜像；代理一条命令配置，联网诊断直接给出修复命令
- 🚀 **开箱即用的入口**：自动生成开始菜单快捷方式和 Windows Terminal 配置，`wslagent code` 用 VS Code 打开

## 支持的 Agent

| Agent | 厂商 | 特点 |
|---|---|---|
| **Claude Code** | Anthropic | 擅长理解大型代码库、多文件重构和长任务自主执行 |
| **Codex CLI** | OpenAI | 开源，可用 ChatGPT 账号登录 |
| **Antigravity CLI** | Google | Gemini CLI 的继任者，用 Google 账号登录 |
| **GitHub Copilot CLI** | GitHub | 与 GitHub 仓库、Issue、PR 深度集成 |
| **OpenCode** | Anomaly | 完全开源，不绑定模型厂商，可接本地模型 |
| **Qwen Code** | 阿里通义 | 开源，安装包托管在阿里云，国内下载快 |
| **Kimi Code** | 月之暗面 | 开源，支持 Kimi 账号和开放平台 API Key |
| **OpenClaw** | OpenClaw | 开源个人 AI 助理，以后台服务常驻 |
| **Aider** | Aider | 老牌开源结对编程工具，每次修改自动提交 Git |
| **goose** | Linux 基金会 AAIF | 开源通用 Agent，可接入 85+ 模型提供商 |
| **Grok Build CLI** | xAI | 原 Cursor CLI（Beta） |

所有配方每天由 GitHub Actions 在全新的 Ubuntu、Debian、Fedora、Arch 容器里实际安装、验证、卸载一遍（上方 recipes 徽章），Agent 改了安装方式能第一时间发现。

想要的 Agent 不在列表里？每个 Agent 只是 [`recipes/`](recipes/) 下的一个 YAML 文件，欢迎[提交配方](recipes/README.md#贡献新配方)。

> 各 Agent 本身需要相应的账号、订阅或 API Key，WSLAgent 只负责安装和配置。

## 工作原理

```mermaid
flowchart LR
    A[启动 WSLAgent] --> B{环境体检}
    B -- 需要修复 --> C[开启虚拟化 / WSL 功能<br/>必要时重启后续装]
    C --> B
    B -- 通过 --> D[勾选要安装的 Agent]
    D --> E[创建或复用 Linux 环境<br/>配置隔离、镜像、代理]
    E --> F[按官方配方逐个安装 Agent]
    F --> G[登录 / 填写 API Key]
    G --> H[从 Windows Terminal、<br/>快捷方式或 VS Code 启动]
```

## 快速开始

命令行版本可以体检、安装、启动、更新和管理 Agent。程序只有一个 `wslagent.exe`（约 2MB），Agent 配方已经内置，不需要安装其他东西。

### 下载

**方式一：PowerShell 一键下载**（推荐）。下载到 `%LOCALAPPDATA%\Programs\wslagent` 并加入当前用户的 PATH，之后在任意终端都能直接运行 `wslagent`：

```powershell
$dir = "$env:LOCALAPPDATA\Programs\wslagent"; New-Item -ItemType Directory -Force $dir | Out-Null; Invoke-WebRequest https://github.com/elton-coding/wslagent/releases/latest/download/wslagent.exe -OutFile "$dir\wslagent.exe"; $p = [Environment]::GetEnvironmentVariable('Path', 'User'); if (";$p;" -notlike "*;$dir;*") { [Environment]::SetEnvironmentVariable('Path', "$p;$dir", 'User') }
```

运行后**重新打开终端**，PATH 才会生效。

**方式二：手动下载**。从 [Releases](../../releases/latest) 下载 `wslagent.exe`，放进任意文件夹，在该文件夹打开终端，用 `.\wslagent.exe` 运行。可以用同页的 `SHA256SUMS.txt` 核对文件（`Get-FileHash wslagent.exe`）。

> [!NOTE]
> 程序暂时没有代码签名（计划在 v1.0 加上）。从浏览器下载后第一次运行，Windows 可能提示"Windows 已保护你的电脑"，点**更多信息 → 仍要运行**即可。源码完全公开，也可以自己编译（见下文）。

### 使用

最简单的方式：**双击 `wslagent.exe`**（或在终端里不带参数运行 `wslagent`），按提示一步步来。引导模式会在需要时开启 WSL2、让你勾选 Agent、检测代理，装好后可以直接从菜单启动。

装好的 Agent 会出现在**开始菜单的 WSLAgent 文件夹**和 **Windows Terminal 的下拉菜单**里，点一下就能启动。

也可以用命令行：

```powershell
wslagent setup                           # 开启 WSL2（没装时自动以管理员身份安装）
wslagent doctor                          # 环境体检；加 --network 检测 Windows 和各环境内能否访问下载地址
wslagent list                            # 列出可安装的 Agent，以及装在哪个环境
wslagent install                         # 从列表里选择要安装的 Agent（输入编号，如 1,3,5）
wslagent install claude-code codex       # 或直接指定，可以写多个
wslagent run claude-code                 # 在 ~/workspace 中启动 Agent
wslagent run claude-code -- --version    # -- 之后的参数原样传给 Agent
wslagent update                          # 把环境里的 Agent 都更新到最新版本（也可以指定，如 update codex）
wslagent env shell                       # 打开 Linux 终端
wslagent self-update                     # 把 WSLAgent 自己更新到最新版本（安装配方也随之更新）
wslagent code                            # 用 VS Code 打开 ~/workspace（需要 VS Code 的 WSL 扩展）
```

### 环境

一个**环境**就是一个由 WSLAgent 管理的 WSL 实例（名为 `wslagent-<环境名>`）。默认所有 Agent 都装进 `default` 环境，共用 `~/workspace`；想把某个 Agent 隔离开，就放进另一个环境。新环境默认用 Ubuntu 24.04，也可以选 Debian、Fedora 或 Arch Linux：

```powershell
wslagent install openclaw --env assistant --isolation strict   # 新建 assistant 环境，严格隔离
wslagent install codex --env fedora --distro FedoraLinux-45    # 用别的发行版（Debian、FedoraLinux-45、archlinux）
wslagent env list                                              # 查看所有环境和其中的 Agent
wslagent uninstall codex                                       # 从环境中卸载 Agent（--purge 同时删除配置）
wslagent env remove assistant                                  # 删除整个环境
```

**共享 Windows 文件夹**：标准和严格隔离下 Agent 看不到 Windows 磁盘。想让它处理 Windows 上的某个项目，只共享那一个文件夹：

```powershell
wslagent env share D:\code\my-app        # 挂载到 ~/workspace/my-app，重启后自动挂载
wslagent env share                       # 查看已共享的文件夹
wslagent env unshare my-app              # 取消共享（不会删除 Windows 上的文件）
```

**快照**：让 Agent 做大改动之前先拍个快照，改坏了一条命令恢复。快照在 `env remove` 之后仍然保留：

```powershell
wslagent env snapshot --name before-refactor   # 拍快照（会先停止环境；不写名字就用当前时间）
wslagent env snapshots                         # 查看快照
wslagent env restore before-refactor           # 恢复到快照（之后的改动会丢失）
```

**API Key**：用 API Key 而不是账号登录的 Agent，可以把 Key 存进 Windows 凭据管理器，启动时自动传入，不会写进 Linux 的任何文件：

```powershell
wslagent key set ANTHROPIC_API_KEY       # 粘贴 Key（输入时不显示）
wslagent key list                        # 查看已保存的 Key 和各 Agent 用到的变量
wslagent key rm ANTHROPIC_API_KEY
```

安装前会列出全部步骤和命令等你确认；`--dry-run` 只看步骤不执行。安装中断后重新运行同一条命令，已完成的部分会自动跳过。

需要 Node.js 的 Agent（例如用 npm 安装的 Gemini CLI），WSLAgent 会先从 nodejs.org 下载官方 Node.js LTS 装进环境并校验 SHA-256，不需要你手动配置。

### 国内镜像

`--mirror tuna`（也可以是 `ustc`、`aliyun`）让下载尽量走国内镜像：Ubuntu、Fedora、Arch 的系统镜像（按微软官方清单校验 SHA-256；Debian 没有国内镜像，从官方地址下载）、apt / dnf / pacman 软件源、Node.js、npm 和 PyPI（pip、uv，Aider 会用到）。各 Agent 的安装包仍从官网下载，需要时配合下面的代理一起用。设置会记在环境里，`--mirror none` 恢复官方源：

```powershell
wslagent install qwen-code kimi-code --mirror tuna
```

引导模式在中文 Windows 上、且没有选择代理时会主动询问是否使用镜像。

### 代理

如果 Windows 上需要代理才能访问外网，用 `--proxy` 让环境里的软件源、Agent 安装脚本和 Agent 本身都走代理。代理设置会记在环境里，之后往同一环境装 Agent 时自动沿用；`--proxy none` 取消：

```powershell
wslagent install claude-code codex --proxy http://127.0.0.1:10808
wslagent env proxy http://127.0.0.1:10808     # 给已有环境设置代理（none 取消，不带参数查看当前设置）
```

不确定要不要代理、端口是多少？运行 `wslagent doctor --network`：它会在每个环境里实际访问一遍各 Agent 的下载地址，并查找本机常见的代理端口（Clash 7890、v2rayN 10808 等），访问失败时直接给出可以复制运行的命令。

WSL 使用镜像网络模式（`.wslconfig` 中 `networkingMode=mirrored`）时，环境里的 `127.0.0.1` 就是 Windows 本机，可以直接填 Windows 上代理软件的本地端口。

### 从源码编译

需要 [Rust](https://rustup.rs) 和 Visual Studio 生成工具（MSVC）：

```powershell
git clone https://github.com/elton-coding/wslagent.git
cd wslagent
cargo build --release      # 生成 target\release\wslagent.exe
```

`winget install WSLAgent` 和图形窗口界面还在规划中。

## 系统要求

- Windows 10 2004（build 19041）及以上，或 Windows 11；家庭版也可以
- CPU 支持并已在 BIOS 中开启虚拟化（Intel VT-x / AMD-V）
- 建议 8GB 以上内存，每个 Agent 环境预留 5GB 以上磁盘空间
- 如果 Windows 本身运行在虚拟机里，宿主机需要开启嵌套虚拟化

## 安全与隐私

- **安装命令可审查**：所有配方开源，安装前完整展示将要执行的命令和下载来源
- **只用官方来源**：配方中的安装地址必须来自 Agent 官网或官方仓库
- **默认隔离**：默认采用"标准"隔离，Agent 看不到你的 Windows 磁盘，只能访问你用 `env share` 指定的文件夹
- **凭据不落盘**：API Key 保存在 Windows 凭据管理器中，只在启动 Agent 时以环境变量传入
- **不收集数据**：WSLAgent 本身不上传任何使用数据。引导模式启动时会访问一次 GitHub 的发布页，看有没有新版本；设置环境变量 `WSLAGENT_NO_UPDATE_CHECK=1` 可以关闭

## 常见问题

<details>
<summary><b>会影响我已经装好的 WSL 发行版吗？</b></summary>

不会。WSLAgent 只使用自己创建的、名为 `wslagent-<环境名>` 的 WSL 实例，不修改你已有的发行版。
</details>

<details>
<summary><b>我的代码放在哪里？</b></summary>

推荐放在 Linux 实例内的 `~/workspace`，性能最好。如果代码必须留在 Windows 磁盘上，可以在"标准"隔离下把指定目录共享给 Agent。
</details>

<details>
<summary><b>不需要了，怎么彻底删除？</b></summary>

只卸载某个 Agent：`wslagent uninstall <agent>`。整个环境都不要了：`wslagent env remove <环境名>`，对应的 Linux 实例会被删除，不留残余。
</details>

<details>
<summary><b>Windows 能上网，环境里装依赖却一直超时？</b></summary>

常见原因是 Windows 上的代理软件开了 TUN（虚拟网卡）模式，而 WSL 的镜像网络把这块虚拟网卡也当成了默认路由，导致环境里的连接能建立却收不到数据。最简单的解决办法是让环境直接走代理软件的本地端口：`wslagent env proxy http://127.0.0.1:<端口>`（新建环境时也可以用 `install --proxy`）。`wslagent doctor --network` 会自动查找本机的代理端口并给出建议命令。
</details>

<details>
<summary><b>公司电脑能用吗？</b></summary>

取决于公司的策略。如果组策略禁用了 WSL 或虚拟化，WSLAgent 会明确提示，不会尝试绕过。
</details>

<details>
<summary><b>怎么更新 WSLAgent？</b></summary>

运行 `wslagent self-update`，或者在引导模式的菜单里选"更新 WSLAgent"（有新版本时才出现）。已安装的 Agent 和环境不受影响。v0.2.1 及更早的版本没有这个命令，需要重新下载一次 `wslagent.exe` 替换旧文件。
</details>

## 路线图

- [x] **v0.1** 命令行版本：环境体检、Ubuntu 环境、首批 Agent 配方、安装 / 更新 / 卸载、共用与独立环境、代理与网络诊断
- [x] **v0.2** 双击即用的引导模式、自动开启 WSL、国内镜像、开始菜单与 Windows Terminal 集成、凭据管理、共享文件夹、快照与恢复、VS Code 打开
- [ ] **v0.3** 图形窗口界面（Tauri）、~~Debian / Fedora / Arch 发行版实测~~（已完成）、~~pip / dnf / pacman 镜像~~（已完成）
- [ ] **v0.4** 在线配方仓库与社区贡献流程、~~配方每日自动验证~~（已完成）
- [ ] **v1.0** 代码签名、winget / Scoop 上架、多语言界面

详细设计见 [docs/design.md](docs/design.md)，Agent 安装方式调研见 [docs/agents-research.md](docs/agents-research.md)。

## 参与贡献

最容易上手的贡献是**新增或更新 Agent 配方**：Agent 的安装方式变化很快，你的一个 PR 就能帮到所有用户。详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

[MIT](LICENSE)

本项目与上述各 Agent 的厂商没有隶属关系。各产品名称和商标归其各自所有者所有。
