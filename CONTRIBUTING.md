# 参与贡献

感谢你关注时简 Chronote。这是一个 Windows 桌面、本地优先的单人任务与笔记应用；在提交改动前，请先阅读 [AGENTS.md](AGENTS.md) 与相关设计文档。

## 开发环境

- Windows 10 / 11 x64，WebView2 Runtime
- Rust **1.98.1**（见 `rust-toolchain.toml`；rig-harness 0.47.1 要求 ≥ 1.97.1，MSVC 目标）与 Cargo
- Node.js 24.x 与 npm（**不使用 pnpm**）

```bash
npm --prefix ui ci
npm --prefix ui run build
cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2
```

> **资源约定**：所有会编译的 Cargo 命令请显式加 `--jobs 2`，且不要同时运行两个 Cargo 构建（开发机曾因高并发编译整机卡死）。

## 提交前必须通过

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --jobs 2 -- -D warnings
cargo test --workspace --jobs 2
bash scripts/structure-guards.sh
npm --prefix ui run check      # tsc --noEmit + eslint + node --test
npm --prefix ui run build
```

## 红线

1. 全仓不写 `unsafe`；非测试 Rust 代码不使用 `unwrap` / `expect`（用 `?` 与结构化错误）。
2. `chronote-core` / `chronote-storage` / `chronote-markdown` 是纯逻辑 / 存储层，不依赖 Tauri；`chronote-agent` 是独立 rig-harness 助手进程，不依赖 Tauri、不直接访问 SQLite，工具经本机回环交回应用壳。Rig / Bevy 版本只在根 `Cargo.toml` 精确锁版。
3. `ui/src` 不直接读写数据库或文件系统，不发网络请求，不出现 `fetch(`、`XMLHttpRequest` 或 URL 字面量；网络调用只能放在 Rust 后端并在用户明确配置后发生。Rust 侧的外联 HTTP（更新、模型）必须跟随系统代理：根 `Cargo.toml` 的 reqwest 保持启用 `system-proxy`，访问 `127.0.0.1` 的回环客户端显式 `.no_proxy()`（`scripts/structure-guards.sh` 第 7 条）。
4. 依赖版本只在根 `Cargo.toml` 的 `[workspace.dependencies]` 声明一次；成员 crate 只写 `{ workspace = true }`。
5. `src-tauri/capabilities/` 权限逐项列出，不使用默认集合、通配或 `:deny-`。
6. 数据不变量（`status = 'done'` 当且仅当 `completed_at` 非空；同一对任务 / 笔记至多一条关联；回收站只改 `deleted_at`；UTC RFC 3339 毫秒精度 `Z` 结尾）不得破坏。
7. 不自动创建示例数据；不在保存成功前显示“已保存”；不显示虚假的成功。
8. 不直接修改 `docs/product-design-v0.1.md`；`docs/reports/` 只追加，不改写历史结论，未验的项写「未验」。
9. 不要在测试、Issue、截图、日志或提交里放入真实个人任务 / 笔记、API Key、Token 或本机用户名路径。测试一律使用临时目录或内存库，不触碰真实数据目录 `%LOCALAPPDATA%\com.chronote.app`。

## 代码风格

- Rust：`cargo fmt`，遵循周围模块的命名与注释密度；领域规则放在 `chronote-core`，SQL 与事务在 `chronote-storage`，IPC 命令只做校验与编排。
- 前端：React 19 + TypeScript，eslint + tsc 严格检查；界面取值以 `docs/ui-design-v0.3.md` 为准，不引入路由库、状态库或不必要的依赖。
- 提交说明使用简短祈使句并带范围（例如 `feat(agent): ...`、`fix(notes): ...`）。新增功能请同时补测试与验收记录。

## 隐私与安全

请阅读 [SECURITY.md](SECURITY.md)。不要为演示或复现附上真实备份文件、数据库或对话记录；如需样例请手工构造最小脱敏数据。
