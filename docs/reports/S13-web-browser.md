# S13 验收记录：联网搜索、网页读取与本机浏览器（2026-12-20）

- 范围：所有者希望「增加联网搜索，或者直接操作本机浏览器的能力」（截图为内置助手回复没有联网 / 搜索能力）。为内置助手与共享工具层新增 `web_search`、`web_fetch` 与助手专用 Edge / Chrome 的 `browser_*` 工具，并在 设置 → 助手 增加「联网与浏览器」开关（默认开启，可分别关闭）。
- 结论：**自动化门全过；真机 E2E 三轮通过（Mock 51 / 51、真实必应 + 公网网页 4 / 4、可见窗口浏览器 5 / 5），0 console.error / 0 页面异常；未验项已列明。**
- 状态：随 **v0.2.2** 发布（2026-12-21）。

## 1. 实现摘要

| 层 | 位置 | 内容 |
| --- | --- | --- |
| 联网 / 浏览器模块 | `src-tauri/src/web.rs`（新） | `web_search`（必应 HTML 解析 / `ck/a` 跳转解码 / 去重）、`web_fetch`（SSRF 公网守卫 + DNS pin + 手动重定向逐跳复核 + 2 MB 上限 + charset 解码 + HTML→文本）、`WebRuntime` / `BrowserSession`、Edge / Chrome 探测、专用配置目录启动、CDP WebSocket（`tungstenite`）指令与 `Runtime.evaluate`、7 项单测 |
| 状态与生命周期 | `src-tauri/src/state.rs`、`lib.rs` | `AppState.web: Mutex<WebRuntime>`；主窗口销毁时 `web::shutdown`（`taskkill /T /F` 回收专用浏览器） |
| 设置与开关 | `src-tauri/src/agent.rs`、`lib.rs` | `meta.agent_web_enabled` / `agent_browser_enabled`（默认开）；`AgentSettingsView` 增加 `web_enabled` / `browser_enabled` / `browser_available`；新命令 `agent_tools_set(web_enabled, browser_enabled)`：写设置、关闭浏览器开关时 `web::close_browser`、`restart_on_settings_changed(false)` 停旧助手进程（保留会话）、广播 `agent-settings-changed` |
| 工具层与可见性 | `src-tauri/src/tools.rs`、`agent_process.rs`、`mcp.rs`、`crates/chronote-agent/src/prompt.rs` | 新增 8 个工具（总数 25 → 33）；`visible_tool_defs(state)` 按开关过滤，网关 `GET /tools` 与 MCP `tools/list` 使用；`execute_tool` 分发前二次校验开关并返回明确错误；系统提示新增联网 / 浏览器使用规则 10 / 11；提示词测试断言 |
| 前端设置 UI | `ui/src/settings/SettingsApp.tsx`、`contract.ts`、`ipc.ts`、`ui/tests/unit/contract.test.mjs` | 设置 · 助手「联网与浏览器」卡片（`data-card="agent-tools"`）：两个 `.update-auto` 复选行（`web-enabled` / `browser-enabled`，浏览器未检测到则禁用）、状态行 `agent-tools-status`、保存提示「已保存联网与浏览器设置」；模型卡 / 关于页数据说明同步；`AgentSettings` 字段与契约测试更新；`ipc.agentToolsSet` |
| 会话清理修正 | `src-tauri/src/agent_process.rs` | `remove_agent_sessions` 只删除 `<dataDir>/agent/sessions/`（此前删整个 `agent/`），并在 Windows 句柄晚释放时最多重试 8 × 100 ms；保留日志与 `agent/browser-profile/` |
| 依赖 | 根 `Cargo.toml`、`src-tauri/Cargo.toml`、`Cargo.lock` | 根 `[workspace.dependencies]` 新增 `regex = "1"`、`encoding_rs = "0.8"`、`tungstenite = "0.29"`、`base64 = "0.22"`；成员只写 `{ workspace = true }` |
| 文档 | `docs/technical-design-v0.1.md` §20、`docs/ui-design-v0.3.md` S13 节、`docs/agent-integration.md`、`SECURITY.md`、`README.md`、`AGENTS.md` | 设计、界面、工具说明、安全边界与状态同步 |

### 关键设计决策

- **联网工具默认开、可关**：配置模型并发送消息后助手即可 `web_search` / `web_fetch`；两个开关在 设置 → 助手 中随时切换。关闭后网关 / MCP 清单不返回对应工具，`execute_tool` 也会拒绝绕过清单的调用；浏览器开关关闭会立即结束专用浏览器实例并停掉助手进程（下次按新清单重启，rig 会话保留）。
- **搜索免密钥**：`web_search` 直接请求必应结果页并解析 `li.b_algo` 块（标题 / 链接 / 首段摘要），解码 `bing.com/ck/a?u=a1<base64url>` 跳转，去重后返回最多 10 条；不引入搜索 API Key，不向第三方额外发送本地数据（仅搜索关键词）。
- **`web_fetch` SSRF 守卫**：只允许 `http` / `https`、80 / 443、无用户信息；域名解析后要求所有地址为公网地址（拒绝回环 / 私网 / 链路本地 / 组播 / 未指定 / 广播 / 文档 / CGNAT / IPv6 ULA、链路本地、IPv4-mapped 私网）；解析地址用 `.resolve(host, addr)` 固定到连接；手动跟随最多 5 次重定向并逐跳重新校验；2 MB 响应体上限；只接受文本 / HTML；无正文时提示改用浏览器。
- **浏览器隔离与默认可见**：只启动助手专用实例，配置目录 `<dataDir>/agent/browser-profile`，不复用用户日常浏览器配置、不读取其登录态 / 书签；默认显示窗口（`--window-size=1280,900`），仅调试构建支持 `CHRONOTE_BROWSER_HEADLESS=1` 无头模式；`CHRONOTE_WEB_SEARCH_ENDPOINT` 与 `CHRONOTE_BROWSER_PATH` 同样仅调试构建生效。
- **代理规则**：外联 `web_search` / `web_fetch` 用 reqwest 默认策略（跟随系统 / 环境代理，与更新器 / 模型请求一致）；本机回环的 `/json/version`、`/json/list`、`/json/new` 与 CDP 连接显式 `.no_proxy()`；`ui/src` 保持零网络。
- **浏览器动作实现**：`browser_snapshot` 在页面内收集最多 120 个可见交互元素并写入 `data-chronote-idx` 编号；`browser_click` / `browser_type` 通过编号查找元素；`browser_type` 用原生 value setter + `input/change` 事件兼容受控组件，`submit=true` 时 `form.requestSubmit()` 或回车；点击 / 提交后若出现新页面目标则切换 `target_id`。

## 2. 自动化测试与门禁

- `src-tauri` 单测：**17 项通过**。其中 `web::tests` 7 项：HTML→文本 / 标题 / 实体、数字与未知实体、必应结果解析（去重 / limit）、本机与私网地址守卫、浏览器 URL 校验、必应 `ck/a` 链接与实体解码、`parse_bing_results`；`tools::tests` 断言工具定义唯一、33 个工具、全部名称存在（含 8 个新增）；`agent` / `updater` / `mcp` 等既有测试通过。
- `chronote-agent`：8 项通过（`prompt_contains_date_and_harness_rules` 新增断言 `web_search` / `browser_navigate`）。
- 全 workspace：**149 通过 + 1 忽略**（storage 的 release 性能探针保持忽略）。
- 前端：`npm --prefix ui run check` **62 项通过**（`AgentSettings` 字段集合更新含 `web_enabled` / `browser_enabled` / `browser_available`）；`npm --prefix ui run build` 通过。
- 门禁：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`bash scripts/structure-guards.sh` 全部通过。
- 调试构建：`cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2` 成功（debug `chronote.exe` + `chronote-agent.exe`）。

## 3. 真机 E2E（debug exe + 临时 `CHRONOTE_DATA_DIR` + WebView2 CDP）

环境：Windows 11 x64；debug 应用壳与同目录 `chronote-agent.exe`；`CHRONOTE_DATA_DIR` 指向系统临时目录下的独立目录（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\`）；本地 Node mock 服务（测试站点 127.0.0.1:18443、mock 搜索端点 18444、mock OpenAI Chat Completions SSE 模型 18445）；WebView2 远程调试端口 9333；临时脚本不入库，结束后已清理。

### 3.1 Mock 全流程：51 / 51 PASS

- 历史版本 UI 部分（13 项）见 `docs/reports/S12-note-revisions.md` §3。
- 设置 / MCP / 工具可见性（12 项）：启用 MCP（端口 3941）返回 `http://127.0.0.1:3941/mcp` 与 64 位 Token；默认 `web_enabled=true`、`browser_enabled=true`、`browser_available=Microsoft Edge`；`tools/list` 33 个（含 8 个新增）；关闭联网 → 31 个（隐藏 `web_search` / `web_fetch`，调用被拒「联网工具已在 设置 → 助手 中关闭…」）；再关闭浏览器 → 25 个（无 `browser_*`，调用被拒「浏览器工具已在 设置 → 助手 中关闭…」）；重开两者 → 33 个；重开浏览器后快照地址为 `about:blank`（说明关闭开关时旧实例已被结束、重新开启启动新实例）。
- 设置窗口界面（5 项）：设置 · 助手页出现「联网与浏览器」卡片与两项说明；`web-enabled` / `browser-enabled` 默认勾选；点击 `web-enabled` 后复选框更新、顶部提示「已保存联网与浏览器设置」；点击 `browser-enabled` 后同样保存。
- 联网工具（8 项）：mock 搜索端点返回 2 条结果，标题 / 链接 / 摘要与实体解码正确（`杭州今冬初雪 & 雪况`、`https://example.com/news/snow`、`今天杭州出现降雪，部分山区积雪明显。`），`ck/a` 跳转解码为 `https://example.com/news/second`；`web_fetch` 拒绝 `http://127.0.0.1/page1`（「只能读取公开互联网地址」）、`http://169.254.169.254/...`（同上）、非 80/443 端口（「只允许访问 80 / 443 端口」）、`file:///C:/Windows/win.ini`（「只能读取 http / https 网页」）；`web_fetch` 读取 `https://example.com/` 得到 title `Example Domain`、正文 171 字符且 `truncated=false`；MCP 调用参数校验错误如实返回 `isError`。
- 浏览器工具（9 项，`CHRONOTE_BROWSER_HEADLESS=1`）：`browser_navigate http://127.0.0.1:18443/page1` 返回标题「测试首页」与正文节选；`browser_snapshot` 返回 4 个编号元素 `[1] input:text "输入关键词"`、`[2] button "提交查询"`、`[3] button "切换文字"`、`[4] link "下一页" -> .../page2`；`browser_type(index=1, "杭州雪", submit=true)` 返回 `typed=true, submitted=true`，页面跳转 `/result?q=%E6%9D%AD%E5%B7%9E%E9%9B%AA`、标题「结果页」，快照正文含「结果：杭州雪」；`browser_scroll(direction=down, pages=2)` 返回 `scroll_y=1368, scroll_height=4777`；按快照链接编号 `browser_click` 跳转到「第二页」；`browser_navigate file:///...` 被拒（「只能打开 http / https 网页」）；流程末尾 `browser_close` 成功。
- 助手端到端（7 项）：保存 mock 模型配置（OpenAI 兼容 `http://127.0.0.1:18445/v1`，模型 `mock-model`）；在助手页输入「帮我联网搜索杭州今天的雪况」并点击发送；mock 模型首轮请求携带 **33 个工具**（含 `web_search` / `browser_navigate`），流式返回 `web_search` 工具调用（`{"query":"杭州 雪 今天"}`）；工具经回环网关执行并写入历史版本兼容的 mock 搜索解析结果；模型第二轮请求的工具结果含「杭州今冬初雪」；助手页展示 `web_search` 工具轨迹与最终回复「搜索完成：找到杭州降雪相关结果（杭州今冬初雪）。」；随后清空会话、关闭联网开关再发送消息：mock 模型请求工具数为 **31**（无 `web_search`），回复 `NO_WEB_TOOL` 表明模型已看不到联网工具。
- 窗口健康（2 项）：主窗口与设置窗口 0 个 `Runtime.exceptionThrown` / `console.error`。
- 合计：13 + 12 + 8 + 9 + 7 + 2 = 51 项。

### 3.2 真实必应 + 公网网页：4 / 4 PASS

不设置 `CHRONOTE_WEB_SEARCH_ENDPOINT`，经真实系统代理访问：

- `web_search("杭州 今天 天气 雪", count=5)` 返回真实必应结果（首两条为「杭州市_百度百科」与「杭州市人民政府门户网站」，均为 `https://` 链接，附中文摘要），`count >= 1` 且全部结果含标题 / 链接 / 摘要。
- `web_fetch("https://example.com/", max_chars=1000)` 返回 `title="Example Domain"`、正文含域名说明（171 字符）。
- 主窗口 0 个未捕获异常 / `console.error`。

### 3.3 可见窗口模式：5 / 5 PASS

不设置 `CHRONOTE_BROWSER_HEADLESS`，默认可见窗口：

- `browser_navigate` 打开本地测试页「测试首页」成功。
- PowerShell 枚举 Edge 进程窗口标题匹配到「测试首页 - 用户配置 1 - Microsoft Edge」（说明专用浏览器以可见窗口启动，标题为测试页标题；临时配置目录来自临时 `CHRONOTE_DATA_DIR`）。
- `browser_close` 返回 `closed=true` 并关闭窗口。
- 主窗口 0 个未捕获异常 / `console.error`。

### 3.4 本轮顺带修复

- E2E 中发现 `agent_clear_session` 偶发报「清理助手会话目录失败：另一个程序正在使用此文件」：原 `remove_agent_sessions` 删除整个 `<dataDir>/agent/`，与仍在关闭中的日志写入句柄冲突，也会误删 S13 新增的 `browser-profile/`。已改为只删除 `<dataDir>/agent/sessions/` 并短暂重试（8 × 100 ms）；修复后清空会话与关闭联网后的二次发送断言通过。相关文档（§18.2 / §18.4、agent-integration、SECURITY）已同步为只删 `sessions/`。

## 4. 未验与限制

- **真实模型端点 + 实时必应 / 浏览器联调**：E2E 中模型走本地 mock SSE，真实必应 / 公网读取 / 浏览器走 MCP 直调；未使用真实厂商模型完成「用户提问 → 模型决定调用 web_search / browser_* → 基于真实结果回答」的完整链路。真实模型端点在线调用沿用 S11 未验项。
- **Chrome 路径**：本机同时检测顺序命中的是 Microsoft Edge（`browser_available=Microsoft Edge`），`chrome.exe` 探测分支与 Chrome 下的 CDP 行为未单独验证。
- **新标签页自动切换**：代码在点击 / 提交后检测新增 `page` 目标并切换 `target_id`（`new_tab: true`），但本轮测试页的链接为同页跳转，`target=_blank` / `window.open` 场景未在 E2E 中验证。
- **复杂站点**：登录态（专用配置无用户 Cookie，属设计边界）、CAPTCHA、复杂单页应用、iframe / Shadow DOM、文件上传与下载（未实现）、跨域限制等真实站点交互未验证；测试页仅为本地静态表单与链接。
- **错误与超时路径**：DNS 失败、证书错误、代理故障、搜索页结构变化、浏览器启动超时等未在 E2E 中逐一注入验证（部分由单元测试 / 代码路径覆盖）；`web_search` 解析依赖必应当前 HTML 结构，若必应改版可能返回空结果（会给出 `note` 提示）。
- **release 构建 / 安装包**：未重新构建 release 或 NSIS 安装包，未在安装版复测 S13；`CHRONOTE_WEB_SEARCH_ENDPOINT` / `CHRONOTE_BROWSER_HEADLESS` / `CHRONOTE_BROWSER_PATH` 仅 debug 构建生效（release 固定必应、默认可见窗口）；S13 在 release 下的系统代理行为复用既有 reqwest `system-proxy` 配置但未复测。
- **性能与体积**：首次启动专用浏览器约需 1–3 秒（等待 CDP 端口，上限 25 秒）；每次浏览器调用为该次操作建立一次 CDP WebSocket；`browser-profile` 会随使用增长，未做自动清理；`web_fetch` 2 MB 截断 / 5 跳上限未做大响应实测。
- **安全边界**：`web_search` / `web_fetch` 的 SSRF 守卫基于解析时 DNS（固定到解析结果）并拒绝非公网地址；未覆盖系统 hosts 被篡改、代理自身访问内网等本机环境风险。网页内容属于不可信输入，可能包含针对模型的提示词注入；系统提示要求不编造并引用来源，但未做内容级过滤。浏览器工具与联网工具由同一组开关控制、默认开启（用户可关闭），关闭后 MCP 与内置助手同时生效。
- **截图**：S13 未采集界面截图；窄窗口设置页布局未走查；未用第三方 MCP 客户端（如桌面 MCP 宿主）实际调用 web / browser 工具（仅在 E2E 中以 Node HTTP 调 MCP 端点与 `chronote-agent.exe` 真实链路验证）。

## 5. 追加：v0.2.2 发布记录与解包版冒烟（2026-12-21）

本节追加于 §4 之后，不改写上文历史结论。

- **提交与 tag**：`main` 提交 `585e37f`（`feat: S12 笔记历史版本与 S13 联网/浏览器工具（v0.2.2）`，47 个文件新增 / 修改，含三处版本号与 `Cargo.lock` / `ui/package-lock.json` 升到 `0.2.2`）已推送；附注 tag `v0.2.2` 指向 `585e37f`。
- **流水线**：
  - `main` CI run `50690017575`：**success**（Windows checks：前端检查 / 构建、fmt、clippy、全量 Rust 测试、结构守卫、构建双 exe）。
  - Release workflow run `50690027641`：**success**（全部步骤 success：前端检查 / 构建、`verify-release-version` 0.2.2、fmt / clippy / 全量测试、结构守卫、签名 NSIS 构建、`Prepare latest.json`、`Publish GitHub Release`；2026-12-20T23:04:18Z 完成）。
- **发布结果**：GitHub Release [v0.2.2](https://github.com/lomehong/Chronote/releases/tag/v0.2.2) 已发布，正式版（非 draft / prerelease），发布时间 `2026-12-20T23:03:30Z`（本地 2026-12-21 07:03）。资产 3 个：
  - `Chronote_0.2.2_x64-setup.exe` — 15,525,501 字节（SHA-256 `166cc6f96e682e176f23119dac979ad6eeabd4f62c58c0b6786c6660054aefa8`）；
  - `Chronote_0.2.2_x64-setup.exe.sig` — 436 字节（SHA-256 `a3c70b777b36552ae985297523c98beac825b79e8bbc3d804d2af2759af4a0b3`）；
  - `latest.json` — 717 字节（SHA-256 `bdd649c5ec8c6504a2925d63b0875e60d4563d56ae69ae8e36bb7953b1582e15`）。
- **清单与签名核对**（经 GitHub API 资产端点取回内容）：
  - `latest.json`：`version = "0.2.2"`，`platforms.windows-x86_64.url` 指向 `https://github.com/lomehong/Chronote/releases/download/v0.2.2/Chronote_0.2.2_x64-setup.exe`，`signature` 与 `.sig` 内容逐字符一致；GitHub `/releases/latest` 解析到 `v0.2.2`，经系统代理访问公开端点 `/releases/latest/download/latest.json` 返回同一清单；
  - 下载的三个资产 SHA-256 与 GitHub API 资产摘要一致；用 `src-tauri/tauri.conf.json` 内置 minisign 公钥验签 `verified = true`（签名算法 `ED` 预哈希，密钥 ID `31D14319E7D12CDF` 一致，受信注释含 `file:Chronote_0.2.2_x64-setup.exe`、`version:0.2.2`）；
  - `7z x` 解包确认安装包含 `chronote.exe`（22,567,936 字节）与 `chronote-agent.exe`（33,878,528 字节）。
- **安装包解包版真机冒烟（15 / 15 PASS）**：用从 Release 下载并已校验的安装包解压出的 release 双 exe，在临时 `CHRONOTE_DATA_DIR`、WebView2 CDP 下运行（**不使用** debug-only 环境变量：真实必应、默认可见浏览器、mock OpenAI SSE 模型仅作助手推理端点）：
  1. 启动版本 `app_version = 0.2.2`、`schema_version = 2`；
  2. S12：历史版本入口 / 宽弹层 / 预览切换 / 恢复 / 新历史（第三版 → 第二版 → 第一版）；
  3. 设置默认 `web_enabled=true`、`browser_enabled=true`、`browser_available=Microsoft Edge`；
  4. MCP `tools/list` 33 个（含 `web_search` / `browser_navigate` 等）；
  5. `web_search("杭州 今天 天气", 3)` 经真实必应返回结果（首条为杭州天气预报页面，含标题 / 链接 / 摘要）；
  6. `web_fetch("https://example.com/")` 读取成功（title `Example Domain`）；`web_fetch("http://127.0.0.1/page1")` 被拒（「只能读取公开互联网地址」）；
  7. 默认可见 Edge 窗口打开本地测试页「发布版测试页」，PowerShell 窗口标题匹配 `发布版测试页 - 用户配置 1 - Microsoft Edge`；`browser_snapshot` 返回编号元素（`[1] input:text "输入关键词"` 等）；`browser_close` 关闭成功；
  8. 助手页配置 mock 模型后发送「查一下杭州今天的天气」：mock 首轮请求携带 33 个工具 → 流式 `web_search` 工具调用 → 真实必应结果经回环网关回传模型（tool 消息含 `"source":"Bing"`）→ 最终回复「搜索完成：已获得真实必应结果。」；关闭联网开关后 `tools/list` 为 31；主窗口 0 未捕获异常 / `console.error`。
- **仍未验**：`v0.2.1 → v0.2.2` 的真实在线升级全链路（检查 → 下载 → 验签通过 → 保存协调 → passive NSIS 安装 → 重启后版本变化）；实际 NSIS 安装向导与覆盖安装重启；真实厂商模型端点在线调用；§4 列出的 Chrome 路径、新标签页自动切换、复杂站点（登录 / CAPTCHA / SPA / 下载上传）等场景。

## 6. 追加：Chrome 路径与新标签页切换验证（2026-12-21）

本节追加于 §5 之后，不改写上文历史结论；关闭 §4 / §5 中「Chrome 路径」与「点击 / 提交打开新标签页的自动切换」两项未验（debug 构建验证；release 安装版未单独复测 Chrome）。

- 环境：Windows 11 x64；重新构建的 debug 0.2.2 `chronote.exe` + `chronote-agent.exe`；`CHRONOTE_BROWSER_PATH = C:\Program Files\Google\Chrome\Application\chrome.exe`（Google Chrome 159.0.8154.60）；临时 `CHRONOTE_DATA_DIR`；WebView2 CDP；本地测试站点（127.0.0.1:18456）；**13 / 13 断言通过**。
- 设置视图 `browser_available` 返回「本机浏览器」（环境变量指定路径的显示名），`browser_enabled = true`。
- `browser_navigate` 打开测试首页「新标签页测试首页」；PowerShell 枚举到可见 Chrome 窗口标题 `新标签页测试首页 - Google Chrome`。
- `browser_snapshot` 返回 3 个编号元素：`[1] link "新标签页链接" -> .../page2`、`[2] input:text "关键词"`、`[3] button "新标签提交"`。
- 点击 `target="_blank"` 链接：`browser_click` 返回 `clicked=true, new_tab=true`；随后 `browser_snapshot` 标题为「第二页」、地址以 `/page2` 结尾，说明 `target_id` 已切换到新标签页。
- 重新打开首页后 `browser_type(index=2, "杭州雪", submit=true)` 提交 `target="_blank"` 表单：返回 `typed=true, submitted=true, new_tab=true`；随后快照标题为「结果页」、地址含 `/result?q=`，正文含「结果：杭州雪」；Chrome 窗口标题 `结果页 - Google Chrome`。
- `browser_close` 返回 `closed=true`；主窗口 0 未捕获异常 / `console.error`。
## 7. 追加：旧会话里助手沿用「没有联网能力」（2026-12-22，所有者反馈）

- 现象：v0.2.3 正式安装版（12/21 22:38 由应用内更新装上）上，所有者在 12/20 开始的对话里再次要求联网搜索，助手回答没有 `web_search` / `web_fetch`，只能操作本机任务和笔记。
- 取证（只读真实数据目录，不改任何文件）：`agent/agent.log`「已注册 33 个工具」；效果日志中 12/22 07:06 的模型请求 `tools` 为 33 个（含联网与浏览器工具），历史完整（输入 8,691 token）；该回复的 reasoning 为「The user repeats the request. I still have no web search tool in my tool list」。即工具已下发，模型沿用了旧对话里的自我否定。
- 修复：见技术方案 §22.2——能力感知的系统提示词、工具清单变化时向旧会话注入提示、否认联网时的兜底纠正；助手页在「重新回答：」时清掉流式草稿；清空对话一并删除 `tools-seen.txt`。
- 验证（debug 双 exe、临时数据目录、mock 模型 SSE、mock 搜索端点；为不干扰正在运行的已安装实例，测试构建用了临时应用标识符）：
  - 单测：`chronote-agent` 9 → **14 项**（能力推断、联网开 / 关两种提示词、提示文案的增减与刷新、否认检测）。
  - e2e **21 / 21**：联网关闭时开始的旧会话 → 开启后下一条消息的工具清单为 33 个、系统提示词声明联网可用、注入且只注入一条能力变化提示并排在用户消息之前、`web_search` 被调用并给出最终回答、`tools-seen.txt` 落盘；模型再次否认 → 纠正提示进入对话、`web_search` 被调用、最终记录不含那条错误回答；关闭联网 → 只调用一次模型（不纠正）、注入「已关闭」提示、如实说明的回复保留；清空对话 → 记录一并删除，新会话不再注入。
  - 真实必应 **3 / 3**：mock 模型调用 `web_search("杭州 雪", count=3)`，经系统代理拿到 3 条结果并回传模型。
  - 全量门：Rust **158 通过 + 2 忽略**、前端 **69 项**、fmt / clippy / 结构守卫 / UI 构建通过。
- 未验：所有者使用的真实模型（deepseek-v4.1-flash-1214）在注入提示与纠正后的实际表现——本次只能用 mock 模型验证管线；真实数据目录只读取了日志的结构、工具名与那一条回复的 reasoning，没有用所有者的 API Key 发请求。代码未提交、未发版。
- 不等新版也能用的办法：在当前 v0.2.3 里点「清空对话」开一段新会话——新会话没有旧的否定回答，系统提示词与工具清单都是新的。
- 随 **v0.2.4** 发布（2026-12-22；提交 `90196db`，Release 资产校验见 `docs/reports/system-tray-2026-12-22.md` §7）。装上后，之前那段旧对话的下一条消息之前会自动注入能力变化提示；稳妥起见仍可先「清空对话」。
