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
| 引导界面 | 控制台引导模式（双击 exe 进入） | 不增加体积，和命令行共用全部代码 |
| 图形窗口（规划） | Tauri 2 + Web 前端 | 安装包小（约 10MB），复用 Rust 核心 |
| 分发 | GitHub Releases、winget、Scoop | 开源项目常用渠道 |
| 代码签名 | SignPath（开源免费） | 避免 SmartScreen 拦截 |

## 架构

```
┌──────────────────────────────────────────────┐
│  引导模式 / CLI（wslagent.exe） GUI（规划）  │
└───────────────┬──────────────────────────────┘
                │ 共用 core crate
┌───────────────▼──────────────────────────────┐
│ Core Engine                                    │
│  ├─ preflight   环境检测、setup 判断            │
│  ├─ wsl         封装 wsl.exe                    │
│  ├─ distro      发行版镜像下载与校验            │
│  ├─ recipe      配方加载（内置 / 外部）与校验   │
│  ├─ provision   安装计划、执行、代理、镜像、共享 │
│  ├─ snapshot    快照导出 / 导入                 │
│  ├─ secrets     API Key ↔ Windows 凭据管理器    │
│  ├─ integrate   开始菜单 / Windows Terminal     │
│  └─ sys         提权、RunOnce、控制台等 Win32   │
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

1. 环境不存在时：`wsl --install <发行版> --name wslagent-<环境名> --location <目录> --no-launch`。指定了 `--mirror` 时先从微软的 `DistributionInfo.json` 找到官方镜像文件和 SHA-256，从国内镜像站下载并校验后用 `wsl --install --from-file` 安装，失败再退回普通安装
2. 写入代理设置；指定了镜像时改写 apt 软件源（保留 `.wslagent-orig` 备份，取消镜像时还原）
3. 以 root 安装基础依赖：所有选中 Agent 所需系统包的并集，按发行版的包管理器（apt / dnf / zypper / pacman / apk）安装
4. 创建普通用户（免密 sudo），建好 `~/workspace`
5. 写入 `/etc/wsl.conf`（隔离等级、systemd、默认用户），`wsl --manage --set-default-user`，`wsl --terminate` 使配置生效；关闭自动挂载时删掉发行版自带的空 `/mnt/c` 等目录
6. 依次为每个 Agent：执行配方的安装步骤 → 交互式初始化（在终端里运行时）→ `verify` 验证
7. 更新环境记录（设置在执行前就保存，安装中断后重跑会沿用），刷新开始菜单和 Windows Terminal 入口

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

`wslagent setup`（引导模式也会调用）在 WSL 缺失时提权运行 `wsl --install --no-distribution`；需要重启时在 HKCU 注册 RunOnce，重启登录后自动打开引导模式继续。

### WslManager

- 一律调用 `wsl.exe`，不用已过时的 `wslapi.dll`。
- `wsl.exe` 默认输出 UTF-16LE，调用时设置 `WSL_UTF8=1`。
- 安装：`wsl --install <发行版> --name <实例名> --location <路径>`；删除：`wsl --unregister`。

### 快照

`wsl --export <实例> <文件> --format vhd` 导出整个磁盘到 `%LOCALAPPDATA%\wslagent\snapshots\<环境>\<名字>.vhdx`，旁边的 `.json` 保存当时的环境记录。恢复时 `wsl --unregister` 后 `wsl --import <实例> <位置> <文件> --vhd`，重新设置默认用户并写回记录。删除环境不会删快照。

### 共享文件夹

标准和严格隔离关闭了自动挂载，`env share` 在 `/etc/fstab` 中为单个文件夹写一行 drvfs 挂载（`metadata,uid,gid`），挂到 `~/workspace/<名字>`，每行前有 `# wslagent-share:<名字>` 标记，方便替换和删除；路径中的空格写成 `\040`，包含 shell 特殊字符的路径直接拒绝。

### RecipeEngine

- 配方格式见 [recipes/README.md](../recipes/README.md)。
- 步骤可重复执行：带 `check` 的步骤若已满足就跳过，失败后能从断点继续。
- 执行前向用户展示将要运行的全部命令，`curl | bash` 类步骤标注来源域名。
- `requires.runtime.node: ">=N"` 时，在安装 Agent 前加一步：从 nodejs.org 的 `index.tab` 找到最新的、主版本 ≥ N 的 LTS，下载对应架构的 tar.gz，按 `SHASUMS256.txt` 校验后解压到 `~/.local/share/wslagent/node`；npm 全局目录设为 `~/.local`，升级 Node 不会丢失已装的 Agent。环境里已有满足要求的 `node` 时跳过。其他运行环境暂不支持，会在规划阶段报错。
- 配方在编译时打包进 `wslagent.exe`（`crates/core/build.rs`），单个 exe 即可使用；程序目录下有 `recipes/` 文件夹或设置了 `WSLAGENT_RECIPES` 时优先使用外部配方，方便调试和自定义。
- `wslagent test-script <agent>`（`selftest` 模块）把全新默认环境的安装计划转成独立的 bash 脚本：`wsl.exe` 步骤跳过，root 步骤和用户步骤分别以 root 和测试用户（`sudo -H -u`，登录 shell、无终端、stdin 为 /dev/null，与无人值守安装一致）执行，之后 `uninstall --purge`，再检查 `verify` 已失败、`~/.profile` 的 PATH 行已删除。
- `requires.systemd: true` 时，确保 `/etc/wsl.conf` 中 `[boot] systemd=true` 并重启实例。

### 隔离等级（写入 `/etc/wsl.conf`）

| 等级 | 设置 | 效果 |
|---|---|---|
| 宽松 | 默认 | 可访问 `/mnt/c` |
| 标准（默认） | `[automount] enabled=false` | 不挂载 Windows 磁盘，只共享用户指定的工作目录 |
| 严格 | 再加 `[interop] enabled=false` | Agent 无法调用 Windows 可执行文件 |

### SecretStore

`wslagent key set` 把 API Key 存入 Windows 凭据管理器（目标名 `WSLAgent/<变量名>`，DPAPI 加密）。`wslagent run` 启动 Agent 时把它们设为 wsl.exe 的环境变量，并加入 `WSLENV`，Linux 进程只在内存里拿到，不写入任何文件。保存了 Key 之后，开始菜单和 Windows Terminal 入口改为经由 `wslagent.exe run` 启动，以便注入。

### NetConfig

- 已实现：`--proxy` 把代理写入环境的 `/etc/profile.d/wslagent-proxy.sh`（`http_proxy` 等变量），所有登录 shell（包括安装步骤和 `wslagent run`）都会加载；设置保存在环境记录里。
- `wslagent env proxy <URL|none>` 修改已有环境的代理。
- 已知问题：Windows 代理软件开 TUN 模式时，WSL 镜像网络会把 TUN 网卡当作默认路由，环境内连接能建立但收不到数据。用 `--proxy` 指向代理软件的本地端口即可绕开。
- `doctor --network` 除了在 Windows 上直连各下载地址，还会在每个环境内用 curl 实际访问（经过环境的代理设置），并扫描 127.0.0.1 上常见的代理端口、读取 `.wslconfig` 的 `networkingMode`，失败时给出具体的修复命令。
- `--mirror tuna|ustc|aliyun`：发行版镜像文件、apt 软件源、Node.js（`index.tab` 和 `SHASUMS256.txt` 与官方同结构）、npm registry 和 PyPI（写入 `/etc/profile.d/wslagent-mirror.sh` 的 `PIP_INDEX_URL`、`UV_DEFAULT_INDEX`，Aider 的 uv 安装器会用到）走国内镜像；记在环境记录里。Fedora 通过 `/etc/dnf/repos.override.d/99-wslagent.repo` 覆盖软件源（不改发行版自带的 repo 文件），Arch 改写 `/etc/pacman.d/mirrorlist`（保留备份）。
- 设置了镜像或代理时，系统镜像由 WSLAgent 自己用 curl 下载：依次尝试镜像站直连、镜像站经代理、官方地址（经代理），断线续传，按微软清单校验 SHA-256 后 `wsl --install --from-file`；都失败才退回 `wsl --install`。
- 实测镜像站直连并不总比代理快（2026-12，直连经常停住，代理稳定），所以环境内同时设置了代理和镜像时，访问镜像站也走代理，不加 `no_proxy` 例外。
- 引导模式在镜像网络模式下发现本机代理端口时建议使用代理；没有代理且系统语言是中文时建议使用镜像。

### Launcher

- Windows Terminal 配置片段写入 `%LOCALAPPDATA%\Microsoft\Windows Terminal\Fragments\WSLAgent\agents.json`，不改用户的 settings.json。
- 开始菜单 `WSLAgent` 文件夹下每个 Agent 一个快捷方式；每次安装、卸载、删除或恢复环境后整体重建。
- `wslagent code`：`code --remote wsl+<实例> ~/workspace`。

### SelfUpdate

- 最新版本号取自 `github.com/elton-coding/wslagent/releases/latest` 的跳转地址，不用 API，没有访问频率限制。预发布版本不算新版本。
- 从该版本的发布页下载 `SHA256SUMS.txt` 和 `wslagent.exe`，校验后先运行一次 `--version`，再替换。校验文件和程序来自同一处，只能发现下载损坏；防篡改要等代码签名（v1.0）。
- Windows 不允许覆盖正在运行的程序，但允许改名：当前程序改名为 `wslagent.exe.old`，新程序放到原位，旧文件在下次启动时删除。中途失败会恢复原样。

## 命令行

已实现：

```
wslagent doctor [--network] [--json]
wslagent list [--all] [--json]
wslagent show <agent>
wslagent                      # 不带参数：引导模式
wslagent setup [-y]
wslagent install [<agent>...] [--env default] [--distro Ubuntu-24.04] [--isolation standard|permissive|strict]
                 [--user NAME] [--location DIR] [--proxy URL|none] [--mirror tuna|ustc|aliyun|none]
                 [--web-download] [--reinstall] [--skip-onboard] [--dry-run] [-y]
wslagent update [<agent>...] [--env NAME]
wslagent uninstall <agent>... [--env NAME] [--purge] [-y]
wslagent run <agent> [--env NAME] [-- 参数...]
wslagent code [PATH] [--env NAME]
wslagent env list | shell [NAME] | proxy [URL|none] | share [PATH] [--name N] | unshare NAME
             | snapshot [--name N] | snapshots [--delete N] | restore NAME [-y] | remove NAME [-y]
wslagent key set NAME | list | rm NAME
wslagent shortcuts
wslagent self-update [--check] [--proxy URL] [-y]
wslagent validate
wslagent test-script <agent> [--mirror M] [-o FILE]
```

## 路线图

| 版本 | 内容 |
|---|---|
| v0.1 | 命令行；环境检测 + WSL 安装；Ubuntu；首批配方 |
| v0.2 | 引导模式；自动开启 WSL；国内镜像；开始菜单和 Windows Terminal；凭据管理器；共享文件夹；快照与恢复 |
| v0.3 | Tauri 图形窗口（Debian / Fedora / Arch 的 WSL 实测和 pip / dnf / pacman 镜像已完成） |
| v0.4 | 签名的远程配方仓库；社区贡献流程（配方每日自动验证已完成） |
| v1.0 | 代码签名；winget / Scoop 上架；多语言 |

## 风险

- 公司电脑禁用 WSL 或虚拟化：检测后明确告知，不绕过。
- GitHub 托管的 Windows 构建机不支持嵌套虚拟化，跑不了 WSL2：单元测试模拟 `wsl.exe`，端到端测试用自托管机器。
- Agent 安装方式变化快：`.github/workflows/recipes.yml` 每天在 Ubuntu 24.04、Debian 13、Fedora、Arch 容器里用 `test-script` 跑所有配方的安装、验证和卸载，配方改动推到 main 时也会跑；失败时 GitHub 会通知仓库维护者。容器不是 WSL（没有 systemd、软件源文件和密钥环的初始状态也不同），WSL 专有的部分仍需人工实测。
