# 参与贡献

感谢你愿意帮助 WSLAgent！

## 新增或更新 Agent 配方

Agent 的安装方式变化很快，配方是最需要社区维护的部分。

1. Fork 本仓库，在 `recipes/` 下新增或修改 `<agent-id>.yaml`，字段说明见 [recipes/README.md](recipes/README.md)。
2. 安装命令**必须来自 Agent 官网或官方仓库**，在 PR 描述中附上对应链接。
3. 在全新的 WSL 实例里验证。`wslagent test-script` 会把 WSLAgent 的安装计划生成一个 bash 脚本：安装、`verify`、`uninstall --purge`，最后检查是否卸载干净（包括 `~/.profile` 里的 PATH 行）：

   ```powershell
   wsl --install -d Ubuntu-24.04 --name recipe-test --no-launch
   cargo run -p wslagent -- test-script <agent-id> --recipes recipes -o recipe-test.sh
   wsl -d recipe-test -u root bash recipe-test.sh
   wsl --unregister recipe-test
   ```

   脚本最后一行是 `✔ <agent-id> 安装、验证、卸载全部通过` 就说明配方可用。也可以在 Docker 容器里跑：`docker run --rm -v ${PWD}:/t ubuntu:24.04 bash /t/recipe-test.sh`。
   合并后，GitHub Actions 的 Recipes 工作流每天在 Ubuntu、Debian、Fedora、Arch 容器里对所有配方跑一遍这个脚本。

4. 更新 `verified_at` 为验证当天的日期。
5. 不确定的内容用 `# TODO:` 注释说明，不要猜。注意：YAML 里以 `TODO:` 开头的字符串要加引号，否则会被解析成键值对。
6. 运行 `cargo run -p wslagent -- validate --recipes recipes` 校验格式（CI 也会执行）。
7. 配方会在编译时打包进 `wslagent.exe`。想用改过的配方实际安装，可以直接 `cargo run -p wslagent -- install <agent>`（会重新打包），或者用 `--recipes recipes` 指定目录。

## 代码贡献

设计见 [docs/design.md](docs/design.md)。较大的改动请先开 issue 讨论，避免重复劳动。

代码结构：

| 目录 | 内容 |
|---|---|
| `crates/core` | 核心引擎：配方加载与校验（`recipe`，`build.rs` 把 `recipes/` 打包进程序）、`wsl.exe` 封装（`wsl`）、环境体检（`preflight`）、环境创建与 Agent 安装（`provision`）、配方测试脚本（`selftest`） |
| `crates/cli` | 命令行 `wslagent`；`manage.rs` 是 install / update / uninstall / run / env 命令 |

本地开发需要 Rust stable 和 Visual Studio 生成工具（MSVC）。提交前请确保以下命令都通过：

```powershell
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 发布

1. 修改根目录 `Cargo.toml` 里的 `version`，在 `CHANGELOG.md` 写好 `## v<版本号>` 一节（发布说明取自这里），提交。
2. 打标签并推送：`git tag v0.2.0`、`git push origin v0.2.0`。
3. [release.yml](.github/workflows/release.yml) 会构建 `wslagent.exe`，连同 zip 包和 SHA256SUMS 发布到 GitHub Releases。标签必须与版本号一致。

## 提交规范

- 一个 PR 只做一件事。
- 提交信息用简短的祈使句，例如 `recipes: update codex install script`。
- 文本文件统一使用 LF 换行（`.gitattributes` 已配置）。
