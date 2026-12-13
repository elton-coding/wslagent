<div align="center">

# WSLAgent

**Linux AI agents on Windows, in one click**

WSLAgent sets up a WSL2 Linux environment for you, then installs and configures mainstream agents such as Claude Code, Codex, Antigravity, Copilot, OpenCode, Qwen Code, Kimi Code and OpenClaw, ready to launch.

![platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![backend](https://img.shields.io/badge/backend-WSL2-E95420)
![license](https://img.shields.io/badge/license-MIT-green)
![release](https://img.shields.io/github/v/release/elton-coding/wslagent)
![status](https://img.shields.io/badge/status-in%20development-orange)

[简体中文](README.md) | English

</div>

> [!NOTE]
> The v0.1 CLI is out; the GUI and more land according to the [roadmap](#roadmap). Star the repo to follow along, or [contribute an agent recipe](recipes/README.md).

## Why run the Linux version of an agent?

| | Native Windows | Linux via WSLAgent |
|---|---|---|
| **Shell commands** | Agents mostly emit bash; PowerShell quoting, backslash paths and CRLF line endings get in the way | Native bash with `grep`, `sed`, `find`, `make` out of the box |
| **Extra dependencies** | Some agents need Git for Windows / Git Bash | None |
| **Sandboxing** | Limited | Agents such as Claude Code and Codex can use Linux kernel sandboxing to restrict file and network access |
| **Parity with production** | Windows locally, Linux on servers, Docker and CI | One environment from dev to deploy |
| **File performance** | Many-small-file operations (`git status`, `npm install`) are slow | Usually much faster on the Linux filesystem |
| **Background services** | DIY | Managed by systemd (e.g. the OpenClaw Gateway) |
| **When things go wrong** | The agent changed your actual system | The agent lives in its own Linux instance: roll back a snapshot or rebuild; Windows is untouched |

## Features

- 🩺 **Preflight and auto-fix**: OS version, CPU virtualization, WSL features and disk space; resumes automatically after a required reboot
- 🐧 **Pick your distro**: Ubuntu, Debian, Fedora, Arch, openSUSE and more
- 🤖 **One-click agents**: install commands come from each agent's official docs and are shown to you before they run
- ✅ **Pick any set of agents** and install them in one go
- 🧱 **Shared or separate environments**: by default all agents share one Linux environment and `~/workspace`; put any agent in its own environment when you want isolation. Your existing WSL distros stay untouched
- 🔒 **Three isolation levels**: optionally block access to Windows drives and Windows executables
- 📸 **Snapshots and rollback**
- 🔑 **Secrets in Windows Credential Manager**, injected at launch, never written to Linux in plain text
- 🌏 **Mirrors and proxy support** for restricted networks, plus connectivity diagnostics
- 🚀 **Windows Terminal profiles, desktop shortcuts and VS Code integration**
- ⌨️ **GUI and CLI**

## Supported agents

Claude Code (Anthropic), Codex CLI (OpenAI), Antigravity CLI (Google), GitHub Copilot CLI, OpenCode, Qwen Code (Alibaba), Kimi Code (Moonshot AI), OpenClaw, Aider, goose (Linux Foundation AAIF), Grok Build CLI (xAI, formerly Cursor CLI, beta).

Each agent is just a YAML file in [`recipes/`](recipes/). Missing one? [Send a recipe](CONTRIBUTING.md).

Each agent still needs its own account, subscription or API key; WSLAgent only installs and configures it.

## Quick start

The CLI checks your machine, installs, launches, updates and manages agents. It is a single `wslagent.exe` (about 2 MB) with the agent recipes built in; nothing else to install.

### Download

**Option 1: one PowerShell command** (recommended). Downloads to `%LOCALAPPDATA%\Programs\wslagent` and adds it to your user PATH:

```powershell
$dir = "$env:LOCALAPPDATA\Programs\wslagent"; New-Item -ItemType Directory -Force $dir | Out-Null; Invoke-WebRequest https://github.com/elton-coding/wslagent/releases/latest/download/wslagent.exe -OutFile "$dir\wslagent.exe"; $p = [Environment]::GetEnvironmentVariable('Path', 'User'); if (";$p;" -notlike "*;$dir;*") { [Environment]::SetEnvironmentVariable('Path', "$p;$dir", 'User') }
```

Open a **new terminal** afterwards so the PATH change applies.

**Option 2: manual download.** Get `wslagent.exe` from [Releases](../../releases/latest), put it in any folder and run it as `.\wslagent.exe` from there. `SHA256SUMS.txt` on the same page lets you verify it (`Get-FileHash wslagent.exe`).

> [!NOTE]
> The exe is not code-signed yet (planned for v1.0). When downloaded with a browser, Windows SmartScreen may say "Windows protected your PC" on first run: click **More info → Run anyway**. The source is fully open, and you can build it yourself (below).

### Usage

```powershell
wslagent doctor                          # preflight checks (--network also probes download hosts from Windows and inside each environment)
wslagent list                            # available agents and where they are installed
wslagent install                         # pick agents from a numbered list (e.g. 1,3,5)
wslagent install claude-code codex       # or name them directly
wslagent run claude-code                 # start an agent in ~/workspace
wslagent update                          # update every agent in the environment (or name them: update codex)
wslagent env shell                       # open a Linux shell
wslagent install openclaw --env assistant --isolation strict   # separate, strictly isolated environment
wslagent env list                        # environments and their agents
wslagent uninstall codex                 # remove an agent (--purge also removes its config)
wslagent env remove assistant            # delete a whole environment
```

Behind a proxy? `--proxy http://127.0.0.1:10808` makes package managers, installers and the agents themselves use it; the setting is remembered per environment (`--proxy none` clears it). `wslagent env proxy <URL|none>` changes it for an existing environment. With WSL's mirrored networking, `127.0.0.1` inside the environment is the Windows host. Not sure? `wslagent doctor --network` tests access from inside each environment, looks for common local proxy ports (Clash 7890, v2rayN 10808, …) and prints the command to fix it.

Agents that need Node.js (such as the npm-installed Gemini CLI) get the official Node.js LTS from nodejs.org, checksum-verified, installed into the environment automatically.

Every install shows the full list of steps and commands first; `--dry-run` only shows them. Re-running an interrupted install skips what is already done.

### Build from source

Requires [Rust](https://rustup.rs) and the Visual Studio Build Tools (MSVC):

```powershell
git clone https://github.com/elton-coding/wslagent.git
cd wslagent
cargo build --release      # target\release\wslagent.exe
```

A GUI and `winget install WSLAgent` are planned.

## Requirements

- Windows 10 2004 (build 19041) or later, or Windows 11 (Home edition works)
- CPU virtualization enabled in firmware (Intel VT-x / AMD-V)
- 8 GB RAM or more recommended; 5 GB+ free disk per agent environment

## Roadmap

- [x] **v0.1** CLI: preflight, Ubuntu environments, first agent recipes, install / update / uninstall, shared and separate environments, proxy and network diagnostics
- [ ] **v0.2** GUI wizard, automatic WSL setup, package mirrors, Windows Terminal integration, credential storage
- [ ] **v0.3** More distros, isolation levels, snapshots
- [ ] **v0.4** Online recipe registry, community contributions, complete uninstall support
- [ ] **v1.0** Code signing, winget / Scoop, localization

See [docs/design.md](docs/design.md) for the design (Chinese).

## License

[MIT](LICENSE). WSLAgent is not affiliated with any of the agent vendors listed above; all product names and trademarks belong to their respective owners.
