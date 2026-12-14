# 更新日志

## 未发布

### 新功能

- **`wslagent test-script <id>`**：把某个 Agent 的安装计划生成一个独立的 bash 脚本，在全新的 Linux（临时 WSL 实例或容器）中以 root 运行。脚本会安装、验证、`uninstall --purge`，再检查是否卸载干净。供配方贡献者使用。
- **配方每日自动验证**：GitHub Actions 每天在 Ubuntu 24.04、Debian 12、Fedora、Arch 容器里对所有配方跑一遍上面的测试，Agent 改了安装方式能第一时间发现。
- **PyPI 镜像**：`--mirror` 现在也让 pip 和 uv（Aider 的安装器）从国内镜像下载 Python 包。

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
