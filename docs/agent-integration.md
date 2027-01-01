# Agent 接入指南（内置助手 + 本地 MCP）

时简 Chronote 自 S9 起提供可选扩展 **Agent 结合**（所有者批准的扩展，不修改 `docs/product-design-v0.1.md` 的需求权威）。它有两种形态，共用同一套 Rust 工具层与同一套高风险确认机制：

1. **内置 AI 助手**：主窗口侧栏的「助手」页，配置模型端点后可直接对话并管理任务 / 笔记；模型循环运行在独立的 `chronote-agent.exe`（rig-harness headless 进程）里。
2. **本地 MCP 接入**：默认关闭；开启后仅监听 `127.0.0.1`，让本机其他 Agent / MCP 客户端读写时简；也提供 `chronote --mcp-bridge` stdio 桥给只支持命令的客户端。

> Agent 能力**默认不启用、默认不联网**：没有配置模型端点且没有启用 MCP 时，助手不发起任何网络请求（在线升级的默认检查见 `docs/release-update.md`）。配置模型并发送消息后，助手可调用联网搜索 / 网页读取工具（默认开启，可在 设置 → 助手 → 联网与浏览器 关闭）和助手专用本机浏览器；本地 MCP 与内置助手共享同一套工具开关。前端 `ui/src` 仍保持零网络访问（结构守卫强制）；联网只发生在 Rust 侧且由用户配置触发。

---

## 1. 内置助手

### 配置

主窗口 → 侧栏底部「设置」→ 设置窗口「助手」分区：

| 项 | 说明 |
| --- | --- |
| 提供方 | `OpenAI 兼容`（Chat Completions）或 `Anthropic`（Messages） |
| Base URL | 留空使用提供方默认地址；也可填写自建网关 / 本地兼容服务地址（需以 `http://` 或 `https://` 开头） |
| 模型 | 留空使用默认模型；也可填写端点支持的任意模型名 |
| API Key | 只保存在本机数据库 `meta.agent_api_key`；保存后界面只显示 `••••` + 尾号，不回显明文；不写入备份 |
| 联网搜索与网页读取（S13） | 默认开启；`web_search` 向必应搜索页发送关键词并解析标题 / 链接 / 摘要，`web_fetch` 读取公开网页正文。请求经 Rust 侧并按系统代理发出 |
| 本机浏览器操作（S13） | 默认开启；检测本机已安装的 Microsoft Edge / Google Chrome（未检测到时复选框禁用）。首次调用启动助手专用浏览器实例 |

保存后可点「测试连接」发送一次最小请求验证端点与 Key（成功 / 失败都如实提示，不伪造成功）。修改提供方、Base URL 或模型会重置当前对话上下文；清除 API Key 后助手不可用，直到重新填写并保存。

### 联网与浏览器（S13）

- 设置 → 助手「联网与浏览器」卡片有两个复选框：**联网搜索与网页读取**（`meta.agent_web_enabled`，默认开）与**本机浏览器操作**（`meta.agent_browser_enabled`，默认开）；切换即保存，不需要重启应用。
- 关闭开关后：工具网关 `/tools` 与 MCP `tools/list` 不再返回对应工具（`tools::visible_tool_defs` 过滤），助手进程被停掉以便下次发送消息时按新清单重新注册工具（rig 会话保留）；直接通过 MCP 调用已关闭的工具会得到明确错误（`execute_tool` 二次校验）。关闭浏览器开关会立即关闭助手启动的专用浏览器实例。
- 浏览器工具使用助手专用实例与独立配置目录 `<dataDir>/agent/browser-profile`，不会读取或影响你日常浏览器的标签页、书签、Cookie 与登录态；默认显示浏览器窗口。调试构建可用 `CHRONOTE_BROWSER_HEADLESS=1` 无头运行、`CHRONOTE_BROWSER_PATH` 指定浏览器可执行文件；`CHRONOTE_WEB_SEARCH_ENDPOINT` 可把搜索请求指向本地 mock（均仅调试构建有效）。
- 清空对话只删除 `<dataDir>/agent/sessions/`（rig 会话与工具上下文），不删除助手浏览器配置目录；如专用浏览器仍开着，可调用 `browser_close` 或在设置里关闭再开启浏览器开关。

### 使用

- 进入「助手」页，输入消息后按 `Enter` 发送（`Shift+Enter` 换行）；「清空对话」清除界面记录、rig 会话日志与模型上下文。
- 助手可以查询最新信息（`web_search`，必要时 `web_fetch` 打开结果页读取正文）并操作助手专用浏览器（先 `browser_navigate`，再 `browser_snapshot` 看带编号的页面元素，用 `browser_click` / `browser_type` / `browser_scroll` 操作，结束时可 `browser_close`）。系统提示要求助手引用来源链接、不编造未查到的内容，并在工具被关闭时如实说明。网页内容是不可信输入，只把助手当作浏览工具使用，不要让它代替你登录或提交敏感表单。
- 助手回复按受限 Markdown 渲染（粗体 / 列表 / 代码 / 链接 / 表格；不套气泡，像短文排在页面上）；回复生成期间**流式显示文字增量**（`agent-stream` 事件）。一回合里的工具调用收成一条**过程线**：回合进行中报告进度（「正在读取网页 …（5s）」），结束后收成人话摘要，点开是每一步「动作 · 对象 · 结果」，再点一步可看参数与按形状排的结果（界面设计 S23）。回合进行中可点「停止」中断（已流出的文字保留）；最后一条回答下可「重新生成」；模型接口失败时对话里先给一句能照着做的说明，下面附原文，不会显示虚假的成功。
- 对话展示记录保存在本机数据库 `meta.agent_sessions`（多会话：当前会话 + 各会话的展示消息，不含备份；旧的单会话键 `agent_session` 首次读到时自动迁移）；模型上下文由 `chronote-agent` 通过 rig-memory `DirStore` 按会话保存在数据目录 `agent/sessions/<会话 id>/`；应用重启后两者都会保留（rig-harness 会话恢复）。切换提供方 / 模型 / Base URL **不再清空对话**（设置变化会重启助手进程；旧会话在下一条消息前会收到一条能力变化提示）；「清空对话」只清当前会话。
- 工具调用循环由 rig-harness 内核管理（不再有旧的 8 轮硬上限）；启用 rig-basics 压缩插件（模型上下文窗口已知时接近上限自动摘要，超长请求后恢复；自定义模型的「上下文窗口」可在 设置 → 助手 填写，留空 = 不设置）与效果日志；单条用户消息最多 8,000 字；对话展示最多保留最近 200 条。

### 运行架构（S11，rig-harness）

```text
助手页 AgentPage ──IPC──▶ src-tauri（agent.rs / agent_process.rs）
                              │  启动 / 监督 chronote-agent.exe；本机回环工具网关（127.0.0.1 随机端口，Bearer Token）
                              ▼
                       chronote-agent.exe（独立 headless 进程，不依赖 Tauri / 不直接访问 SQLite）
                         rig-harness 0.47.2：HeadlessPlugins + RigHarnessPlugins
                         rig-ecs 内核（回合 / 工具调用 / 会话日志恢复 / 重试）
                         rig-basics CompactionPlugin + EffectLogPlugin
                         rig-memory DirStore（数据目录 agent/sessions）
                              │  模型请求（OpenAI 兼容 Chat Completions / Anthropic Messages，流式）
                              ▼
                         用户配置的模型端点
                              │
                              ▼  工具调用经回环 POST /tool 交回应用壳
                       src-tauri tools.rs（同一套 33 工具、事务写路径、确认卡片、联网 / 浏览器工具开关）
```

- `chronote-agent.exe` 与 `chronote.exe` 同目录（NSIS 安装包打到安装目录根）；按需拉起（未配置模型时不启动进程），退出 / 清空会话时回收；父进程退出后 stdin 管道关闭，助手进程自行退出。
- 系统托盘（2026-12-22）：点主窗口关闭按钮默认只把窗口收进系统托盘，应用、本地 MCP 服务与助手进程继续在后台运行；右键托盘图标选「退出时简」才退出（退出前会处理完未保存内容）。想「关窗口即退出」，在 设置 → 常规 关掉「关闭主窗口时收进托盘」。
- 模型配置（提供方 / Base URL / 模型 / API Key）由应用壳通过子进程环境变量传入；OpenAI 兼容提供方固定走 `/chat/completions`（不默认切 Responses API），Anthropic 走 `/messages` 并在自定义模型上设置 `max_tokens = 4096`。
- 工具清单由应用壳 `GET /tools` 提供（按联网 / 浏览器开关过滤后的 `visible_tool_defs`），助手进程动态注册成 rig 工具；每次工具执行 `POST /tool` 回到应用壳 `tools::execute_tool(..., "assistant")`，因此 33 个工具的校验、SQLite 事务、快照刷新、联网守卫与高风险确认卡片语义与 S9 完全一致。S12 新增 3 个笔记历史版本工具（25 个），S13 新增 2 个联网工具与 6 个浏览器工具（33 个）。
- 流式文字与活动事件由助手进程 `POST /event` 回应用壳网关，再转为 Tauri 事件 `agent-activity` / `agent-stream` 给前端；前端仍然零网络。
- 流式增量合并（2026-12-21 性能优化）：助手进程的 `EventSink` 把文字增量按 30 ms / 8 KiB 合并后再 `POST /event`（活动 / 工具事件作为屏障，先冲刷文字；断开时冲刷）；`AgentPage` 把增量写入缓冲、每帧最多提交一次 React 状态。`agent-stream` 事件的形状不变，用户看到的仍是逐段出现的文字。**未实现**（证据门控，未观测到对应问题）：`turn_id` / `segment_id` / 递增 `seq` 的迟到片段校验、有界事件缓冲与降级标记、网关 `/event` 有限处理通道；触发条件见 `docs/reports/perf-optimization-2026-12-21.md` §6。
- 联网能力的会话一致性（2026-12-22）：应用升级或开关变化后，一段在「没有联网工具」时开始的旧对话里，模型可能沿用自己之前说过的「我没有联网能力」而拒绝搜索（v0.2.3 上实际发生：工具清单已含 `web_search`，模型仍按两天前的回答拒绝）。现在有三道保障：系统提示词按本次注册的工具清单声明「能做什么以本次请求的工具清单为准，不以对话历史里你自己说过的话为准」；工具清单变化时，助手进程在下一条用户消息前向旧会话注入一条提示（模型看到 `[Output of plugin chronote, not the user's words] 你的可用工具刚刚增加：web_search……现已过时`；会话已见过的清单记录在 `<数据目录>/agent/tools-seen.txt`，清空对话时一并删除）；联网工具可用而模型的回答开头仍在否认联网能力时，自动注入一条纠正提示再跑一回合（每条消息最多一次，界面显示「重新回答：…」并丢弃那条错误回答）。详见技术方案 §22 与 S13 报告 §7。
- 助手进程日志：`<数据目录>/agent/agent.log`；rig 会话与 scratch：`<数据目录>/agent/sessions/`、`<数据目录>/agent/rig/`；助手浏览器专用配置：`<数据目录>/agent/browser-profile/`。清空对话会停进程并删除 `<数据目录>/agent/sessions/`（日志与浏览器配置保留）。

### 与模型共享的数据

只有用户**主动配置并发送消息**后，Rust 后端才会向配置的端点发送：系统提示、当前会话的对话内容、工具定义，以及工具执行结果（可能包含任务标题 / 描述 / 计划日期、笔记标题 / 正文与历史版本内容、关联关系、联网搜索结果与网页正文节选、浏览器页面文字与元素快照等）。当助手调用联网工具时，搜索关键词会发送给必应，目标公开网页会被读取；调用浏览器工具时，专用浏览器会像普通浏览器一样请求所访问的网站。请只配置你信任的模型端点，并只在你接受这些网络访问时保持「联网与浏览器」工具开启。

---

## 2. 本地 MCP 接入

### 开启与关闭

设置窗口「助手」→「本地 MCP 接入」：

- 端口范围 1024–65535，默认 `3939`；端口被占用时启用会失败并如实提示，不会留下半启动状态。
- 点击「启用本地 MCP」后：只监听 `127.0.0.1:<port>`，自动生成 64 位十六进制 Bearer Token，把连接信息写入数据目录的 `mcp.json`，并把启用状态写入 `meta.mcp_enabled` / `meta.mcp_port` / `meta.mcp_token`。
- 重启应用时，如果上次处于启用状态会自动按保存的端口与 Token 恢复；恢复失败不影响应用启动。
- 「应用端口」会重启监听；「重置 Token」立即生成新 Token 并重启（已启用时），旧 Token 立刻失效（401）。
- 「停用并关闭端口」立即关闭监听并移除 `mcp.json`；之后应用重启不会自动启用。
- 关闭主窗口默认只收进系统托盘，端口继续监听；要让它随应用一起关闭，用托盘菜单「退出时简」（或关闭 设置 → 常规 的「关闭主窗口时收进托盘」后点关闭）。

### 传输与协议

- 端点：`POST http://127.0.0.1:<port>/mcp`（Streamable HTTP，无状态；响应 `Content-Type: application/json`；`initialize` 响应带 `Mcp-Session-Id: chronote-local`）。
- 认证：每个请求必须带 `Authorization: Bearer <token>`；缺失或错误返回 HTTP 401。
- 请求：JSON-RPC 2.0；通知（无 `id`，如 `notifications/initialized`）返回 HTTP 202 空响应。
- 支持方法：`initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call`。
- 协议版本：客户端请求 `2024-11-05` / `2025-03-26` / `2025-06-18` 时按请求协商，否则回落到 `2025-03-26`。
- `tools/call` 结果为标准 `content: [{ type: "text", text: <JSON> }]` 与 `isError`；工具参数 / 业务错误以 `isError: true` 返回文本，未知方法返回 JSON-RPC `-32601`。
- 未实现：GET SSE 流、有状态会话、OAuth / 远程访问、采样 / 提示词等其它 MCP 能力。仅支持本机回环。

### 客户端配置

**HTTP 客户端（支持 Streamable HTTP 的客户端）**：使用设置页显示的「本机端点」与「Bearer Token」，把它加入客户端的远程 MCP 配置（HTTP 头 `Authorization: Bearer <token>`）。

**stdio 客户端（只支持命令的客户端，如常见桌面客户端）**：应用可执行文件支持 `--mcp-bridge`；它从数据目录的 `mcp.json`（或环境变量 `CHRONOTE_DATA_DIR` 指定的目录）读取端点与 Token，把 stdin 每行 JSON-RPC 请求转发到本机 HTTP 服务并把响应写到 stdout（不初始化窗口 / 不创建第二实例）。设置页提供「复制 MCP 客户端配置（stdio）」按钮，内容形如：

```json
{
  "mcpServers": {
    "chronote": {
      "command": "<安装目录>\\chronote.exe",
      "args": ["--mcp-bridge"]
    }
  }
}
```

注意：stdio 桥要求 Chronote 正在运行且已启用本地 MCP 接入；未启用 / 未运行时对请求返回 JSON-RPC 错误。重置 Token 后旧 `mcp.json` 会被覆盖，桥会读取新配置。

---

## 3. 共享工具层（35 个工具）

工具定义在 `src-tauri/src/tools.rs`，内置助手（经工具网关）与 MCP 的 `tools/list` 使用同一份清单（`visible_tool_defs` 按联网 / 浏览器开关过滤）；写操作复用与 IPC 命令相同的写路径（`Db` 锁 → `BEGIN IMMEDIATE` 事务 → 成功后才替换快照 → 广播 `workspace-changed` 让主窗口即时刷新；失败时快照不动）。下文 34 = 只读 12 + 直接写入 12 + 浏览器操作 6 + 高风险 4。

### 只读（13）

| 工具 | 参数 | 说明 |
| --- | --- | --- |
| `get_today` | 无 | 今日视图（今日日期、待办、待续、今日已完成） |
| `workspace_overview` | 无 | 一次看清工作区：今日待办 / 待续 / 已完成数、未来三天安排数、无日期任务数、最近七天完成数、笔记总数与最近 5 篇、回收站条数（回答「现在整体情况如何」「今日简报」时先调用它） |
| `list_tasks` | `status`（`todo` 默认 / `done` / `all`）、`search`、`planned_from`、`planned_to`、`include_trashed`、`limit`（1–200，默认 50） | 列出任务；按候选任务排序（计划日期优先、再创建时间） |
| `get_task` | `task_id` | 任务详情 + 关联笔记摘要（含回收站中的关联对象） |
| `list_notes` | `search`、`limit`（1–100，默认 20） | 未在回收站笔记摘要 / 搜索片段 |
| `get_note` | `note_id` | 笔记全文（Markdown）+ 关联任务 |
| `get_note_outline` | `note_id` | 笔记标题大纲 `{note_id, title, headings:[{level, text}]}`（§33）：`level` 1–6 对应原始 Markdown 的 `#` 个数（保真）；写 `#h=` 章节链接前先查它，别凭记忆写标题 |
| `list_note_revisions` | `note_id` | 未在回收站笔记的历史版本摘要列表（时间倒序，不含正文） |
| `get_note_revision` | `note_id`、`revision_id` | 某个历史版本的完整标题与正文 |
| `get_plan` | `date`（默认今天）、`mode`（`day` / `week` 默认 `week`） | 计划日 / 周视图 |
| `get_review` | `from`、`to`（默认最近七天） | 回顾三列表与摘要 |
| `web_search`（受联网开关控制） | `query`（最多 300 字）、`count`（1–10，默认 5） | 必应搜索摘要：`{query, source, count, results:[{title,url,snippet}], note}` |
| `web_fetch`（受联网开关控制） | `url`（公开 http/https）、`max_chars`（500–20000，默认 8000） | 读取公开网页正文：`{url, title, text, chars, truncated}`；SSRF 守卫见下 |

### 直接写入（12）

| 工具 | 说明 |
| --- | --- |
| `create_task` | 新建任务（标题、描述可选、计划日期可选） |
| `update_task` | 只修改传入的标题 / 描述 |
| `set_task_status` | 完成 / 重新打开（`done`） |
| `set_task_date` | 改期（`YYYY-MM-DD`）或取消安排（`null`） |
| `create_note` | 新建笔记；可带 `link_task_id` 在单事务里创建并关联 |
| `update_note` | 只修改传入的标题 / 正文；保存前的内容自动留作历史版本 |
| `restore_note_revision` | 恢复笔记到某个历史版本（恢复前的当前内容自动保存为新的历史版本，可再恢复回来） |
| `link_task_note` | 关联已有任务与笔记（幂等） |
| `unlink_task_note` | 解除关联（不删对象） |
| `create_task_linked` | 从笔记新建任务并关联（单事务） |
| `restore_task` / `restore_note` | 从回收站恢复（只清 `deleted_at`） |

### 本机浏览器操作（6，受浏览器开关控制，直接执行）

| 工具 | 参数 | 说明 |
| --- | --- | --- |
| `browser_navigate` | `url`（http/https） | 在助手专用浏览器打开网页，返回标题、最终地址与正文节选 |
| `browser_snapshot` | 无 | 返回当前页面标题 / 地址 / 正文节选（5000 字内）与最多 120 个可见交互元素（带编号 `[n]`） |
| `browser_click` | `index`（1 起） | 点击最近快照中的编号元素，等待页面稳定并识别新标签页 |
| `browser_type` | `index`、`text`（≤2000 字）、`submit`（默认 false） | 填写输入框 / 文本域；`submit=true` 触发表单提交或回车 |
| `browser_scroll` | `direction`（`up`/`down`）、`pages`（1–5，默认 1） | 滚动页面并返回 `scroll_y` / `scroll_height` |
| `browser_close` | 无 | 关闭助手启动的专用浏览器（不影响日常浏览器） |

- 浏览器只启动专用实例（Edge / Chrome 自动探测），独立配置目录 `<dataDir>/agent/browser-profile`，通过 `127.0.0.1` 随机端口 CDP 操作；不读取用户日常浏览器数据，不支持下载 / 文件上传。
- 关闭浏览器开关会立即结束专用浏览器实例并停掉助手进程（下次按新工具清单重启）；关闭联网开关会隐藏 `web_search` / `web_fetch`。
- `web_search` 解析必应结果页（处理 `bing.com/ck/a?u=a1<base64url>` 跳转链接与去重）；调试构建可用 `CHRONOTE_WEB_SEARCH_ENDPOINT` 指向本地 mock。
- `web_fetch` 守卫：仅 `http` / `https`、80 / 443 端口、无用户信息；域名解析后要求所有地址为公网地址（拒绝回环 / 私网 / 链路本地 / 组播 / 未指定 / 广播 / 文档 / CGNAT / IPv6 ULA / IPv4-mapped 等）；连接固定到已校验地址；最多 5 次重定向且逐跳复核；2 MB 响应体上限；仅文本 / HTML；按 charset 解码并转为纯文本。

### 高风险（4，必须经确认卡片）

| 工具 | 说明 | 未确认时 |
| --- | --- | --- |
| `trash_task` / `trash_note` | 移入回收站（只写 `deleted_at`，不删关系） | 不执行，返回「用户拒绝 / 确认超时」 |
| `purge_task` / `purge_note` | 永久删除回收站里的对象及其关联（对象须已在回收站） | 不执行；非回收站对象直接拒绝，不弹卡片 |

> 恢复正常对象属于低风险、可逆操作，直接执行；回收站与永久删除仍遵循产品规则（只改 `deleted_at` / 只删所选对象及其关联）。

### 确认卡片流程

`trash_*` / `purge_*` 执行前，后端在主窗口弹出 sheet（与现有确认面板同一组件，默认焦点在「拒绝」，Esc / 遮罩 = 拒绝）：

- 标题：`助手请求执行操作` 或 `MCP 客户端请求执行操作`；正文写明操作对象与后果；底部标注来源与工具名。
- 用户点「允许」→ 唤醒等待线程执行工具；点「拒绝」/ Esc / 遮罩 → 工具返回错误文本（MCP `isError: true`；内置助手把拒绝结果告诉模型并如实说明未执行）。
- 等待超时 180 秒按拒绝处理，并自动关闭卡片。
- 此确认只保护经 Agent 工具层发起的操作；应用界面自身的移入回收站 / 永久删除面板保持不变。

---

## 4. 存储、备份与隐私

Agent 相关设置全部在既有 `meta` 表中，**不进入完整备份**（S12 起完整备份包含任务、笔记、笔记历史版本、关联与回收站，见技术方案 §7、§19.2）：

| meta 键 | 内容 |
| --- | --- |
| `agent_provider` | `openai` / `anthropic` |
| `agent_base_url` | 模型端点基础地址（默认不落库，按提供方回退默认值） |
| `agent_model` | 模型名 |
| `agent_api_key` | API Key 明文（仅本机库；界面只回显尾号提示） |
| `agent_sessions` | 助手界面展示记录 JSON（多会话：当前会话与各会话的展示消息；模型原始上下文由 rig-memory `DirStore` 按会话保存于数据目录 `agent/sessions/<会话 id>/`）。旧的单会话键 `agent_session` 首次读到时迁移为一个会话 |
| `agent_context_window` | 自定义模型的上下文窗口（tokens，1024–2,000,000）；未设置时为空字符串 |
| `agent_web_enabled` / `agent_browser_enabled` | S13 联网工具 / 浏览器工具开关（`"1"` 开、`"0"` 关；缺省视为开） |
| `mcp_enabled` / `mcp_port` / `mcp_token` | 本地 MCP 开关、端口与 Bearer Token |

数据目录下的 `mcp.json` 含本机端点与 Token，供 stdio 桥读取；停用 MCP 时删除。不要把它或 Token 分享给不可信程序。`agent/` 子目录含助手进程日志、rig 会话日志、scratch 与助手专用浏览器配置 `browser-profile/`（不含模型 API Key）；`chronote-agent` 与工具网关每次启动使用新的 64 位十六进制 Bearer Token，只监听 `127.0.0.1` 随机端口。测试或便携场景可用环境变量 `CHRONOTE_DATA_DIR` 指定独立数据目录（同时影响 `mcp.json` 与 `agent/` 位置），自动化测试一律使用独立临时目录，不触碰 `%LOCALAPPDATA%\com.chronote.app\`。

更完整的威胁模型见 [SECURITY.md](../SECURITY.md)。
