# WSLAgent 设计方案

## 定位

一个开源的 Windows 应用：自动检查并开启 WSL2，搭建 Linux 环境，再在其中装好、配置好并启动用户选择的一个或多个 Agent。

三个核心价值：

1. **零门槛**：用户不需要了解 WSL、BIOS 虚拟化、包管理器或 Node 版本。
2. **隔离**：Agent 运行在 WSLAgent 自己管理的 WSL 实例（环境）里，可以关闭对 Windows 磁盘和 Windows 程序的访问，并随时快照、回滚。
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
│ 环境 = WSL2 实例：wslagent-<环境名>            │
│  /etc/wsl.conf（隔离策略、systemd）             │
│  Agent A、Agent B ……  共用 ~/workspace          │
└──────────────────────────────────────────────┘
```

## 环境模型

- **环境**是 WSLAgent 创建和管理的一个 WSL 实例，命名为 `wslagent-<环境名>`。隔离等级、Linux 用户、发行版都是环境级别的设置。
- 用户可以一次选择多个 Agent。默认全部装进 `default` 环境，共用 `~/workspace`，方便在同一份代码上换着用不同 Agent。
- 想隔离的 Agent（例如常驻后台的 OpenClaw，或不太信任的实验性 Agent）用 `--env <名字>` 放进单独的环境，并可设置更严格的隔离等级。
- 环境的记录保存在 `%LOCALAPPDATA%\wslagent\state\envs\<环境名>.json`（发行版、用户、隔离等级、位置、已装 Agent）。往已有环境里加 Agent 时沿用原有设置，除非显式指定。

### 安装流程

1. 环境不存在时：`wsl --install <发行版> --name wslagent-<环境名> --location <目录> --no-launch`
2. 以 root 安装基础依赖：所有选中 Agent 所需系统包的并集，按发行版的包管理器（apt / dnf / zypper / pacman / apk）安装
3. 创建普通用户（免密 sudo），建好 `~/workspace`
4. 写入 `/etc/wsl.conf`（隔离等级、systemd、默认用户），`wsl --manage --set-default-user`，`wsl --terminate` 使配置生效
5. 依次为每个 Agent：执行配方的安装步骤 → 交互式初始化（在终端里运行时）→ `verify` 验证
6. 成功后更新环境记录

脚本以 base64 编码后通过 `bash -lc 'source <(printf %s … | base64 -d)'` 传入实例，避免 Windows 命令行、wsl.exe、bash 三层转义互相干扰，同时保留终端作为标准输入，交互式步骤可以正常使用。

重复运行同一条安装命令是安全的：已存在的环境不会重建，已通过 `verify` 的 Agent 会跳过安装步骤。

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
- `requires.runtime.node: ">=N"` 时，在安装 Agent 前加一步：从 nodejs.org 的 `index.tab` 找到最新的、主版本 ≥ N 的 LTS，下载对应架构的 tar.gz，按 `SHASUMS256.txt` 校验后解压到 `~/.local/share/wslagent/node`；npm 全局目录设为 `~/.local`，升级 Node 不会丢失已装的 Agent。环境里已有满足要求的 `node` 时跳过。其他运行环境暂不支持，会在规划阶段报错。
- 配方在编译时打包进 `wslagent.exe`（`crates/core/build.rs`），单个 exe 即可使用；程序目录下有 `recipes/` 文件夹或设置了 `WSLAGENT_RECIPES` 时优先使用外部配方，方便调试和自定义。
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

- 已实现：`--proxy` 把代理写入环境的 `/etc/profile.d/wslagent-proxy.sh`（`http_proxy` 等变量），所有登录 shell（包括安装步骤和 `wslagent run`）都会加载；设置保存在环境记录里。
- `wslagent env proxy <URL|none>` 修改已有环境的代理。
- 已知问题：Windows 代理软件开 TUN 模式时，WSL 镜像网络会把 TUN 网卡当作默认路由，环境内连接能建立但收不到数据。用 `--proxy` 指向代理软件的本地端口即可绕开。
- `doctor --network` 除了在 Windows 上直连各下载地址，还会在每个环境内用 curl 实际访问（经过环境的代理设置），并扫描 127.0.0.1 上常见的代理端口、读取 `.wslconfig` 的 `networkingMode`，失败时给出具体的修复命令。
- 生成 `.wslconfig`，可选 `networkingMode=mirrored`、`autoProxy=true`。
- 一键切换 apt / dnf / pacman / npm / pip 国内镜像。
- 连通性诊断：逐个检测 GitHub、npm 和各 Agent 安装域名。

### Launcher

- 生成 Windows Terminal 配置片段（fragments，不改用户 settings.json）。
- 桌面 / 开始菜单快捷方式：`wsl -d <实例> --cd ~ -- <launch>`。
- 可选"用 VS Code 打开"：`code --remote wsl+<实例>`。

## 命令行

已实现：

```
wslagent doctor [--network] [--json]
wslagent list [--all] [--json]
wslagent show <agent>
wslagent install [<agent>...] [--env default] [--distro Ubuntu-24.04] [--isolation standard|permissive|strict]
                 [--user NAME] [--location DIR] [--proxy URL|none] [--web-download] [--reinstall] [--skip-onboard]
                 [--dry-run] [-y]
wslagent update [<agent>...] [--env NAME]
wslagent uninstall <agent>... [--env NAME] [--purge] [-y]
wslagent run <agent> [--env NAME] [-- 参数...]
wslagent env list | shell [NAME] | proxy [URL|none] [--env NAME] | remove NAME [-y]
wslagent validate
```

规划中：

```
wslagent env snapshot NAME / env restore NAME
wslagent install ... --mirror tuna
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
