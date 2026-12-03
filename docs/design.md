# WSLAgent 设计方案

## 定位

一个开源的 Windows 应用：自动检查并开启 WSL2，安装用户选择的 Linux 发行版，再在其中装好、配置好并启动用户选择的 Agent。

三个核心价值：

1. **零门槛**：用户不需要了解 WSL、BIOS 虚拟化、包管理器或 Node 版本。
2. **隔离**：每个 Agent 默认装在独立的 WSL 实例里，可以关闭对 Windows 磁盘和 Windows 程序的访问，并随时快照、回滚。
3. **可扩展**：Agent 的安装方式写在 [recipes/](../recipes/) 下的 YAML 配方里，新增 Agent 不用改代码。

## 技术选型

| 层 | 选择 | 理由 |
|---|---|---|
| 虚拟化后端 | WSL2 | 微软官方方案，Win10 2004 以上和 Win11 都支持，家庭版可用，比完整虚拟机轻量 |
| 核心引擎 + 命令行 | Rust | 单文件、无运行时依赖；调用 Windows API 方便 |
| 图形界面 | Tauri 2 + Web 前端 | 安装包小（约 10MB），复用 Rust 核心 |
| 分发 | GitHub Releases、winget、Scoop | 开源项目常用渠道 |
| 代码签名 | SignPath（开源免费） | 避免 SmartScreen 拦截 |

## 架构

```
┌──────────────────────────────────────────────┐
│  GUI (Tauri)          CLI (wslagent.exe)      │
└───────────────┬──────────────────────────────┘
                │ 共用 core crate
┌───────────────▼──────────────────────────────┐
│ Core Engine                                    │
│  ├─ Preflight      环境检测与修复               │
│  ├─ WslManager     封装 wsl.exe                │
│  ├─ DistroCatalog  发行版目录 + rootfs 下载校验 │
│  ├─ RecipeEngine   Agent 配方解析/执行/回滚     │
│  ├─ SecretStore    API Key → Windows 凭据管理器 │
│  ├─ NetConfig      代理 / 镜像源 / .wslconfig   │
│  ├─ Launcher       终端配置文件 / 快捷方式 / VS Code │
│  └─ StateMachine   跨重启的安装状态持久化       │
└───────────────┬──────────────────────────────┘
                │ wsl.exe -d <实例> -u <用户> -- bash -lc "..."
┌───────────────▼──────────────────────────────┐
│ WSL2 实例：wslagent-<agent>                    │
│  /etc/wsl.conf（隔离策略、systemd）  Agent      │
└──────────────────────────────────────────────┘
```

## 模块要点

### Preflight

| 检查项 | 方法 | 不满足时 |
|---|---|---|
| 系统版本 | `RtlGetVersion`，build ≥ 19041 | 提示升级 |
| CPU 虚拟化 | WMI `Win32_Processor.VirtualizationFirmwareEnabled` | 给出进 BIOS 开启的图文指引 |
| 运行在虚拟机里 | 检测虚拟机管理程序 | 提示宿主机开启嵌套虚拟化 |
| Windows 功能 | `VirtualMachinePlatform`、`Microsoft-Windows-Subsystem-Linux` | 提权执行 `wsl --install --no-distribution` |
| WSL 版本 | `wsl --version` | `wsl --update` |
| 磁盘空间 | 目标盘剩余空间 | 允许用户选择安装位置 |
| 组策略 | 企业是否禁用 WSL | 明确告知，不尝试绕过 |

需要重启时，把状态写入 `%ProgramData%\wslagent\state.json` 并注册 RunOnce，重启后自动续装。

### WslManager

- 一律调用 `wsl.exe`，不用已过时的 `wslapi.dll`。
- `wsl.exe` 默认输出 UTF-16LE，调用时设置 `WSL_UTF8=1`。
- 安装：`wsl --install -d <发行版> --name <实例名> --location <路径>`；备份恢复：`wsl --export` / `wsl --import`；删除：`wsl --unregister`。

### DistroCatalog

- 主数据源：微软官方 `DistributionInfo.json`（`wsl --list --online` 读取的清单）。
- 扩展源：`catalog/distros.yaml` 收录 Arch、Fedora、Alpine 等官方 rootfs 的地址和 SHA256，用 `wsl --import` 导入。
- 每个条目标明包管理器类型，供配方引擎选择 `requires.packages` 中对应的列表。

### RecipeEngine

- 配方格式见 [recipes/README.md](../recipes/README.md)。
- 步骤可重复执行：带 `check` 的步骤若已满足就跳过，失败后能从断点继续。
- 执行前向用户展示将要运行的全部命令，`curl | bash` 类步骤标注来源域名。
- 需要 Node 的备用安装方式，由引擎用 fnm 安装满足版本要求的 Node。
- `requires.systemd: true` 时，确保 `/etc/wsl.conf` 中 `[boot] systemd=true` 并重启实例。

### 隔离等级（写入 `/etc/wsl.conf`）

| 等级 | 设置 | 效果 |
|---|---|---|
| 宽松 | 默认 | 可访问 `/mnt/c` |
| 标准（默认） | `[automount] enabled=false` | 不挂载 Windows 磁盘，只共享用户指定的工作目录 |
| 严格 | 再加 `[interop] enabled=false` | Agent 无法调用 Windows 可执行文件 |

### SecretStore

API Key 存入 Windows 凭据管理器（DPAPI 加密），启动 Agent 时以环境变量注入，不写入 Linux 文件系统。

### NetConfig

- 生成 `.wslconfig`，可选 `networkingMode=mirrored`、`autoProxy=true`。
- 一键切换 apt / dnf / pacman / npm / pip 国内镜像。
- 连通性诊断：逐个检测 GitHub、npm 和各 Agent 安装域名。

### Launcher

- 生成 Windows Terminal 配置片段（fragments，不改用户 settings.json）。
- 桌面 / 开始菜单快捷方式：`wsl -d <实例> --cd ~ -- <launch>`。
- 可选"用 VS Code 打开"：`code --remote wsl+<实例>`。

## 命令行（规划）

```
wslagent doctor
wslagent list
wslagent install <agent> [--distro ubuntu-24.04] [--isolation standard] [--mirror tuna]
wslagent run <agent>
wslagent update <agent>
wslagent snapshot <agent>
wslagent remove <agent>
```

## 路线图

| 版本 | 内容 |
|---|---|
| v0.1 | 命令行；环境检测 + WSL 安装；Ubuntu；首批配方 |
| v0.2 | Tauri 图形向导；镜像和代理；Windows Terminal 集成；凭据管理器 |
| v0.3 | 多发行版；隔离等级；快照与恢复 |
| v0.4 | 签名的远程配方仓库；社区贡献流程；更新和卸载 |
| v1.0 | 代码签名；winget / Scoop 上架；多语言 |

## 风险

- 公司电脑禁用 WSL 或虚拟化：检测后明确告知，不绕过。
- GitHub 托管的 Windows 构建机不支持嵌套虚拟化，跑不了 WSL2：单元测试模拟 `wsl.exe`，端到端测试用自托管机器。
- Agent 安装方式变化快：CI 每晚在真实环境里跑所有配方的 `install` + `verify`，失败自动开 issue。
