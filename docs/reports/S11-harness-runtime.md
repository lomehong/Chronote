# S11 rig-harness 助手运行时 · 验收记录

- 日期：2026-12-20
- 范围：所有者希望引入 harness 框架增强内置 Agent，并指定参考 `atoll` 项目使用的 `rig-harness`；本轮将内置助手从 `src-tauri/src/agent.rs` 的手写 8 轮循环迁移为独立的 `rig-harness` headless 进程（`chronote-agent.exe`），保持现有 UI、22 个共享工具、高风险确认卡片与安全边界。
- 结论：**rig-harness 0.47.1 独立进程落地并真机走查通过（21 / 21 断言）；Anthropic mock 流式工具调用通过；全 workspace 130 项 Rust 测试、60 项前端单测、结构守卫 / clippy / fmt 通过。**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| 助手运行时（新 crate） | `crates/chronote-agent/`（`main.rs`、`config.rs`、`runtime.rs`、`remote_tools.rs`、`bridge.rs`、`prompt.rs`） | 独立 bin `chronote-agent.exe`，不依赖 Tauri、不直接访问 SQLite。`HeadlessPlugins + RigHarnessPlugins`、`rig-ecs` 内核（根助手 `chronote-assistant`、回合 / 工具调用 / 重试 / 会话恢复）、`rig-basics` 的 `CompactionPlugin` 与 `EffectLogPlugin`、`rig-memory::DirStore`（`<dataDir>/agent/sessions/`）；`RigHome` 指向 `<dataDir>/agent/rig`；启动时绑定 `127.0.0.1` 随机端口并打印握手 JSON，`POST /say` 返回本回合展示条目，`GET /health` 探活 |
| 模型连接 | `crates/chronote-agent/src/config.rs` | OpenAI 兼容固定走 Chat Completions（自定义 `Provide` 闭包：`OpenAIConfig::with_route(Route::Chat)` + 用户 Base URL，不默认切 Responses API）；Anthropic 用 `ConnectOptions`，自定义模型补 `max_output_tokens = 4096`（rig-core 要求 Anthropic 请求必须带 `max_tokens`）；自定义模型插入 `ModelSpec::with_tools(true)` |
| 动态远端工具 | `crates/chronote-agent/src/remote_tools.rs`、`src-tauri/src/agent_process.rs` | 助手进程启动时 `GET /tools` 拉取应用壳 `tool_defs()`（22 个工具 + `input_schema` + `read_only`），逐个用 `DynamicTool` + `WorldToolsExt::spawn_tool` 注册；每次调用经 `rig_harness::prelude::blocking` 回环 `POST /tool` 交回应用壳 `tools::execute_tool(..., "assistant")`，复用同一套校验、SQLite 事务、快照刷新与高风险确认卡片 |
| 流式与展示 | `crates/chronote-agent/src/runtime.rs`、`bridge.rs`、`ui/src/agent/AgentPage.tsx` | `Update.after(AgentLoop)` 读取 `StreamDelta::Text` 发 `delta` 事件；`ToolRequest` 新增发「调用工具：<名>」活动；`PostUpdate` 收集工具 `Outcome` 摘要并扫描会话新增 assistant 文字；`Added<Settled> + TurnOutcome` 收尾回传 `{role,text,tool_name?}` 条目。事件经助手 `POST /event` → 应用壳网关 → Tauri `agent-activity` / `agent-stream`；助手页累计临时流式气泡 `[data-role="assistant-stream"]`，调用工具 / 回合结束时清空 |
| 应用壳托管与网关 | `src-tauri/src/agent_process.rs`、`agent.rs`、`state.rs`、`lib.rs`、`tools.rs` | `tiny_http` 本机工具网关（`GET /tools`、`POST /tool`、`POST /event`、`GET /health`；随机端口 + 64 位 hex Bearer Token）；按需 spawn `chronote-agent.exe`（20 秒握手超时、Windows `CREATE_NO_WINDOW`、stdout 排空到 `agent.log`、父进程退出时 stdin 关闭触发助手自退）；`agent_send_message` 委托助手进程并把用户消息与返回条目写入 `meta.agent_session`；配置变化停进程（提供方 / Base URL / 模型变化同时清 `agent/` 与会话）；`agent_clear_session` 停进程并清 `agent/`；`agent_test_connection` 保持最小直连探针；新增 `tools::is_read_only` |
| 依赖与工具链 | 根 `Cargo.toml`、`crates/chronote-agent/Cargo.toml`、`rust-toolchain.toml`、`Cargo.lock` | 精确锁版（与 `atoll` 一致）：`rig-ecs` / `rig-harness` / `rig-basics` / `rig-memory` / `rig-core` = `=0.47.1`、`bevy_app` / `bevy_ecs` = `=0.20.1`；`rig-basics` 关闭默认 `tui` feature；新增 `tiny_http = "0.12"`；Rust 工具链 1.93.0 → **1.98.1**（`rig-harness 0.47.1` 要求 ≥ 1.97.1）；顺手修复 1.98 clippy 对 `src-tauri/src/mcp.rs` 的 `question_mark` 提示 |
| 打包与流水线 | `src-tauri/build.rs`、`src-tauri/tauri.bundle.conf.json`、`.gitignore`、`.github/workflows/ci.yml`、`.github/workflows/release.yml` | `build.rs` 尝试从 target 的 release/debug 补 `src-tauri/binaries/chronote-agent.exe`（缺文件仅 warning，不阻断普通编译）；`tauri.bundle.conf.json` 将 sidecar 打到安装目录根；CI / Release Rust 工具链改为 1.98.1；CI 构建先构建 `chronote-agent` 再构建应用壳；Release 构建前 `cargo build --release -p chronote-agent --jobs 2` 并拷贝 sidecar，`tauri build` 加 `--config src-tauri/tauri.bundle.conf.json` |
| 文档 | `docs/agent-integration.md`、`docs/technical-design-v0.1.md` §18、`docs/ui-design-v0.3.md` S11 节、`README.md`、`AGENTS.md`、`CONTRIBUTING.md`、`SECURITY.md`、`THIRD_PARTY_NOTICES.md`、`docs/release-update.md` | 架构、协议、会话位置、构建 / 发布步骤、安全边界与许可证同步；产品设计文档未修改 |

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **130 通过 / 0 失败 / 1 忽略**：`chronote`（src-tauri）8；`chronote-agent` 8（config 4、prompt 1、remote_tools 1、runtime 2）；chronote-core 53；chronote-markdown 14；chronote-storage 47 + 1 忽略（release 性能探针） |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 纯 crate 不依赖 Tauri / `ui/src` 零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **60 项**（含并发会话新增的设置窗口测试 1 项；S11 未新增前端单测） |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 399.9 KB、CSS 129.3 KB） |
| 构建脚本无 sidecar 检查 | 删除 `src-tauri/binaries/` 且暂时隐藏 debug `chronote-agent.exe` 后 `cargo check -p chronote --jobs 2` 仍通过（仅 warning），恢复后 `build.rs` 自动从 target 拷贝 sidecar |
| 助手独立 smoke（OpenAI mock） | 通过：模型请求走 `/v1/chat/completions`；`list_tasks` / `create_task` 两轮工具调用、流式 delta 事件、工具摘要与最终回复正确 |
| 助手独立 smoke（Anthropic mock SSE） | 通过：请求走 `/v1/messages`，带 `x-api-key` 与 `anthropic-version: 2023-06-01`、`stream: true`；`tool_use` 输入流 → `list_tasks` 回环调用 → 最终回复正确 |

### 2.1 `chronote-agent` 单测 8 项

- `prompt_contains_date_and_harness_rules`：系统提示包含日期、`rig-harness`、确认卡片与 `YYYY-MM-DD`。
- `config_reads_env_and_defaults_base_url` / `config_rejects_non_loopback_gateway_and_missing_key`：环境解析、默认 Base URL、拒绝非回环网关 / 缺 Key / 不支持的提供方。
- `model_reference_does_not_duplicate_vendor_prefix`：`vendor/model` 规范化；自定义含 `/` 模型名保留。
- `build_models_accepts_custom_model`：自定义 OpenAI 兼容模型可解析并连接。
- `preview_describes_tasks_notes_and_fallbacks`：工具结果摘要（任务 / 笔记 / 计数 / 截断）。
- `assistant_text_joins_text_blocks_only` / `truncate_chars_keeps_within_limit`：流式文本块拼接与截断。

### 2.2 `chronote` 单测 8 项

- 既有 7 项（agent endpoint 归一化、MCP、tools、updater）+ 新增 `parse_agent_entries_defaults_tool_name`（`AgentEntry` 反序列化）。

## 3. 真机 E2E（21 / 21 断言通过）

环境：Windows 11 x64，debug 应用壳 `chronote.exe` + 同目录 `chronote-agent.exe`；临时 `CHRONOTE_DATA_DIR`（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\`）；本地 Node mock OpenAI Chat Completions SSE 服务（`/v1/chat/completions`）；WebView2 调试端口 + CDP 驱动真实界面。结果：**21 PASS / 0 FAIL**。

走查步骤与断言：

1. 通过 Tauri invoke 保存模型配置（OpenAI 兼容，Base URL 指向本地 mock，模型 `mock-model`），`configured=true`。
2. 进入「助手」页，输入框可用。
3. 经界面输入「帮我新建任务 写周报，安排在明天」发送：等待期间出现 `[data-role="assistant-stream"]` 临时流式气泡且文本与最终回复一致（流式）。
4. 回合结束后 `agent_get_state` 最后三条角色为 `user / tool / assistant`；工具轨迹为 `create_task · 任务「写周报」`。
5. `workspace_snapshot` 中新增任务「写周报」，`planned_date = 2026-12-21`，未删除（证明工具真实写入 SQLite 并经快照刷新）。
6. 模型请求携带 22 个工具，且路径为 `/v1/chat/completions`。
7. 经界面输入「把写周报移入回收站」：主窗口弹出确认 sheet（标题「助手请求执行操作」、正文含任务标题与恢复说明、来源「内置助手 · 工具：trash_task」，按钮拒绝 / 允许）。
8. 点击「允许」后模型收到工具结果并回复「已将任务「写周报」移入回收站。」；快照中任务 `deleted_at` 非空（软删）；工具轨迹含 `trash_task`。
9. `<dataDir>/agent/sessions/` 存在且非空（rig-memory `DirStore` 落盘）。
10. 关闭应用并重启（同一数据目录）：界面展示记录恢复（`user/tool/assistant` 两条完整回合）；继续问「我刚才让你做了什么？」：模型请求上下文包含重启前的「帮我新建任务」与「把写周报移入回收站」（rig 会话跨进程恢复），助手正确回答。
11. 点击界面「清空对话」：`agent_get_state` 消息为空；`<dataDir>/agent/sessions/` 被删除且 `chronote-agent.exe` 进程已退出；界面线程清空。

> 走查脚本为临时脚本（位于 gitignore 的 `.zcode/harness/`），走查后已清理；未提交到仓库。

## 4. 偏差与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 真实厂商模型端点 | **未验** | 仅用本地 mock OpenAI Chat Completions SSE 与 Anthropic Messages SSE 验证协议 / 工具循环 / 流式；未使用真实 API Key 在线调用 OpenAI / Anthropic / 第三方兼容网关 |
| 真实 NSIS 安装包内 sidecar 运行 | **未验**（若本轮未执行发布构建则保持未验；见文末追加） | `tauri.bundle.conf.json` 与 Release workflow 已配置把 `chronote-agent.exe` 装到安装目录根；需在安装版上验证助手进程能被找到并启动 |
| `CompactionPlugin` 真机触发 | **未验** | 已注册压缩插件；自动化对话很短未触发摘要；自定义模型未设置 `context_window`，长上下文自动压缩依赖模型目录已知窗口或溢出恢复 |
| `EffectLogPlugin` 效果日志内容 | **未验** | 已注册；未断言效果日志文件逐条内容 |
| 工具并发 / 重复调用 | 部分验证 | rig 可能并发执行互不依赖的只读工具；当前 22 工具按 `read_only` 标注 footprint；真机走查为顺序依赖场景 |
| 清理提示 | 仅调试构建可观察 | 助手进程日志写入 `<dataDir>/agent/agent.log`；日志未做轮转（仅在清空 / 重装时清理） |
| 旧 S9 / S10 检查 | 说明 | S9 助手原手写循环相关实现已由本切片替换；旧的 S9 真机 70 项脚本未复跑（其中助手 mock 断言由本切片 21 项 + Anthropic smoke 覆盖）；S10 / S11 的 Rust 与 UI 全量门均通过 |

## 5. 验收结论

- 内置助手运行时已迁移到 `rig-harness 0.47.1`（独立 `chronote-agent.exe` headless 进程），获得 harness 内核的回合 / 工具循环、重试、会话日志恢复、上下文压缩与效果日志；继续复用应用壳的 22 个工具、SQLite 写路径与高风险确认卡片。
- 架构边界保持：`chronote-agent` 不依赖 Tauri、不直接访问数据库；回环网关仅监听 `127.0.0.1` 随机端口并校验 Bearer Token；前端保持零网络；模型 API Key 不落日志。
- 验证：Rust **130 通过 + 1 忽略**、前端 **60 项**、fmt / clippy / 结构守卫通过；真机 E2E **21 / 21** 通过（流式、工具调用、确认卡片、重启恢复、清空会话）；Anthropic mock 流式工具调用通过。未验项（真实模型端点、安装版 sidecar 运行、压缩真机触发、效果日志内容）已列明。

## 6. 追加记录：NSIS 打包与安装包内 sidecar 验证（2026-12-20）

本节追加于验收结论之后，不改写前面的历史结论。

- **构建命令**（串行执行，Rust 1.98.1，`CARGO_BUILD_JOBS=2`）：
  1. `cargo build --release -p chronote-agent --jobs 2` → `target/release/chronote-agent.exe`（33,899,520 字节，SHA-256 `29decf726ab770263de9d255052ef9b662823f3c1ab50e7b169872245052104d`）；
  2. 拷贝为 `src-tauri/binaries/chronote-agent.exe`；
  3. `TAURI_SIGNING_PRIVATE_KEY=%USERPROFILE%\.tauri\chronote.key`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""` 下执行 `npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches --config src-tauri/tauri.bundle.conf.json`（release 重编译 6m 39s，退出码 0）。
- **产物**：`target/release/bundle/nsis/Chronote_0.1.0_x64-setup.exe`（14,905,115 字节，较 S10 安装包增大约 7.1 MiB）与 `Chronote_0.1.0_x64-setup.exe.sig`（436 字节，签名生成成功）。
- **安装包内容检查**：`7z l` 列出 `chronote.exe`（20,179,456 字节）与 `chronote-agent.exe`；用 `7z x` 解包到临时目录后，解包出的 `chronote-agent.exe` 为 33,899,520 字节，SHA-256 与 release 构建产物完全一致。`src-tauri/tauri.bundle.conf.json` 的资源映射生效，sidecar 位于安装目录根（与 `chronote.exe` 同目录）。
- **安装包解包版真机 E2E**：直接运行从安装包解包出的 release `chronote.exe` + `chronote-agent.exe`（临时 `CHRONOTE_DATA_DIR`、本地 mock OpenAI SSE、WebView2 CDP），原 21 项走查脚本针对 release 双 exe 复跑：**21 PASS / 0 FAIL**（配置保存、流式气泡、`create_task` 落库并刷新快照、22 工具、`trash_task` 确认卡片、rig `DirStore` 会话落盘、重启恢复上下文、清空会话并停止助手进程）。
- **仍未验**：未实际双击运行 NSIS 安装向导把文件写入系统（避免改动本机安装环境）；安装包内的 `chronote.exe` 与 `chronote-agent.exe` 已在解包目录以同目录布局实际运行验证，但安装向导流程、开始菜单/卸载项与在线升级对新版 sidecar 的覆盖更新仍记为「未验」。

## 7. 追加记录：v0.2.0 正式发布验证（2026-12-20）

本节追加于第 6 节之后，不改写历史结论。

- **发布提交**：`fcb649a`（`fix: 设置窗口顶部工具栏与拖动区域`，来自同一工作树中已验证的并发改动）+ `57633f0`（`feat: S11 rig-harness 助手运行时并升级至 v0.2.0`）；附注 tag `v0.2.0` 指向 `57633f0`。三处版本号（根 `Cargo.toml`、`src-tauri/tauri.conf.json`、`ui/package.json`，并同步 `ui/package-lock.json` 与 `Cargo.lock`）均为 `0.2.0`。
- **流水线**：
  - `main` CI run `50620098972`：**success**（Windows checks，含 S11 新 crate 的 fmt / clippy / 测试、构建 sidecar 与桌面壳）。
  - Release workflow run `50621354957`：**success**（步骤全部 success：前端检查 / 构建、版本校验、fmt / clippy / 全量测试、结构守卫、签名 NSIS 构建、`Prepare latest.json`、`Publish GitHub Release`）。
- **发布结果**：GitHub Release [v0.2.0](https://github.com/lomehong/Chronote/releases/tag/v0.2.0) 已发布，正式版（非 draft / prerelease），发布时间 `2026-12-20T12:10:05Z`。资产 3 个：
  - `Chronote_0.2.0_x64-setup.exe` — 14,906,009 字节；
  - `Chronote_0.2.0_x64-setup.exe.sig` — 436 字节；
  - `latest.json` — 717 字节。
- **清单与签名核对**（经 GitHub API 下载 Release 资产内容）：
  - `latest.json`：`version = "0.2.0"`、`notes = "时简 Chronote v0.2.0"`；`platforms.windows-x86_64.url` 指向 `https://github.com/lomehong/Chronote/releases/download/v0.2.0/Chronote_0.2.0_x64-setup.exe`；
  - `latest.json` 中 `signature` 与 `Chronote_0.2.0_x64-setup.exe.sig` 文件内容逐字符一致（base64 内容为 Tauri 签名注释 + 签名 + 时间戳）。旧版 `v0.1.0` 客户端在 `latest.json` 读取到 `0.2.0` 后即可走既有自动更新流程。
- **本机网络说明**：本轮本机 `curl` / WebFetch 直连 `github.com` 公开下载地址超时或被重置，因此未在公开 `/releases/latest/download/latest.json` 跳转 URL 上直接取回，也未把远端安装包完整下载后重新 `7z` 解包；同一 Release 的 `latest.json` 与 `.sig` 已通过 GitHub API 资产端点取回完成比对。安装包内 sidecar 的本地构建 / 解包 / 真机 E2E 验证见第 6 节；实际安装向导流程与在线升级覆盖更新仍记为「未验」。