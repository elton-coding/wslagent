# 参与贡献

感谢你愿意帮助 WSLAgent！

## 新增或更新 Agent 配方

Agent 的安装方式变化很快，配方是最需要社区维护的部分。

1. Fork 本仓库，在 `recipes/` 下新增或修改 `<agent-id>.yaml`，字段说明见 [recipes/README.md](recipes/README.md)。
2. 安装命令**必须来自 Agent 官网或官方仓库**，在 PR 描述中附上对应链接。
3. 在全新的 WSL 实例里验证：

   ```powershell
   wsl --install -d Ubuntu-24.04 --name recipe-test
   wsl -d recipe-test
   ```

   在实例中依次执行配方的 `install.steps` 和 `verify`，确认成功后删除测试实例：

   ```powershell
   wsl --unregister recipe-test
   ```

4. 更新 `verified_at` 为验证当天的日期。
5. 不确定的内容用 `# TODO:` 注释说明，不要猜。

## 代码贡献

核心引擎（Rust）和图形界面（Tauri）正在搭建中，设计见 [docs/design.md](docs/design.md)。开工前请先开一个 issue 讨论，避免重复劳动。

## 提交规范

- 一个 PR 只做一件事。
- 提交信息用简短的祈使句，例如 `recipes: update codex install script`。
- 文本文件统一使用 LF 换行（`.gitattributes` 已配置）。
