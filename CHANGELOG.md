# 更新日志

## v0.2.2

从 v0.2.1 或更早的版本升级，需要最后手动下载一次 `wslagent.exe` 替换旧文件，之后就可以用 `wslagent self-update` 了。

### 新功能

- **`wslagent self-update`**：把 WSLAgent 自己更新到最新版本。安装配方随程序一起打包，更新程序也就更新了各 Agent 的安装方式。下载支持断线续传，按发布页的 SHA-256 校验，并确认新版本能在本机运行后才替换。`--check` 只检查不下载，`--proxy` 指定代理。
- **新版本提醒**：引导模式和 `doctor --network` 会提示有新版本。引导模式在后台检查，不影响启动速度；设置环境变量 `WSLAGENT_NO_UPDATE_CHECK=1` 可以关闭。

## v0.2.1

### 新功能

- **Debian、Fedora、Arch Linux 环境**：新建环境时用 `--distro Debian`、`--distro FedoraLinux-45`、`--distro archlinux` 选择，三者都在真实 WSL 中测试过安装、启动和卸载。
- **更多国内镜像**：`--mirror` 现在也覆盖 Fedora 和 Arch 的系统镜像、dnf（Fedora）和 pacman（Arch）软件源，以及 pip 和 uv（Aider 的安装器）用的 PyPI。
- **`wslagent test-script <id>`**：把某个 Agent 的安装计划生成一个独立的 bash 脚本，在全新的 Linux（临时 WSL 实例或容器）中以 root 运行。脚本会安装、验证、`uninstall --purge`，再检查是否卸载干净。供配方贡献者使用。
- **配方每日自动验证**：GitHub Actions 每天在 Ubuntu 24.04、Debian 13、Fedora、Arch 容器里对所有配方跑一遍上面的测试，Agent 改了安装方式能第一时间发现。

### 改进

- 下载系统镜像时断线会自动接着下载，不再从头开始；实在下不完，下次运行也会接着已下载的部分。
- 设置了 `--proxy` 时，系统镜像也通过代理下载；镜像站直连失败时会改走代理再试。

### 修复

- Arch Linux 环境因为没有初始化 pacman 密钥环，装不了任何软件包。
- Debian 的 WSL 镜像使用 `0000debian.sources`，`--mirror` 对它不起作用。
- 没有 systemd 用户服务时，卸载 OpenClaw 会中途失败。
- `env remove` 之后，开始菜单里会留下一个空的 `wslagent-<环境名>` 文件夹。

## v0.2.0

### 新功能

- **双击即用的引导模式**：双击 `wslagent.exe`（或不带参数运行 `wslagent`）进入引导模式。它会在需要时开启 WSL2，让你勾选 Agent、检测代理，装好后可以从菜单直接启动 Agent、更新或打开 Linux 终端。
- **`wslagent setup`**：WSL 没装时自动以管理员身份安装。需要重启时，登录后会自动回到引导模式继续。
- **国内镜像 `--mirror tuna|ustc|aliyun`**：以下内容都改从国内镜像下载：
  - Ubuntu 系统镜像，按微软官方清单校验 SHA-256
  - apt 软件源
  - Node.js 和 npm

  设置会记在环境里，`--mirror none` 恢复官方源。
- **开始菜单和 Windows Terminal**：装好的 Agent 自动出现在开始菜单的 WSLAgent 文件夹和 Windows Terminal 的下拉菜单里。`wslagent shortcuts` 可以手动刷新。
- **共享文件夹**：`wslagent env share D:\code\my-app` 把一个 Windows 文件夹挂到 `~/workspace/my-app`，标准和严格隔离下也能用。用 `env unshare` 取消。
- **快照与恢复**：
  - `env snapshot` 拍快照（会先停止环境，正在运行的 Agent 会被关闭），`env snapshots` 查看，`env restore` 恢复。
  - 删除环境后快照仍然保留。
- **API Key 管理**：`wslagent key set|list|rm` 把 Key 存进 Windows 凭据管理器。启动 Agent 时它们以环境变量传入，不写入 Linux 磁盘。
- **`wslagent code`**：用 VS Code 打开环境里的 `~/workspace`。

### 改进

- 标准和严格隔离下，会删除发行版自带的空 `/mnt/c` 等目录。
- 安装 Node.js 时跳过 alpha / rc 等预发布版本，并按完整版本号（如 24.16.0）判断已有 Node.js 是否够新。
- 所有 Agent 配方都有了卸载命令（`uninstall`，加 `--purge` 同时删除配置），并在全新环境中实测过；修复 Kimi Code 安装后验证失败、OpenCode 在 Linux 终端里找不到命令、OpenClaw 在国内网络下装不上 Node.js 的问题。
- 双击运行时，程序结束前会等待按回车，窗口不会一闪而过。
- 往已有环境添加 Agent 时不再重启环境（只在 /etc/wsl.conf 有变化时重启），正在运行的 Agent 不受影响；依赖已装齐时跳过软件包安装。
- 没有人在终端前（如脚本调用）时，安装步骤不再因安装脚本的提问而卡住。

## v0.1.0

第一个命令行版本，包含以下功能：

- 环境体检
- Ubuntu 环境
- 首批 Agent 配方
- 安装、更新、卸载
- 共用和独立环境
- 代理设置和网络诊断
