<div align="center">

# WSLAgent

**Linux AI agents on Windows, in one click**

WSLAgent sets up a WSL2 Linux environment for you, then installs and configures mainstream agents such as Claude Code, Codex, Antigravity, Copilot, OpenCode, Qwen Code, Kimi Code and OpenClaw, ready to launch.

![platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![backend](https://img.shields.io/badge/backend-WSL2-E95420)
![license](https://img.shields.io/badge/license-MIT-green)
![status](https://img.shields.io/badge/status-in%20development-orange)

[简体中文](README.md) | English

</div>

> [!NOTE]
> WSLAgent is in early development; features land according to the [roadmap](#roadmap). Star the repo to follow along, or [contribute an agent recipe](recipes/README.md).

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
- 🧱 **One isolated instance per agent**: your existing WSL distros stay untouched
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

## Quick start (planned)

```powershell
winget install WSLAgent
wslagent doctor
wslagent install claude-code
wslagent run claude-code
```

## Requirements

- Windows 10 2004 (build 19041) or later, or Windows 11 (Home edition works)
- CPU virtualization enabled in firmware (Intel VT-x / AMD-V)
- 8 GB RAM or more recommended; 5 GB+ free disk per agent environment

## Roadmap

- [ ] **v0.1** CLI: preflight, WSL install, Ubuntu, first agent recipes
- [ ] **v0.2** GUI wizard, mirrors and proxy, Windows Terminal integration, credential storage
- [ ] **v0.3** More distros, isolation levels, snapshots
- [ ] **v0.4** Online recipe registry, community contributions, unified update/uninstall
- [ ] **v1.0** Code signing, winget / Scoop, localization

See [docs/design.md](docs/design.md) for the design (Chinese).

## License

[MIT](LICENSE). WSLAgent is not affiliated with any of the agent vendors listed above; all product names and trademarks belong to their respective owners.
