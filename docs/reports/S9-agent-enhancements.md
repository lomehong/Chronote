# S9 Agent 结合与体验增强 · 验收记录

- 日期：2026-12-20
- 范围：所有者批准的扩展（非 `docs/product-design-v0.1.md` 内容；产品文档未改动）
  - **Agent 结合**：内置 AI 助手 + 本地 MCP 接入（两者都要），共享 22 个工具与高风险确认机制；完全读写，仅移入回收站 / 永久删除经确认卡片。
  - **yoji 借鉴三项**：GitHub CI + 社区 / 安全文件；`?` 快捷键速查面板（集中 keymap）+ 回收站提示「撤销」；快速录入轻量日期解析 + 内联高亮 + 日期胶囊覆盖 / 清除。
- 结论：**自动化门全过；真机 CDP 走查 70 项断言通过（0 console.error、0 页面异常）；未验项已列明**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| 共享工具层 | `src-tauri/src/tools.rs` | 22 个工具（7 只读 / 11 直接写 / 4 高风险），参数校验与 JSON Schema；写操作复用 storage 事务 + 成功后才重建快照 + 广播 `workspace-changed`；确认队列与 `agent_resolve_confirmation`；工具错误作为 `ToolError` 返回，不伪造成功 |
| 高风险确认 | `src-tauri/src/tools.rs`、`ui/src/app/App.tsx`、`ui/src/shared/Sheet.tsx` | `trash_task` / `trash_note` / `purge_task` / `purge_note` 执行前发 `agent-confirmation` 事件并在主窗口弹出确认 sheet（来源 `助手请求执行操作` / `MCP 客户端请求执行操作`，默认焦点「拒绝」，Esc / 遮罩 = 拒绝）；允许 / 拒绝经 `agent_resolve_confirmation` 唤醒等待线程；180 秒超时按拒绝处理；等待期间不持数据库 / 快照锁；超时经 `agent-confirmation-closed` 清理卡片 |
| 内置 AI 助手（后端） | `src-tauri/src/agent.rs`、`src-tauri/src/state.rs` | 设置存 `meta`（provider / base_url / model / api_key / session）；OpenAI 兼容 Chat Completions 与 Anthropic Messages 双提供方（`reqwest 0.13` blocking + native-tls，Windows schannel）；工具调用循环最多 8 轮，OpenAI `tool_calls` / Anthropic `tool_use`+`tool_result` 双向适配；系统提示注入今天日期；工具结果超 16,000 字截断；单消息上限 8,000 字；展示消息最多 200 条；HTTP / 解析错误生成 `error` 展示消息；`agent_test_connection` 用已保存配置发最小请求；API Key 只回 `••••`+尾 4 位；切换提供方 / Base URL / 模型重置会话；`agent_clear_session`；会话与配置写入本机 `meta`（不进备份） |
| 内置 AI 助手（界面） | `ui/src/agent/AgentPage.tsx`、`ui/src/app/Sidebar.tsx`、`ui/src/styles/agent.css`、`ui/src/shared/icons.tsx`、`ui/src/styles/tokens.css`、`ui/src/styles/shell.css` | 侧栏「资料」新增青绿色图标块「助手」（`--tile-agent*`）；助手页：未配置引导卡、空对话建议 chip、用户 / 助手气泡、工具轨迹摘要胶囊（失败红色）、错误气泡、进行中 spinner + 实时活动文字、底部自动增高输入区（Enter 发送 / Shift+Enter 换行 / 输入法组字不提交）、模型设置 / 清空对话；监听 `agent-settings-changed` 与窗口 focus 即时刷新 |
| 设置窗口 · 助手分区 | `ui/src/settings/SettingsApp.tsx`、`ui/src/styles/settings.css` | 设置侧栏第五节「助手」；模型配置卡（提供方 Segmented、Base URL、模型、API Key 密码框 + 已保存尾号提示、保存配置 / 测试连接 / 清除已保存的 Key、状态行）；本地 MCP 接入卡（运行状态圆点、端口输入、启用 / 停用并关闭端口、应用端口、重置 Token、本机端点、Bearer Token、stdio 启动命令与复制按钮、复制 MCP 客户端配置（stdio）、安全说明）；关于页数据说明改为默认离线 + 可选助手联网 / 回环 MCP；修复 `settings-note` 继承 `.meta` 的 `nowrap` 导致横向溢出（改为允许换行 + `.settings-body` 横向隐藏 + 最小宽度约束） |
| 本地 MCP（后端） | `src-tauri/src/mcp.rs`、`src-tauri/src/main.rs`、`src-tauri/src/lib.rs` | 仅监听 `127.0.0.1:<port>`（默认 3939，可改，1024–65535）；64 位十六进制 Bearer Token；无状态 Streamable HTTP JSON-RPC：`initialize` / `notifications/initialized` / `ping` / `tools/list` / `tools/call`，通知 202、未知方法 -32601、解析错误 -32700、无 / 错 Token 401；`mcp.json` 写入数据目录供 stdio 桥读取；启用成功才落 `mcp_enabled=1`，停用立即 join 监听线程并删 `mcp.json`；启动按 `mcp_enabled` 自动恢复；`chronote --mcp-bridge` stdio 桥逐行转发 stdin/stdout，不初始化窗口；`CHRONOTE_DATA_DIR` 覆盖数据目录（测试隔离 / 便携，默认仍为 `%LOCALAPPDATA%\com.chronote.app\`） |
| 快速录入日期解析与高亮 | `ui/src/tasks/quickDate.ts`、`ui/src/tasks/QuickAddRow.tsx`、`ui/src/tasks/TasksPage.tsx`、`ui/src/app/App.tsx`、`ui/src/styles/controls.css` | 纯函数解析今天 / 明天 / 后天、周X / 星期X / 礼拜X（本 / 这 / 下 / 下下）、M 月 D 日 / YYYY 年 M 月 D 日；边界约束避免「明天会更好」误伤；过期日期顺延明年、非法日期不解析；镜像层内联高亮日期词；自动日期胶囊（`.is-auto`）+ 清除按钮；显式日历日期覆盖自动结果；清除后日期不生效且日期词留在标题；仅任务页启用 |
| `?` 快捷键面板与撤销 | `ui/src/shared/keymap.ts`、`ui/src/shared/ShortcutsSheet.tsx`、`ui/src/app/App.tsx`、`ui/src/settings/SettingsApp.tsx`、`ui/src/app/Sidebar.tsx`、`ui/src/styles/overlays.css`、`ui/src/styles/shell.css` | 集中 keymap 四组（全局 / 快速录入 / 任务详情与笔记 / 设置）；主窗口与设置窗口非输入控件按 `?` 打开，侧栏底部「快捷键」入口同效；面板焦点进入、Tab 循环、Esc / `?` / 遮罩 / 关闭按钮关闭，输入框内不拦截；移入回收站提示条新增「撤销」，调用 `task_restore` / `note_restore` 并刷新快照与列表 |
| CI / 社区文件 | `.github/workflows/ci.yml`、`SECURITY.md`、`CONTRIBUTING.md`、`THIRD_PARTY_NOTICES.md`、`.github/ISSUE_TEMPLATE/*`、`.github/pull_request_template.md`、`.github/dependabot.yml`、`.github/CODEOWNERS` | CI 为 Windows runner：Node 24 + npm ci / check / build，Rust 1.93.0 + fmt / clippy / test（`--jobs 2`）/ 结构守卫 / 构建应用壳；`permissions: contents: read` + concurrency；SECURITY 写威胁模型与私密漏洞报告；CONTRIBUTING 写门禁与红线；第三方许可说明；issue 模板提示不要贴个人数据 / Key / Token；dependabot 周更 cargo / npm、月更 actions |
| 文档 | `docs/agent-integration.md`（新）、`docs/technical-design-v0.1.md` §16（追加）、`docs/ui-design-v0.3.md` S9 节（追加）、`README.md`、`AGENTS.md` | Agent 配置 / MCP 协议 / 工具表 / 确认语义 / 隐私边界；技术方案与界面设计追加扩展说明；README 更新功能、栈、测试数与隐私声明；AGENTS 更新切片状态与 AI 边界例外（仅所有者批准的可选 Agent） |

### 1.1 工具清单（内置助手与 MCP 共用）

- **只读 7**：`get_today`、`list_tasks`、`get_task`、`list_notes`、`get_note`、`get_plan`、`get_review`。
- **直接写入 11**：`create_task`、`update_task`、`set_task_status`、`set_task_date`、`create_note`、`update_note`、`link_task_note`、`unlink_task_note`、`create_task_linked`、`restore_task`、`restore_note`。
- **高风险确认 4**：`trash_task`、`trash_note`、`purge_task`、`purge_note`。
- 参数、返回与权限说明见 `docs/agent-integration.md` §3。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **120 通过 / 0 失败 / 1 忽略**：`chronote`（src-tauri）**6**（agent 2、mcp 2、tools 2）；chronote-core 53（contract 15、domain 22、views 16）；chronote-markdown 14；chronote-storage **47 通过 + 1 忽略**（手动 AC-38 release 性能探针 `perf_probe_snapshot_and_write`） |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **54 项**（S9 新增 8 项：`quickDate.test.mjs` 5、`keymap.test.mjs` 2、contract 新增 Agent 接口字段 1；既有 44 项；当前工作树另含并发品牌改造的 `brand.test.mjs` 2 项） |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 392.2 KB、CSS 126.4 KB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（debug 应用壳，供真机走查；S9 改动的 release 构建未跑，见 §5） |

### 2.1 Rust 单测补充

- `tools::tests`：22 个工具名唯一、均有说明与 object schema；`arg_str` / `arg_bool` / `arg_limit` / `parse_iso_date` / `arg_opt_id` 的类型校验正确。
- `mcp::tests`：`parse_local_url` 只接受 `http://127.0.0.1:<port>`（拒绝远端 / https / 特权端口 / 非法端口）；`generate_token` 为 64 位十六进制且两次不同。
- `agent::tests`：OpenAI / Anthropic 端点拼接与不重复拼接；预览与截断输出有界（截断后总字符数 ≤ 16,000 且含截断提示）。

### 2.2 前端单测补充（S9 新增 8 项）

- `quickDate.test.mjs`：今天 / 明天 / 后天；独立成词边界（`明天会更好`、`写明天的报告` 不误判）；周X / 星期X / 礼拜X / 本周一（已过）/ 这周日 / 下周一 / 下下周五；M 月 D 日过期顺延明年、YYYY 年显式年份、非法日期（2 月 30 日 / 13 月）不解析；`effectiveQuickDate` 显式覆盖与清除。
- `keymap.test.mjs`：四组快捷键齐全且有键 / 说明；`isShortcutHelpKey` 只认无修饰键问号。
- `contract.test.mjs`：新增 `AgentSettings`（15 字段）、`AgentDisplayMessage`（5）、`AgentConfirmation`（6）、`AgentUiState`（5）的 TS 接口字段集合镜像断言。

## 3. 真机 E2E 走查（CDP，70 项断言通过）

环境：Windows 11 x64，debug 应用壳 `chronote.exe`（`--features custom-protocol`），WebView2 远程调试端口 + Node 24 CDP 脚本（临时脚本不入库），使用环境变量 `CHRONOTE_DATA_DIR` 指向独立临时目录（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\`）；模型端点为脚本内启的本地 mock HTTP 服务（OpenAI 兼容 `/v1/chat/completions` 与 Anthropic `/messages` 双格式）；MCP 以 Node `fetch` 原始 HTTP 与 `chronote.exe --mcp-bridge` 子进程验证。结果：**70 PASS / 0 FAIL**，其中主路径 68 项 + 主窗口 0 `console.error` + 0 页面异常。

### 3.1 快速录入日期解析 / 高亮 / 胶囊（6 项）

- 任务页新建行输入「写报告 明天」→ `.qa-mirror .qa-hl` 文本为「明天」（内联高亮），日期胶囊自动显示「明天」且带 `data-auto` 标记。
- 点清除按钮 → 胶囊「未安排」、高亮消失；点胶囊打开日历选「今天」→ 胶囊「今天」、高亮恢复；提交后提示「已创建「写报告」」且 `计划日期为` 显式日期，标题已去日期词。
- 输入「交作业 明天」不覆盖直接提交 → 提示「已创建「交作业」」且计划日期为自动识别日期；列表两条任务标题均不含日期词。

### 3.2 `?` 快捷键面板与回收站撤销（4 项）

- 非输入焦点按 `?` → `.shortcuts-panel` 打开且含标题；截图见 §4；Esc 关闭。
- 在新建行输入框内按 `?` → 面板不打开；侧栏底部「快捷键」按钮打开面板、关闭按钮关闭。
- 任务详情「移入回收站」→ 确认 → 提示含「撤销」操作按钮；点击「撤销」→ 提示「已恢复「交作业」」，任务回到任务列表。

### 3.3 设置窗口 · 助手 / MCP（6 项）

- 设置窗口侧栏出现「助手」；保存 Base URL（本地 mock 地址）、模型、API Key → 提示「已保存模型配置」，状态行「已配置」；API Key 输入框占位只显示「已保存（••••3456）」，设置页 DOM 不含 `sk-test-123456` 明文；「测试连接」→「连接测试通过」。
- 设置 MCP 端口 3949 并启用 → 状态行「运行中 · 127.0.0.1:3949」，端点 `http://127.0.0.1:3949/mcp`，Token 为 64 位十六进制；数据目录生成 `mcp.json`；助手设置页无横向溢出（scrollWidth-clientWidth ≤ 1）。

### 3.4 本地 MCP 协议 / 工具 / 确认 / stdio 桥（30 项）

- 认证：无 Token → 401；错误 Token → 401；`initialize` → `serverInfo.name=chronote`、协议 `2025-03-26`；`notifications/initialized` → 202；`tools/list` → 22 个工具、全部 object `inputSchema`；未知方法 → `-32601`；未知工具 → `isError: true`（未知工具）。
- 直接读写工具（均返回 `isError: false`）：`create_task`（标题 / 描述 / 计划日期 2026-12-25）并验证主窗口任务列表经 `workspace-changed` 实时刷新；`update_task` 只改描述；`set_task_status` 完成（有 `completed_at`）再重新打开；`set_task_date` 传 `null` 取消安排；`create_note` 带 `link_task_id` 建笔记；`get_task` 返回关联笔记；`get_note` 返回正文；`list_tasks` 搜索命中 1 条；`get_today` 返回日期。
- 高风险：`trash_task`（任务「MCP 任务」）→ 主窗口出现「MCP 客户端请求执行操作」确认卡片（含对象标题与「本地 MCP 客户端」来源）→ 点允许 → 返回带 `deleted_at` 的任务；再次对另一任务 `trash_task` → 卡片点拒绝 → 返回 `isError: true`（用户拒绝），随后 `get_task` 仍无 `deleted_at`；对非回收站任务 `purge_task` → 直接 `isError`（需先移入回收站，不弹卡片）；`restore_task` 返回 `deleted_at: null`；`unlink_task_note` / `link_task_note` 往返。
- `chronote.exe --mcp-bridge` 子进程：经 stdin 发送 `initialize`、`notifications/initialized`、`tools/call list_tasks` → stdout 两行 JSON（initialize serverInfo=chronote；tools/call 命中 ≥1 条），通知无输出。
- 重置 Token → 提示「已重置 MCP Token」，Token 变化；旧 Token 请求 401；新 Token `ping` 200。

### 3.5 内置助手：OpenAI 兼容 + 确认 + 错误 + 历史（15 项）

- 助手页已配置可输入；DOM 不含 API Key / MCP Token 明文。
- 场景 A（普通写入）：发送「帮我建一个明天到期的任务」→ mock 首次返回 `create_task` 工具调用（日期按系统提示今日 +1），后端执行并把任务 JSON 回传；mock 第二次返回最终文字 → 助手气泡「已创建任务「整理报告」并安排在明天。」、工具轨迹含 `create_task` 及摘要；数据库查到任务标题「整理报告」且 `planned_date` 为明天。
- 场景 B（高危确认）：发送「把整理报告删掉」→ mock 首次返回 `trash_task` → 主窗口弹出「助手请求执行操作」确认卡片（「将任务「整理报告」移入回收站」），等待期间助手页保留 `.agent-thinking` 进行中状态；点允许 → 循环继续，mock 收到带 `deleted_at` 的工具结果 → 助手回复「已把任务「整理报告」移入回收站。」；数据库 `get_task` 确认已进入回收站。
- 清空对话 → 回到建议 chip 空态。
- 模型错误：mock 返回 HTTP 500 → 对话出现 `.agent-msg--error` 含「接口返回错误」，输入框恢复可用（不伪造成功）；再次清空。
- 切换提供方后助手页副标题即时刷新为 Anthropic、对话重置为空态；对话历史与配置在重启后保留；S9 中新保存的 Anthropic Key 也不回显明文（保存后占位）。

### 3.6 内置助手：Anthropic 分支 + 重启持久化（9 项）

- 设置窗口切到 Anthropic、填 mock Base URL / `claude-mock` / Key 并保存 → 状态行含 Anthropic；主窗口刷新。
- 发送「列出今天的任务」→ mock 收到 2 次 `POST /messages`；两次均带 `x-api-key: sk-ant-test-9876` 与 `anthropic-version: 2023-06-01`；第一次返回 `text` + `tool_use(get_today)`，第二次请求携带 `tool_result`（`tool_use_id=tu_1`、`is_error=false`）；助手最终回复「今天的情况已经查看过了。」、工具轨迹显示 `get_today`；Anthropic 连接测试通过。
- 关闭设置窗口并结束应用进程，用同一数据目录重启：主窗口今日页正常；助手页仍已配置、模型为 `claude-mock`、历史消息保留；设置窗口「助手」显示 MCP「运行中」（自动恢复）且 Token 与重启前一致；本地端点 `ping` 200；点「停用并关闭端口」→ 状态「未启用」、再请求连接失败（端口关闭）、`mcp.json` 被删除。

## 4. 证据

- [快速录入：日期词内联高亮 + 自动胶囊「明天」（深色）](assets/S9-quickdate.png)
- [`?` 快捷键速查面板（深色）](assets/S9-shortcuts.png)
- [助手页：create_task 工具轨迹与回复（深色）](assets/S9-agent-chat.png)
- [设置 · 助手：模型配置卡（深色，API Key 仅尾号）](assets/S9-settings-agent.png)

> 截图来自上述 E2E 流程（独立数据目录 + mock 端点）；未包含本机用户名路径与真实凭据。完整 70 项日志由临时脚本产出，脚本与测试数据已清理，不入库。

## 5. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 真实模型端点 | **未验** | 自动化使用本地 mock HTTP 服务验证 OpenAI 兼容与 Anthropic 两种请求 / 响应 / 工具循环 / 错误呈现；未使用真实 OpenAI / Anthropic API Key 做在线调用（无可用 Key） |
| 第三方 MCP 客户端 | **未验**（协议层已验证） | 以原始 HTTP JSON-RPC（initialize / notifications/initialized / tools/list / tools/call / 认证 / 错误码）与 `--mcp-bridge` stdio 子进程验证；未在具体第三方桌面 Agent 客户端内实际添加配置走通；未实现 GET SSE / 有状态会话 / OAuth（仅本机 Streamable HTTP 无状态） |
| GitHub Actions CI | **未验**（本地等价命令全过） | `.github/workflows/ci.yml` 已落地但尚未在 GitHub 云端首次运行；使用的 action 为版本标签（未按 commit SHA 固定） |
| 代码许可证 | 未声明 | 仓库项目代码尚未选择开源许可证（所有者决定）；`THIRD_PARTY_NOTICES.md` 仅列第三方组件与字体许可 |
| release 构建与性能 | **未验**（S9 未复跑） | S9 仅构建并走查 debug 应用壳；release 性能基线仍是 S8 结果（本次新增功能不影响既有列表 / 搜索热路径，但未重新实测） |
| 界面语言 / 主题 | 走查为深色主题 + 150% 缩放；助手设置浅色未单独截图 | 组件全部使用既有语义令牌，与 v0.3 深浅主题共用；浅色下助手页 / 设置·助手未单独真机截图核对 |
| 内置助手能力边界 | 非流式（回合结束返回）、单会话、最多 8 轮工具调用、消息 8,000 字、工具结果 16,000 字截断；对话与 API Key 不进备份 | 已在 `docs/agent-integration.md` 写明；如需流式输出、多会话或备份凭据需另立需求 |
| 数据目录覆盖 | `CHRONOTE_DATA_DIR` 仅用于测试隔离 / 便携；默认仍为 `%LOCALAPPDATA%\com.chronote.app\` | E2E 全部在独立临时目录完成，结束后真实用户数据目录保持不存在；临时脚本与数据已清理 |
| 与并发品牌改动的共存 | 同一工作树同时有另一会话新增的品牌资源（`ui/public/brand/`、`ui/public/favicon.*`、`ui/brand.test.mjs`、图标与 `Sidebar` / 设置关于页品牌图）；本轮未回滚这些改动，最终截图在其资源就位后重新采集 | S9 自身未改品牌图标 / 关于页品牌标志逻辑；最终全量门结果（含前端 54 项中的 2 项品牌测试）基于当前工作树 |
| 既有 AC 回归 | 本轮未重跑 S1～S8 的历史真机脚本 | 既有 Rust 120 项（含 core / markdown / storage）与前端 54 项单测全过；结构守卫通过；S9 真机走查覆盖任务创建 / 回收站 / 撤销 / 设置 / 助手 / MCP / 重启；历史真机脚本 S9 未复跑 |

## 6. 验收结论

- 所有者批准的三项 yoji 借鉴与 Agent 结合（内置助手 + 本地 MCP，共享工具层与确认机制）全部落地；默认离线、前端零网络、备份不含 `meta`、数据不变量与事务语义均保持。
- 自动化门全绿：Rust **120 通过 + 1 忽略**、前端 **54 项**、clippy / fmt / 结构守卫 / 前端构建 / debug 应用壳构建通过。
- 真机走查 **70 / 70 断言通过**，0 `console.error`、0 页面异常；未验项已如实列明（真实模型端点、第三方 MCP 客户端、GitHub Actions 云端运行、release 复测、浅色主题截图、S1～S8 历史真机脚本复跑）。

## 7. 追加：助手回合里的实时对话（2026-12-22，所有者反馈）

- 现象：所有者反馈「给助手发信息的时候，发送之后一开始是看不到我发的信息的，工具调用也是时不时的不显示，最后又一次性的全部显示出来」，要求系统分析。
- 分析（技术方案 §22.5）：用 mock 流式模型实测，模型吐字到界面 60–70 ms、工具行在模型流结束后 8 ms，事件管线不慢。问题在界面模型——`AgentPage` 只在 `agent_send_message` 返回（整轮结束）后用后端状态重绘对话，回合里只有「一段流式草稿 + 一行活动文字」，用户消息不在其中；v0.2.4 又让工具调用开始时清空草稿，已流出的文字随每次工具调用消失；回合结束时才一次性换成全部正式消息。
- 修复：回合里维护实时条目（`ui/src/agent/liveTranscript.ts`，纯逻辑 `reduceLive` / `toolCallName` / `isRetryActivity`）——发送立刻显示用户消息；文字增量接到当前一段；工具调用先落下已到达的文字、再记一行工具（执行中 → 已返回结果），之后的文字另起一段；「重新回答：」撤掉本回合的助手文字、工具行保留；回合结束整体换成正式消息。界面规则见 ui-design v0.3 S17。
- 验证：单测 4 项（`liveTranscript.test.mjs`：发送与增量并入、工具行与分段、纠正重试、活动文字识别）。真机走查（隔离标识符 debug 构建 + 临时数据目录 + mock OpenAI 兼容流式模型 + WebView2 CDP + 页面内 `MutationObserver` 记时）**8 / 8**：发送后 5 ms 显示用户消息；第一段文字在模型吐字后 70 ms 出现；工具行在模型流结束后 8 ms 出现且第一段文字未被清掉；工具返回后新文字另起一段（60 ms）；回合结束换成「用户 → 助手 → 工具 → 助手」；全程最大呈现延迟 70 ms；模型接口不可达时对话里留下用户消息与一条错误。前端 78 项、fmt / clippy / 结构守卫通过。截图未采集；未验：所有者所用真实模型下的观感（流式分词节奏因模型而异）。随 **v0.2.5** 发布（2026-12-22；发布验证见 `docs/reports/system-tray-2026-12-22.md` §9）。
