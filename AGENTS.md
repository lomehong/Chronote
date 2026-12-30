# AGENTS.md

本文件给在这个仓库里工作的 AI Agent 使用。进入子目录前先读本文件；子目录若有更具体的 `AGENTS.md`，以子目录为准。

## 1. 项目速览

- **产品**：`时简 Chronote` —— 单人、本地优先的桌面任务与笔记应用（任务 ↔ 笔记多对多关联、今日 / 任务 / 计划 / 笔记 / 回顾、回收站、完整备份与恢复）；数据保存在本机；另有所有者批准的扩展：S9「Agent 结合」（内置助手 + 本地 MCP，需用户主动配置 / 启用；见 `docs/agent-integration.md`）、S10「在线升级」（默认开启，启动后自动检查 GitHub Releases 公开端点并自动下载签名校验安装；可在 设置 → 更新 关闭；见 `docs/release-update.md`）与 S11「rig-harness 助手运行时」（内置助手跑在独立 headless 进程 `chronote-agent.exe`，见 `docs/technical-design-v0.1.md` §18）、S12「笔记历史版本」（每次保存自动把旧内容留作历史版本，每篇最多 50 版，笔记工具栏「历史版本」弹层可预览 / 恢复，备份 v2 含历史版本并兼容 v1；见 §19）与 S13「联网搜索与本机浏览器」（内置助手与 MCP 共享 `web_search` / `web_fetch` 与助手专用 Edge / Chrome 的 `browser_*` 工具，设置 → 助手 可分别关闭；见 §20），以及所有者要求的「系统托盘」（主窗口关闭按钮默认收进托盘、右键菜单 显示主窗口 / 新建任务 / 前往 / 设置 / 退出，设置 → 常规 可关；见 §23）。`v0.2.6` 发布（2026-12-25）：清账与稳与地基（在线升级的退出收尾、应用日志与崩溃记录、每日本地快照、诊断信息导出、修饰键快捷键；技术方案 §24 / §25）。`v0.2.5` 发布（2026-12-22）：修复托盘右键菜单把应用卡死（菜单改为应用自己的窗口）与助手回合内不实时显示（`v0.2.4` 发布于 2026-12-22：系统托盘与菜单、笔记默认进预览、助手联网能力的会话一致性；`v0.2.3` 发布于 2026-12-21：性能优化 P0～P6 与中文字体单文件根因修复、关于页去掉「（首版）」；`v0.2.2` 发布于 2026-12-21，包含 S12 笔记历史版本与 S13 联网搜索 / 本机浏览器；`v0.2.1` 发布于 2026-12-20）。两批（v0.2.6）的细节见 §7 表末两行与 `docs/reports/cleanup-foundation-2026-12-24.md`。v0.2.7 发布（2026-12-25）：所有者批准的第三批「效率入口」——GFM 表格渲染、任务搜索扩到描述、笔记导出为 Markdown（单篇 / 全部）、命令面板（Ctrl+K）与快速捕获（全局热键 `Ctrl+Shift+Space` + 独立小窗，设置 → 常规 可改可关）；见 `docs/technical-design-v0.1.md` §26、`docs/ui-design-v0.3.md` S20 与 `docs/reports/efficiency-2026-12-25.md`。v0.2.8 发布（2026-12-26）：设置「更新」并入「关于」并收敛为极简更新入口；见 `docs/reports/settings-about-merge-2026-12-26.md`。v0.2.9 发布（2026-12-26）：所有者批准的第四批「助手真正可用 + 对话交互完善」——rig 0.47.2、国产模型预设、上下文窗口与压缩时机、停止回合与耗时、重新生成、回复受限 Markdown 渲染、消息复制、接近上限提醒、工具行可展开、对话导出、多会话（换模型不清空对话）、`workspace_overview` 工具与场景入口；**真实模型联调门发布时未过（记录在案）**；见 `docs/technical-design-v0.1.md` §27、`docs/ui-design-v0.3.md` S22 与 `docs/reports/assistant-usability-2026-12-26.md`。v0.2.10 发布（2026-12-27）：所有者要求的助手页重设计——对话按文档排（用户气泡 + 无气泡的回答）、工具调用收成过程线（人话摘要 → 步骤 → 按形状排的明细）、工具栏收成两个菜单、两段式错误（界面 S23 / 技术方案 §28，`docs/reports/agent-page-redesign-2026-12-27.md`）。「从印象笔记导入」（2026-12-27，所有者要求，v0.2.11 发布）：设置 → 数据管理里选印象笔记 / Evernote 导出的 .enex 导入笔记——保留原时间、笔记本与标签记在正文末尾、图片附件不导入（技术方案 §29、界面 S24，`docs/reports/evernote-import-2026-12-27.md`）。另有同卡片里的「用 Token 导入…」（所有者要求，v0.2.11 发布）：用印象笔记的开发者 Token 经官方接口只读导入账号里的笔记，Token 不保存（技术方案 §30、界面 S25，`docs/reports/evernote-account-import-2026-12-27.md`）。「笔记本与标签」（2026-12-29，所有者要求，v0.3.0 发布）：笔记从平铺列表变成「笔记本 → 笔记」的一级结构，每篇笔记可贴多个标签、有标签管理；两条导入入口不再写页脚、直接进结构，存量已导入笔记在升级打开时自动从页脚迁移（页脚文字消失、原文链接保留）；数据库 schema v2 → v3、备份格式 v3（技术方案 §31、界面 S26，`docs/reports/notebooks-tags-2026-12-29.md`）。「回答里的笔记链接」（2026-12-30，所有者要求，v0.4.0 发布）：助手回答里提到的笔记是可点的链接，点击跳到对应笔记并可定位到章节 / 某句原文（技术方案 §32、界面 S27，`docs/reports/note-links-2026-12-30.md`）。
- **形态**：Tauri 2 桌面应用（Windows 10 / 11 x64，WebView2，NSIS 安装包）。
- **技术栈**：Rust workspace（`chronote-core` 纯领域逻辑 / `chronote-storage` SQLite / `chronote-markdown` 受限 Markdown / `chronote-agent` rig-harness headless 助手进程）+ `src-tauri` 应用壳 + `ui/`（React 19 + TypeScript + Vite，npm）。Rust 工具链 1.98.1（`rust-toolchain.toml`；rig-harness 0.47.2 要求 ≥ 1.97.1）。
- **数据目录**：`%LOCALAPPDATA%\com.chronote.app\`（`chronote.db`，WAL，schema v2 含 `note_revisions`；`agent/` 下是助手进程日志、rig 会话 `sessions/` 与助手专用浏览器配置 `browser-profile/`；`logs/app.log` 是应用日志；`backups/chronote-auto-*.json` 是每日本地快照，保留最近 7 份）。**不要**改、删、清空真实用户数据目录（测试一律用临时目录或内存库）。
- **界面**：macOS 风格、系统蓝强调色、深浅两套主题；取值以 `docs/ui-design-v0.3.md` 为准。

## 2. 权威文档

1. `docs/product-design-v0.1.md` —— 需求权威（功能、规则 5.x～8.x、验收 AC-01～AC-38）。**不直接修改**；差异与意见走评审。
2. `docs/technical-design-v0.1.md` —— 实现级设计：分层、数据模型、事务边界、IPC 契约、测试矩阵、切片。
3. `docs/ui-design-v0.3.md` —— 界面权威（令牌、字阶、布局、控件、主题、动效）。v0.1 / v0.2 已作废，只作历史。
4. `原型/chronote-主界面.html` —— 单文件视觉原型（评审用，不是产品代码）。
5. `docs/reports/` —— 各切片的验收记录，**只追加，不改写历史结论**；没验的写「未验」。

## 3. 常用命令

在仓库根目录执行（前端命令也可在 `ui/` 目录里执行；使用 npm，不要用 pnpm）。

```bash
# 全量门（按序，cargo 不并行）
cargo fmt --all --check
cargo clippy --workspace --all-targets --jobs 2 -- -D warnings
cargo test --workspace --jobs 2
bash scripts/structure-guards.sh
npm --prefix ui run check      # tsc --noEmit + eslint + node --test
npm --prefix ui run build

# 字体 / 图标资源（只改样式直接跑；改了 ui/package.json 里的字体版本要加 --regen-noto，需要 Python + fontTools + brotli）
node scripts/gen-fonts.mjs [--regen-noto]   # → ui/public/fonts/* + ui/src/styles/fonts.css
node scripts/gen-app-icon.mjs  # → src-tauri/icons/app-icon.png，再 npx tauri icon 生成各尺寸

# 构建助手进程与应用壳（内嵌 ui/dist；本机 cargo target 目录由 ~/.cargo/config.toml 指向 F:\cargo-target——2026-12-22 从 C: 挪过来，C: 空间满了）
npm --prefix ui run build
cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2

# UI 性能冒烟（debug 构建写种子 + release 构建经 WebView2 CDP 测 p95，只用临时数据目录）；
# 需先构建 debug 与 release 两套双 exe，不要和其它 cargo 命令并行。预算未达标时退出码为 1。
# 本地的 release 产物只在 CI 上构建过，第一次要先全量编译（很久）：
#   cargo build -p chronote-agent -p chronote --release --features chronote/custom-protocol --jobs 2
# debug 那一份必须是 custom-protocol 构建（cargo test 会把它换成不带前端的）。
node scripts/perf-ui-smoke.mjs

# 发布资产验证（先 gh release download vX.Y.Z --dir <空目录>；校验签名 / latest.json / 安装包内容）
node scripts/verify-release.mjs X.Y.Z <空目录>

# 搜索数据量探针（P7 FTS5 的证据门控；release 构建，手动运行）
cargo test --release -p chronote-storage --jobs 2 perf_probe_note_search -- --ignored --nocapture

# 解包版冒烟（发布检查单第 4 节；需要 7-Zip；先退出已安装的 Chronote——应用是单实例，否则被挡掉）
node scripts/unpacked-smoke.mjs --installer <Chronote_X.Y.Z_x64-setup.exe>

# 发布前：逐项过 docs/release-checklist.md——含所有者必须亲手确认的壳层交互，任何一项没确认就不打 tag；
# 另外 release 配置再 lint 一次（cargo clippy -p chronote --release --jobs 2 -- -D warnings，有些告警只在关闭 debug_assertions 时出现）
```

### Cargo 资源红线（必须遵守）

开发机曾因 cargo 高并发导致整机冻结并需强制重启：

- 所有会编译的 cargo 命令**显式加 `--jobs 2`**。
- **不并行跑两个 cargo 命令**；不在跑 cargo 的同时跑大型前端构建。
- 不随手 `cargo clean`。
- 只跑需要的包（`-p chronote-core` 等），尽量不无谓全量重编。

## 4. 架构与依赖方向

```text
ui ──IPC──▶ src-tauri ──▶ chronote-storage ──▶ chronote-core
                │                                   ▲
                ├────▶ chronote-markdown            └─（core 不依赖任何本仓 crate）
                │  本机回环（127.0.0.1 + Bearer Token）：工具网关 / 事件
                ▼
        chronote-agent.exe（rig-harness headless，不依赖 Tauri / 不直接访问 SQLite）
```

- 只能自上而下依赖，不得反向或跨层。
- **口径只有一处权威**：哪些对象进哪个列表、怎么排，全部在 `chronote-core` 的投影函数（`views::*`、`sort`）。前端不做业务判定，SQL 不重复写口径（笔记正文 `LIKE` 搜索是唯一例外）。
- 时间通过 `chronote_core::clock::Clock` 注入（`SystemClock` / 测试用 `FixedClock`）；投影是「快照 + 参数 + 今天」的纯函数。
- 写路径：每个写方法一个 `BEGIN IMMEDIATE` 事务；提交成功后才重建快照（`RwLock` 整体替换）；失败时快照不动。`chronote-storage` 的写方法接收调用方传入的 UTC 时间戳（`clock.stamp()` 格式，毫秒精度、`Z` 结尾）。
- IPC：`ui/src/shared/contract.ts` 手工镜像 Rust 的 serde 类型；`fixtures/contract/*.json` 由 `chronote-core` 的 `tests/contract.rs` 产出/比对（`UPDATE_FIXTURES=1 cargo test -p chronote-core --jobs 2 --test contract` 更新），`ui/tests/unit/contract.test.mjs` 比对。
- **网络代理**：外联 HTTP（更新器、助手连通性测试、模型请求、S13 的 `web_search` / `web_fetch`）必须跟随系统代理——根 `Cargo.toml` 的 reqwest 显式启用 `system-proxy` feature（reqwest 0.13 起为可选；漏开即无视 Windows 系统代理直连，v0.1.0～v0.2.0 升级失败的根因）；访问 `127.0.0.1` 的回环客户端（助手网关、模型 localhost、MCP 桥、浏览器 CDP 与 `/json/*` 探测）一律显式 `.no_proxy()`。两条都由 `scripts/structure-guards.sh` 第 7 条守着。
- **S13 联网与浏览器边界**：`web_fetch` 只允许公网 http / https（80 / 443 端口；拒绝本机 / 内网 / 链路本地 / 非公网地址，DNS 解析后 pin 地址，重定向逐跳复核，最多 5 跳、2 MB 响应体）；`web_search` 请求必应搜索页（免密钥，调试构建可用 `CHRONOTE_WEB_SEARCH_ENDPOINT` 指向本地 mock）。本机浏览器只启动助手专用实例（`<dataDir>/agent/browser-profile`，不读取用户日常浏览器配置），通过本机回环 CDP（`tungstenite` WebSocket）操作；`CHRONOTE_BROWSER_PATH` 与 `CHRONOTE_BROWSER_HEADLESS=1` 仅调试构建有效。工具受 `meta.agent_web_enabled` / `meta.agent_browser_enabled` 开关（默认开启）控制：`visible_tool_defs` 过滤网关 `/tools` 与 MCP `tools/list`，`execute_tool` 二次拒绝已关闭的工具，关闭浏览器会立即关闭助手启动的实例并重启助手进程以刷新工具清单。
- **性能约束（2026-12-21 优化后确立，技术方案 §21）**：`chronote-storage` 的摘录 / 历史摘要是进程内派生缓存，读快照的路径持有 DB 锁直到摘录 / 摘要读完；任务写方法用 `*_outcome` 的 `changed` 判断，空转不重建快照、不广播 `workspace-changed`；备份把序列化与写文件放在 DB 锁外（`BackupCapture` + `backup_epoch`）。UI 侧：笔记搜索经 `NoteSearchScheduler`（防抖 + 单在途），笔记列表超过 120 行虚拟化，正文高度用 CSS `field-sizing: content`。性能预算与实测见 `docs/reports/perf-optimization-2026-12-21.md`。
- **中文字体必须保持单文件**：`Noto Sans SC Variable` 只有一条不带 `unicode-range` 的 `@font-face`（`ui/public/fonts/NotoSansSC-common.woff2`，由 `scripts/gen-fonts-noto.py` 从完整可变字体按码点并集子集化，sidecar `NotoSansSC-common.json` 记录 fontsource 版本与 SHA-256，`gen-fonts.mjs` 每次运行都会校验）。不要按字频拆回多个 unicode-range 子集：自然中文会每隔几个字切换字体，Blink 行布局代价 ≈ 行数 × 字体运行段数，9 万字预览的一次布局会从几十毫秒涨到约 750 ms（历史版本面板曾因此接近 1 秒）。改字体版本走 `node scripts/gen-fonts.mjs --regen-noto`（完整字体按 Google Fonts 仓库提交号 + SHA-256 锁定，缓存目录 `scripts/.font-cache/` 不入库）。
- **助手能力与会话一致性（2026-12-22，技术方案 §22）**：系统提示词按本次注册的工具清单声明能力（`Capabilities` 由工具名推断），明确「以本次请求的工具清单为准，不以对话历史里你自己说过的话为准」；旧会话还没见过当前工具清单时（应用升级 / 开关变化），助手进程在下一条用户消息前以 plugin 作者 + `DeliveryMode::Inform` 注入一条能力变化提示（记录在 `<dataDir>/agent/tools-seen.txt`，清空对话一并删除）；联网工具可用而模型回答开头仍在否认联网能力时自动纠正一回合（每条消息最多一次）。三道保障缺一不可：v0.2.3 上真实发生过「工具清单已含 web_search，模型仍沿用两天前『我没有联网能力』的回答」。
- **笔记默认进预览（2026-12-22，所有者要求）**：`App.loadNote` 打开已有笔记默认停在预览；`focus !== null`（任务详情「新建笔记」）或正文为空时进编辑；历史版本恢复保持当前模式。见 ui-design v0.3 §7.4 / S15。
- **系统托盘（2026-12-22，所有者要求，技术方案 §23）**：托盘图标在应用壳 Rust 侧（`src-tauri/src/tray.rs`，`tauri` 的 `tray-icon` feature）。**托盘不挂任何原生菜单**：v0.2.4 用 tray-icon / muda 的 `TrackPopupMenu`，它在主线程（Tauri 主事件循环所在线程）里跑阻塞式模态循环，Win11 隐藏图标区下菜单进入「显示着但点不动、关不掉」的状态后整个应用卡死（技术方案 §23.7，所有者实际遇到）。右键菜单是应用自己的窗口（`src-tauri/src/tray_menu.rs` + `ui/src/tray/TrayMenuApp.tsx`，能力清单 `tray-menu.json` 只有事件监听）：首次右键经 `tauri::async_runtime::spawn` 创建（在主线程的事件回调 / 同步命令里等待建窗口会等自己、整个应用卡死），页面就绪后显示，之后常驻隐藏。主窗口关闭按钮由前端拦截：`meta.tray_close_to_tray`（缺省开）决定处理完未保存内容后是 `hide()` 还是销毁；托盘「退出」不在 Rust 侧直接结束进程，而是把主窗口叫到前台并广播 `tray-action { action: "quit" }`，由前端走同一套未保存内容处理后再销毁窗口（`Destroyed` → `tray::exit_app`）。退出（`exit_app`）前先 `tray::cleanup`；**在线升级的退出不经过 `app.restart()`**：Windows 上更新器插件启动安装器后直接 `process::exit(0)`，收尾（移除托盘图标、关助手浏览器、停助手进程）挂在更新器的 `on_before_exit` 钩子上（`updater::before_exit`，技术方案 §24.1）——`app.exit` / `app.restart` 不保证运行析构，图标只在句柄 drop 时才 `NIM_DELETE`，否则留下幽灵图标。托盘图标只能在主线程创建与销毁（tray-icon 的隐藏窗口属于创建线程），后台线程要用 `tray::run_on_main`。恢复向导期间关闭与「退出」都直接退出，右键 / 「设置…」只叫出向导。Windows 11 把新图标默认放进「^」隐藏区。关闭默认收进托盘与菜单项是所有者未作答时按推荐值定的，可改。
- **助手回合里的实时对话（2026-12-22，所有者反馈，技术方案 §22.5）**：`AgentPage` 在回合进行中按事件顺序维护实时条目（`ui/src/agent/liveTranscript.ts`）——发送立刻显示用户消息，文字增量接到当前一段，工具调用先落下已到达的文字再记一行工具（之后的文字另起一段，之前的文字留着），「重新回答：」撤掉本回合的助手文字；回合结束整体换成后端的正式消息。后端只在整轮结束后才把这一轮写进会话，所以任何「回合里就要看到」的东西都必须走实时条目，不能等 `agent_send_message` 的返回。
- **已安装应用是单实例**：所有者正在运行 Chronote 时，直接启动测试用的 `chronote.exe` 会立刻退出并把所有者的窗口带到前台。需要并行跑真机走查时，用临时标识符单独构建一次：`TAURI_CONFIG='{"identifier":"com.chronote.app.e2e"}' cargo build -p chronote --features chronote/custom-protocol --jobs 2`（测完按普通命令重建）。另：经 IPC 直接写种子后主窗口快照不会刷新，任务详情按快照查任务——走查前 `location.reload()` 或走真实 UI 流程。托盘走查（仅调试构建的钩子）：`debug_tray_open_menu` 走与真实右键相同的入口打开菜单窗口（菜单窗口是 `/json/list` 里除主窗口之外的另一个页面目标，用 CDP 连上去操作 `.tray-menu`），`debug_tray_menu_state` 看窗口状态，`debug_tray_menu_action(id)` 绕过菜单窗口直接分发动作，`debug_tray_click` / `debug_main_window_state` / `debug_tray_info` 同前；快速捕获走查（仅调试构建的钩子）：`debug_capture_hotkey` 走与真实热键相同的 `toggle`，`debug_capture_state` 看设置、热键状态与窗口状态，`capture_open` / `capture_settings_get` / `capture_settings_set` 可直接调用；捕获窗口是又一个页面目标（标签 `capture`），按 `window.__TAURI_INTERNALS__.metadata.currentWindow.label` 认窗口，不靠出现顺序。隔离构建同样会**真的注册全局热键**——走查时先把热键换成一个冷门组合或关掉开关，免得占用所有者机器上的缺省组合。每一轮都必须以托盘「退出」正常结束，不要 `taskkill`（会留下幽灵图标）；模拟关闭按钮走 `plugin:window|close` 时标签必须是真实窗口标签 `main`（`"current"` 会报 `window not found`）。**所有者正在用鼠标时不要做自动化的真实点击**：Win11 隐藏区弹出区会随指针移开而关闭，自动点击会落到别的托盘图标上。
- **应用日志、本地快照与诊断信息（2026-12-24，技术方案 §25）**：应用壳的日志走 `crate::logging`（`<dataDir>/logs/app.log`，1 MiB 轮转到 `app.log.1`；panic 钩子与页面的未捕获错误 `client_log` 也写到这里；调试构建镜像到标准错误），应用壳里不要再新写 `eprintln!` 记录事件。**日志只记事件与错误：不写任务 / 笔记的标题与正文，不写 API Key 与令牌**（比「标题可入日志」的方案更保守，是默认取值）。每日本地快照（`auto_backup.rs`）复用完整备份的写出：`<dataDir>/backups/chronote-auto-<本地时间>.json`，只留 7 份，`meta.auto_backup_enabled` 显式存 `"0"` 才关；代码里不叫 snapshot——那指内存里的工作区快照。诊断信息导出（`diagnostics.rs`）只写用户指定的路径、不上传，写出前把已知的 API Key、`Bearer` 令牌与 32 位以上的十六进制串换成 `***`。往日志或诊断里加字段之前先问一句：它会不会带上用户写的东西或机密。
- **修饰键快捷键（2026-12-24，技术方案 §25.4）**：清单与匹配在 `ui/src/shared/keymap.ts`（纯函数 `matchShortcut`），分发在 `ui/src/app/globalKeys.ts`，落地在 `App.runShortcut`；新增组合键只往 `SHORTCUTS` 里加一行，速查面板与匹配自动跟上。`focusSoon` 排的动作**只在渲染提交之后执行**——不改状态的分支必须直接聚焦（「已经在今日页按 Ctrl+N 没反应」就是这么来的）。各页面始终挂在 DOM 里（非活动页只是隐藏），找当前页的元素要按 id，不能按文档顺序取第一个。速查面板里同一项的多个键表示「或」，组合键写成一枚按键帽（`Ctrl+N`）。面板类浮层（速查、命令面板）开着时全局按键分发直接返回（`GlobalKeyDeps.shortcutsOpen` / `paletteOpen`），按键由面板自己接管。
- **效率入口（2026-12-25，所有者批准的第三批，技术方案 §26，v0.2.7）**——五件事都落在现有架构里：
  - **表格渲染**：`chronote-markdown` 开启 `ENABLE_TABLES`，输出 `<table><thead><tr><th scope="col">…<tbody><tr><td>`；对齐用类名 `md-a-left|center|right`，不写内联样式（白名单里不收 `style`）。pulldown-cmark 的表头行**没有 `TableRow` 事件**（`TableHead` 直接出单元格），表头的 `<tr>` 要自己补；长行多出的单元格被解析器丢弃、短行补空单元格。`render_reported` 是渲染时顺手收集降级说明的一遍解析（以前为给出说明要多解析一遍）。样式上**不要给表格 `max-width: 100%`**（文字会折行，表格被硬压进容器，列一多每列只剩几十像素），单元格 `min-width: 6em`，列数多的表格由预览容器的 `overflow-x: auto` 横向滚动。
  - **任务搜索字段**：`view_tasks` 的 `search` 匹配「标题或描述」（`contains_ascii_ci`）。产品文档写的是「只匹配标题」，这是所有者 2026-12-25 批准的有意差异，记在技术方案 §4.3 / §26.5；关联选择器仍是「只按标题筛」。
  - **Markdown 导出**：存储层 `write_text_atomic`（临时文件 + 改名，备份与导出共用）与 `Db::notes_export_source()`；文件名规则在 `src-tauri/src/export.rs`（`{创建时间的 UTC 日期}_{标题}.md`、Windows 非法字符与控制字符换 `_`、去掉结尾的点与空格、80 个字符截断、保留设备名前加 `_`；同批重名或文件夹里已有同名文件一律顺延 `-2`、`-3`，**不覆盖**）。前端所有保存 / 打开 / 选文件夹对话框都经 `ui/src/shared/fileDialogs.ts`（调试构建下 `debug_take_dialog_path` 预设返回值，走查不弹系统窗口；发布构建没有这条命令）。
  - **命令面板**：纯逻辑 `ui/src/palette/paletteLogic.ts`、命令清单 `ui/src/app/paletteCommands.ts`（只把 App 的处理函数配成可搜索的命令）、组件 `ui/src/palette/CommandPalette.tsx`（以速查面板为底，自顶滑下）。任务 / 笔记的匹配**不在前端做**——任务走 `view_tasks({ status: "all", search })`、笔记走 `note_search`，各取前 5 条；口径只在核心层。面板是自包含组件，`App.tsx` 只增加接线，**没有做拆分**（§25.7「动工前先拆」的建议已作废，拆分留到动笔记会话那一块时再做）。**面板自己处理过的按键必须 `stopPropagation()`**（面板容器上一个 `onKeyDown`，与速查面板同一个做法）：面板输入框处理「再按一次 Ctrl+K 收起」时 React 会先同步渲染完（`paletteOpen` 变回 false），同一个按键事件若继续冒泡到 `document` 上的全局分发，会被当成「打开面板」——关了又立刻打开，走查时表现为 Ctrl+K 关不掉。新加任何自绘面板 / 浮层都记得这一条。
  - **快速捕获与全局热键**（`src-tauri/src/capture.rs`，界面 `ui/src/capture/`）：`tauri-plugin-global-shortcut` 只在应用壳 Rust 侧注册与处理，不加 JS 包、不给插件权限。设置在 `meta.capture_enabled`（缺省开）与 `meta.capture_hotkey`（缺省 `Ctrl+Shift+Space`）。global-hotkey 的解析器**接受没有修饰键的单键**——`capture::parse_hotkey` 自己加了「至少一个修饰键 + 非修饰键主键」的约束，别去掉（单键注册成全局热键会让那个键在所有程序里失效）。插件的注册 / 注销会派发到主线程并等待结果（已经在主线程时直接执行，不会等自己）；**等待期间不要占着运行态的锁**，主线程上的代码任何时候都不去拿它。窗口标签 `capture`，按托盘菜单窗口的方式延迟创建（`tauri::async_runtime::spawn`，页面经 `capture_ready` 报告就绪后才显示）；提交走与主窗口相同的 `task_create`（它发现不是主窗口调用时广播 `workspace-changed`）。开关是权威：关着时热键不注册、`capture_open` 返回错误。退出收尾在 `tray::cleanup` 里一并注销热键；更新安装失败后 `updater` 会重新注册。热键文本的格式（`Ctrl+Shift+K`）与键帽显示在 `ui/src/capture/hotkeyLabel.ts`。
  - **应用壳的单元测试不要构造持有窗口句柄的结构体**（2026-12-25 踩到）：`cargo test -p chronote` 的测试程序只编译能从测试函数到达的代码；一旦某个测试构造了带 `WebviewWindow` 的结构体，它的析构胶水会把 tao / wry / muda 整套窗口代码拉进链接，其中的 `TaskDialogIndirect` 只在公共控件 v6 里存在，而测试程序没有应用清单（tauri-build 只用 `rustc-link-arg-bins` 把资源库链给应用本体）——测试程序一启动就以 `STATUS_ENTRYPOINT_NOT_FOUND` 退出，这个 crate 的**全部**单测都跑不起来。把被测的状态写成纯数据（窗口句柄放在外层的 `Mutex<Option<WebviewWindow>>`）。不要用 `rustc-link-arg` 给测试补清单：应用本体会因为资源库被链两次而报 `CVTRES CVT1100`（重复资源）；只针对测试的 `rustc-link-arg-tests` 只管集成测试目标，管不到库的单元测试。
- **助手页呈现层（2026-12-27，所有者要求，界面 S23、技术方案 §28）**：对话按「文档」排——用户的话是右侧气泡，助手的回答没有气泡（笔记正文字阶，居中 760px 一列）；一回合里连续的工具调用收成**过程线**（`data-role="trail"`）：收起是一行人话摘要，展开是带竖轨的步骤（动作 · 对象 · 结果，不显示系统名），再点一步才是按形状排的明细（搜索结果 / 列表 / 正文 / JSON，不再是参数 JSON + 结果文本）。人话、分组与摘要都在纯函数里（`ui/src/agent/toolPresent.ts`、`threadModel.ts`，`node --test` 直测），组件（`AgentThread` / `Trail` / `AgentMarkdown`）只排不判。几个坑：渲染后的 Markdown 容器**不能带 `pre-wrap`**（只有等待渲染的纯文本帧 `.agent-md.is-plain` 带，否则列表项之间出空行）；流式渲染按 240ms 节拍而不是每次增量排防抖（防抖在持续流式下会一直被推迟）；回合结束后迟到的 `agent-stream` 增量要丢——`AgentPage` 用 `turnOpenRef` 门住三个监听器，`endTurn` **同步**关门，否则正式消息末尾多出一个字符；同一时刻页面只有一处 `data-agent-activity-text`（工具执行时在过程线摘要上，输入区的状态行让位）；对话容器 `role="log"` 在空状态时也要渲染。模型失败原因由助手进程 `runtime::friendly_failure` 翻成「中文说明 + 换行 + 原文开头（≤400 字）」，前端 `errorParts` 分两段排，对话导出对错误的每一行都加引用。会话菜单的顺序在后端定（`agent::session_summaries`，最近用过的在前）。走查脚本的选择器跟着变了：助手回答在 `.agent-md`，**回合结束后过程线收起、步骤不在 DOM 里**（要断言步骤先点 `.agent-trail-head`）。
- **从印象笔记导入（2026-12-27，所有者要求，技术方案 §29 / §30、界面 S24 / S25）**：入口在 设置 → 数据管理，两条入口共用同一条管线（ENML → Markdown、页脚、截断、去重、`Note::with_stamps`）。
  - **文件**：`notes_import_enex(paths, dry_run)`。解析与转换在 `chronote-markdown`（`enex.rs` 用 `quick-xml` 流式解析 `.enex`、`enml.rs` 把 ENML 转成受限 Markdown），写库在 `chronote-storage::import`（`preview_import` / `import_notes` / `import_new_flags`——去重规则只有 `mark_new` 这一处：标题 + 创建时间，含回收站里的，批内也算），编排在 `src-tauri/src/import.rs`。取舍是所有者定的：只做 `.enex`、笔记本 / 标签记在正文末尾、保留原时间、图片附件不导入。几个要点：**渲染器会把原始 HTML 整段丢掉**，所以正文里的 `<` 字样必须转义，转换结果不能触发任何降级说明（集成测试守着这条不变量）；`quick-xml` 对标签不闭合是容错的，坏字符引用才报错——文件级错误（不是导出文件 / XML 坏掉 / 正文加密或编码不认 / 正文非空却没有标签）整次失败不写库，单条正文坏掉退成纯文字并计数；**印象笔记 2022 年起导出的 `.notes` 把正文加密了（`content encoding="base64:aes"`，密钥不公开）**——`parse_enex` 读到这个属性就返回 `EnexError::Encrypted`，绝不能让它落到「退成纯文字」的兜底里（那会把密文当正文导进去；样例是照格式手做的，拿所有者的真实文件试跑才发现）；导入器认的是内容不是扩展名，`.notes` 与 `.enex` 一样进对话框；`Note::with_stamps` 是唯一让创建 / 更新时间由调用方给值的入口（`Note::new` 调它，别再开第二个）；`pickOpenPaths` 是多选的「打开文件」对话框，调试钩子只预设一个路径（多文件走查直接调命令）；`goto_page` 复用托盘「前往」的链路，主窗口那边恢复向导 / 未保存编辑的保护跟着生效。样例在 `fixtures/enex/`，集成测试与走查脚本共用。
  - **账号**（§30，AGENTS「不做账号 / 同步」的唯一例外）：`evernote_notebooks(token)` 与 `notes_import_evernote(token, notebooks)`，用印象笔记的**开发者 Token** 经官方 EDAM 接口只读拉取（`src-tauri/src/thrift.rs` 是 Thrift 二进制协议的最小编解码，`src-tauri/src/edam.rs` 是客户端）。**Token 不落盘、不进日志、错误文案里换成 `***`**，前端放在不受控输入框与面板闭包里；请求过 `RequestGate` 限速（1.5 秒一次，印象笔记按「Key + 用户」**每小时一个窗口、整点重置**限流，具体次数不公布）；下载线程 2 个、写入线程攒够 200 条落库一批（中途中止已写入的保留，报告 `interrupted` 说明还剩多少，再导一次只补没导过的）；限流全体自动等到下一个整点（进度面板倒计时「约 N 分钟后继续」，实测配额约 490 条/小时、2562 条要自动经历约 5 次暂停），超过 70 分钟的异常才体面中止。改限流参数前先看验收记录里的实测数字。
- **笔记本与标签（2026-12-29，所有者要求，技术方案 §31）**：schema v3（`notebooks` / `tags` / `note_tags` 三张表 + `notes.notebook_id`；版本号记在 `meta.schema_version`，未知版本拒绝）。**默认笔记本「笔记」**记在 `meta.default_notebook_id`（可重命名、不可删除；缺 / 悬空回退最早笔记本或重建）；每条笔记恰好一个笔记本。**移动 / 打标签不动 `updated_at`**（是元数据不是内容）——列表行的复用比较（`reuseNoteRows.sameRow`）与本地快照补丁的计数重算（`applyNoteSummary`）都必须跟上这一点，否则侧栏计数 / 范围筛选读到旧数据。**页脚迁移（`chronote-storage/src/footers.rs`）**只锚定正文末尾、整段结构完全吻合才认：`---` + `*来自印象笔记( · 笔记本：X)?( · 标签：a、b)*` +（原文链接行）+（截断标记）；原文链接行与截断标记**保留**（内容来源不是结构），只有页脚的空正文清空，用户手写的相似行绝不动。同一段解析服务两条路径：schema v2→v3 迁移与恢复 v1 / v2 备份（备份 v3 带 `notebooks` / `tags` / `note_tags` 段，默认笔记本本身也进备份；旧版本备份出现这些段一律拒绝，旧文件的校验和靠 `skip_serializing_if` 保持不变）。**摘标签不删标签行**（计数归 0 保留，管理里可显式删）。导入退页脚：`ImportNote` 带 `notebook` / `tags` 结构字段，原文链接行保留在正文末尾（空行分段）；`note_create` 的 `notebookId` 缺省 / 为空 / 不存在都进默认笔记本。界面三栏（`notebook-rail` 190px 可收起、窄窗默认收起）与结构筛选纯客户端（`noteFilter.ts`）；选择器 / 浮层照关联选择器；新命令 7 个走 `run_snapshot_write`，助手工具数不变（34，`get_note` / `list_notes` 自然带结构）。CJK 名字按码点排序：`工` < `笔`、`核` < `甲`、`主` < `乙` < `甲`——写快照顺序断言时先查码点，别想当然。
- **回答里的笔记链接与定位（2026-12-30，所有者要求，技术方案 §32）**：渲染白名单新增 `chronote-note://`（应用内部笔记链接，前端拦截跳转，零网络行为）——`is_allowed_url` 要求 scheme 后非空且无空白 / 控制字符 / 引号 / 尖括号 / 反引号。语法三种：`chronote-note://<id>` 跳笔记、`#h=章节标题` 滚到章节、`#t=一句原文` 查找高亮；提示词规则 10 教助手这个语法并要求 id 来自工具结果。前端：`shared/noteLinks.ts` 纯解析 + 《标题》精确匹配兜底（`findTitleRefs`，多重名最长优先，`code` / `pre` / `a` 里不转）；点击委托在 `AgentMarkdown` 容器；跳转走 `withNoteGuard` → 范围里看不到才清范围 → `applySwitch("notes")` + `loadNote`（openReviewNote 先例）；定位 `notes/locateInPreview.ts` 在 `#note-preview` 按标题文字 / 去空白文字节点查找并 `locate-hit` 高亮，轮询等预览渲染（250ms×20）。**失效引用（不存在 / 在回收站）的失败文案由 AgentPage 自己的通知条显示**——App 的通知条不在助手页，`openNoteLink` 返回文案字符串而不是 setNotice。兜底锚没有 href，点击委托要先认 `data-note-id`。常见坑：直接经 IPC 种的子不进主窗口快照，走查必须 `location.reload()`；改了前端后隔离构建必须 `touch src-tauri/tauri.conf.json` 强制重嵌 dist。

## 5. 硬约束（红线）

1. **全仓不写 `unsafe`**（`[workspace.lints.rust] unsafe_code = "forbid"`，无例外目录）。
2. 非测试代码不得出现 `unwrap` / `expect`（clippy deny；`clippy.toml` 只对测试放行）。错误用 `?` 与结构化错误类型传播。
3. 三个 crate（`chronote-core` / `chronote-storage` / `chronote-markdown`）不得依赖 Tauri；它们是被 `cargo tree` 守卫的纯逻辑 / 存储层。`chronote-agent` 也不得依赖 Tauri 或直接访问 SQLite——工具调用必须经本机回环网关回到 `src-tauri/tools.rs`，写路径与确认卡片只有一套。
4. 前端不得直接读写数据库或文件系统，不发网络请求：`ui/src` 不出现 `fetch(`、`XMLHttpRequest`、`http://` / `https://` 字面量（允许名单为空）。
5. 依赖版本只在根 `Cargo.toml` 的 `[workspace.dependencies]` 声明一次；成员 crate 的依赖只写 `{ workspace = true }`（可带 `features`）。
6. `src-tauri/capabilities/` 权限逐项列出：不用 `core:default`、不用 `*:default` 默认集合、不用 `:deny-`、不用通配、窗口标签逐个列出。应用自己的小窗口（托盘菜单 `tray-menu`、快速捕获 `capture`）各有能力文件，都只有事件监听；`tauri-plugin-global-shortcut` 的 JS 命令没有任何权限（热键只在 Rust 侧）。
7. 数据不变量（`chronote-core` + 数据库 CHECK）：`status = 'done'` 当且仅当 `completed_at` 非空；同一对 `(task_id, note_id)` 至多一条；关联两端必须存在；回收站只改 `deleted_at` 不删行不删关系；时间戳一律 UTC RFC 3339 毫秒精度 `Z` 结尾。
8. Markdown 渲染只输出白名单元素（`chronote-markdown`）：受限 HTML、图片只留替代文字、链接仅 `http` / `https`、原始 HTML 整体丢弃；表格只输出 `table / thead / tbody / tr / th / td`，对齐用类名（`md-a-left|center|right`）、不写内联样式（2026-12-25 起，技术方案 §26.4）。
9. 不自动创建示例数据或欢迎笔记；界面不显示虚假的成功（保存成功前不显示“已保存”）。
10. Rig / Bevy 版本只在根 `Cargo.toml` 精确锁版（`=0.47.2` / `=0.20.1`）；升级是显式动作，必须跑全量测试。助手进程回环接口与工具网关只监听 `127.0.0.1` 且校验 Bearer Token；模型 API Key 只经子进程环境变量传递，不写日志。
11. 联网与浏览器工具（S13）：`web_fetch` 必须保留公网地址守卫（SSRF：拒绝本机 / 内网 / 链路本地 / 非常规端口，重定向逐跳复核）；浏览器只使用助手专用配置目录与独立实例，不读取、不附带用户日常浏览器配置；`ui/src` 仍保持零网络；备份恢复必须继续兼容旧版（v1）备份并拒绝格式 / 校验 / 关联不合法的备份。
12. 日志、诊断与快照（技术方案 §25）：应用日志与诊断信息不得包含任务 / 笔记的标题与正文、API Key 或令牌；诊断信息只写用户指定的位置，不上传；本地快照必须是普通的备份文件（格式与校验不变），始终能被「从备份恢复…」与恢复向导读取。

## 6. 不要做

- 不要改 `docs/product-design-v0.1.md`；不要恢复已作废的 `ui-design-v0.1/0.2`（纸墨 / 照搬 atoll 的紧凑数值）。
- 不要在 `ui/src` 里引入路由库、状态库或网络请求；不引入不必要的依赖（先确认设计文档是否允许）。
- 不要把界面取值改回 atoll 008 的紧凑数值；侧栏保持 22px 彩色圆角图标块 + 白色实心字形，通用线性图标线宽 2（见 `ui-design-v0.3.md` §12）。
- 不要把中文字体拆回多个 unicode-range 切片，也不要为了性能换掉 Noto Sans SC（字形由 `ui-design-v0.3.md` §4 规定；性能靠单文件子集解决，见 §4「中文字体必须保持单文件」）。
- 性能优化的证据门控项（P4-B 刷新协调、P5 `turn_id` / 有界事件缓冲 / 网关有限通道、P7 增量快照 / FTS5 / CodeMirror）在没有实测证据前不要顺手实现；触发条件见 `docs/reports/perf-optimization-2026-12-21.md` §6。
- 不要为了「让模型联网」去改工具开关的默认值或绕过 设置 → 助手 的开关；能力变化提示与否认纠正保留（技术方案 §22.2）。不要把打开笔记的默认模式改回编辑（ui-design v0.3 §7.4 / S15）。
- 不要做拖拽排序 / 拖拽改期；不要加入提醒、账号、同步、云、协作、附件等首版排除的能力（**唯一例外**是所有者批准的「从印象笔记账号导入」：开发者 Token、只读、一次性、不保存 Token、不做同步——技术方案 §30；不要把它扩展成同步、写回或常驻连接）。笔记本 / 标签是所有者批准的结构变更（§31 / S26）：不要扩展成层级笔记本组、标签颜色、任务标签、批量移动 / 多选打标签，也不要给助手加笔记本 / 标签管理工具（工具数 34 不变）；页脚迁移解析只认完全吻合的导入页脚，不要放宽成模糊匹配（会动用户手写的正文）。笔记链接的内部协议只放行 `chronote-note://` 一种，不要放行其它自定义协议（渲染白名单红线 §8）；《标题》兜底只做精确匹配，不要做包含 / 模糊匹配。Agent 结合仅限已批准的 S9 可选扩展及其 S11 rig-harness 运行时、S12 笔记历史版本与 S13 联网搜索 / 本机浏览器工具（内置助手 + 本地 MCP，默认关闭、需用户配置；联网工具可在设置里分别关闭；在线升级仅访问固定 GitHub Releases 端点且必须验签；所有网络只在 Rust 侧，`ui/src` 仍保持零网络），不要扩展成其它 AI 能力。系统托盘仅限 显示主窗口 / 新建任务 / 前往 / 设置 / 退出 与「关闭收进托盘」开关；不要做最小化到托盘、开机自启、托盘通知 / 气泡、随状态变化的图标。
- 系统托盘：不要让「退出」绕过前端的未保存内容处理直接结束进程；不要在没 `tray::remove` 的情况下 `app.exit` / `app.restart`；不要把关闭按钮的默认行为改回「直接退出」（想退出的用户在 设置 → 常规 关掉开关，或用托盘「退出」）。**不要给托盘挂 tray-icon / muda 的原生菜单，也不要调用 `Menu::popup`**——都是主线程上的阻塞式模态循环，v0.2.4 上让所有者的应用卡死；菜单只能是应用自己的窗口。不要在主线程的事件回调或同步命令里等待创建窗口（放到 `tauri::async_runtime::spawn` 里）。托盘相关改动必须经菜单窗口的走查（CDP 连到 `tray-menu`），只模拟「菜单项被选中」不算验过。
- 不要 `git init`、提交、推送或发版，除非所有者明确要求。
- 不要在 `docs/release-checklist.md` 第 3 节的真人确认项还没过的时候就打 tag / 发版：托盘真实右键这类自动化驱动不了的壳层交互，所有者必须亲手确认——所有者的已安装应用会在发布后几分钟内自动更新，v0.2.4 的托盘卡死就是这样发出去的。
- 不要往应用日志或诊断信息里写任务 / 笔记的标题、正文，也不要写 API Key 与令牌；诊断信息不要改成自动上传；本地快照不要做成另一种格式的文件。不要给快捷键加「不改状态却靠 `focusSoon` 聚焦」的分支（不会有渲染，动作永远不执行）。界面不要调用没有注册、或注册了却没人调用的 IPC 命令（结构守卫第 8 条会拦；`debug_*` 走查钩子除外）。解包冒烟在 CI 上跑通一次之前，不要去掉 release.yml 里那一步的 `continue-on-error`，也不要把它当成已经验过：v0.2.6 的发布运行证明 GitHub 的 Windows runner 镜像没有 WebView2 运行时，这一步现在必然在「等待 WebView2 调试端口」处失败，要先给 runner 装 WebView2 运行时（待所有者决定）。`continue-on-error` 的失败在运行摘要里显示为成功——看这一步要看日志。
- 不要用 `pnpm`（本机 pnpm shim 不可用），用 `npm`。
- 效率入口（技术方案 §26）：不要给没有修饰键的单键注册全局热键（那个键会在所有程序里失效）；不要把热键插件接到前端（不加 JS 包、不给插件权限）；不要让快速捕获绕过 设置 → 常规 的开关（关着时热键不注册、`capture_open` 返回错误）。Markdown 导出不要覆盖文件夹里已有的文件；**导入只做印象笔记**（技术方案 §29 / §30，所有者要求）——`.enex` 文件与开发者 Token 的账号导入，不做 HTML 导出文件夹、通用 Markdown 文件导入，也不要为此把图片 / 附件存进数据目录（附件系统不在产品范围）。命令面板对任务 / 笔记的匹配不要搬到前端（走 `view_tasks` / `note_search`）。表格样式不要加 `max-width: 100%`（见 §4「效率入口」）。
- 助手页（界面 S23）：不要把助手的回答改回撑满宽度的气泡卡片，不要把工具行做回胶囊、也不要把明细做成一堵 JSON（按 `toolDetailModel` 的形状排）；不要把工具的系统名（`web_fetch`）直接摆给用户，人话判定只写在 `toolPresent.ts` 里，不写进组件；不要给渲染后的 Markdown 容器加 `pre-wrap`；不要在页面上同时放两处 `data-agent-activity-text`（走查按「恰好一处」断言）。

## 7. 当前切片状态

| 切片 | 范围 | 状态 |
| --- | --- | --- |
| S0 地基 | workspace、lints、守卫、AGENTS.md；core（实体/校验/流转/排序/五个投影/时钟）；storage（建表/CRUD/事务单元/快照/搜索/独占锁探针）；markdown；最小应用壳与前端外壳（今日页空状态） | 已落地，验收记录见 `docs/reports/S0-foundation.md` |
| S1 任务与今日 | 快速录入、任务页、详情侧栏、编辑、完成 / 重开、改期 / 取消安排 | 已落地，验收记录见 `docs/reports/S1-tasks-today.md` |
| S2 计划 | 日 / 周视图、日期切换、按日新建、安排已有任务 | 已落地，验收记录见 `docs/reports/S2-plan.md` |
| S3 笔记 | 列表、编辑 / 预览、自动保存状态机、离开保护、搜索、上限、字体核对 | 已落地，验收记录见 `docs/reports/S3-notes.md` |
| S4 双向关联 | 任务详情关联笔记区、笔记来源返回与关联条、关联选择器、新建关联任务弹层、两个方向的新建并关联、解除关联、笔记页独立详情层 | 已落地，验收记录见 `docs/reports/S4-links.md` |
| S5 回顾 | 最近七天 / 自然周、三列表与摘要、待继续计划改期 / 取消安排 | 已落地，验收记录见 `docs/reports/S5-review.md` |
| S6 回收站与设置窗口 | 移入 / 恢复 / 永久删除、隐藏提示「前往回收站」入口、设置窗口（数据管理 / 回收站 / 外观 / 关于）与主题三选持久化 | 已落地，验收记录见 `docs/reports/S6-trash-settings.md`（完整备份 / 恢复入口随 S7） |
| S7 备份与恢复 | 备份、检查、恢复前备份、事务替换、恢复向导，含跨窗口 flushOrAsk() 与损坏数据保留 / 恢复向导 | 已落地，验收记录见 `docs/reports/S7-backup-restore.md` |
| S8 打磨与验收 | 仅键盘、真实 820×560 窄窗口、性能实测（release 全部预算内）、窗口化列表 / 索引等优化、字体方案确认 | 已落地，验收记录见 `docs/reports/S8-polish-acceptance.md` |
| S9 Agent 结合与体验增强（所有者批准扩展） | 内置 AI 助手（OpenAI 兼容 / Anthropic）、本地 MCP（Streamable HTTP + `--mcp-bridge` stdio 桥）、共享工具与高风险确认卡片（当时 22 个；当前 33 个见 S12 / S13）；CI / 社区文件；`?` 快捷键速查 + 回收站撤销；快速录入日期解析 / 内联高亮 | 已落地，验收记录见 `docs/reports/S9-agent-enhancements.md`；说明见 `docs/technical-design-v0.1.md` §16、`docs/ui-design-v0.3.md` S9 节、`docs/agent-integration.md` |
| S10 在线升级 | Tauri Updater（固定 GitHub Releases 端点 + 内置 minisign 公钥）、启动自动检查 / 每 6 小时 + 设置手动检查、自动下载校验、主窗口保存协调、passive NSIS 安装并自动重启；设置·更新分区、主窗口进度提示；签名密钥、Release workflow、`latest.json` 脚本 | 已落地，验收记录见 `docs/reports/S10-online-update.md`；说明见 `docs/technical-design-v0.1.md` §17、`docs/ui-design-v0.3.md` S10 节、`docs/release-update.md` |
| S11 rig-harness 助手运行时 | 独立 headless `chronote-agent.exe`（rig-harness 0.47.1 / rig-ecs / rig-basics 压缩与效果日志 / rig-memory `DirStore` 会话恢复）；本机回环工具网关复用共享工具（当时 22 个）与确认卡片；流式文字与活动事件；Rust 1.98.1；sidecar 打包与 CI / Release 接入 | 已落地，验收记录见 `docs/reports/S11-harness-runtime.md`；说明见 `docs/technical-design-v0.1.md` §18、`docs/ui-design-v0.3.md` S11 节、`docs/agent-integration.md` |
| S12 笔记历史版本 | 每次保存自动保留旧版（每篇最多 50 版；空转与空白初始内容不记）、恢复可撤销且幂等、回收站隐藏 / 永久删除级联；schema v1→v2 自动迁移；备份 v2 含 `note_revisions` 并兼容 v1；笔记工具栏「历史版本」宽弹层（列表 + 安全预览 + 恢复）；IPC / 合约 / 工具 `list_note_revisions` / `get_note_revision` / `restore_note_revision` | 已落地（v0.2.2），验收记录见 `docs/reports/S12-note-revisions.md`；说明见 `docs/technical-design-v0.1.md` §19、`docs/ui-design-v0.3.md` S12 节 |
| S13 联网搜索与本机浏览器 | `web_search`（必应摘要解析 / 免密钥）、`web_fetch`（SSRF 公网守卫 / 重定向逐跳 / 2 MB / HTML→文本）、助手专用 Edge / Chrome 的 `browser_navigate` / `snapshot` / `click` / `type` / `scroll` / `close`（本机回环 CDP，独立配置目录）；设置 → 助手「联网与浏览器」开关（默认开，可分别关闭并重启助手刷新工具清单）；助手提示词与工具可见性过滤 | 已落地（v0.2.2），验收记录见 `docs/reports/S13-web-browser.md`；说明见 `docs/technical-design-v0.1.md` §20、`docs/ui-design-v0.3.md` S13 节、`docs/agent-integration.md` |
| 性能优化 P0～P6（所有者批准） | 存储层摘录 / 历史摘要缓存、流式摘录、任务空转检测、`search_notes_limited`；投影单次扫描；UI 搜索防抖 + 单在途、笔记列表虚拟化、编辑器原生自适应高度、助手流式增量合并（EventSink + rAF）；备份锁外写入；**中文字体由 unicode-range 切片合并为单文件（长中文布局超线性变慢的根因）**。P4-B / P5 余项 / P7 结构性优化证据门控未实施 | 已落地（v0.2.3），验收记录见 `docs/reports/perf-optimization-2026-12-21.md`；方案 `docs/performance-optimization-plan.md`；说明见 `docs/technical-design-v0.1.md` §21、`docs/ui-design-v0.3.md` S14 节 |
| 助手联网能力的会话一致性（所有者反馈） | 能力感知的系统提示词；工具清单变化时向旧会话注入提示（`tools-seen.txt` + plugin 作者 `Inform` 投递）；否认联网时自动纠正一回合；助手页「重新回答：」清草稿；清空对话删记录 | 已落地（v0.2.4，2026-12-22），验收记录见 `docs/reports/S13-web-browser.md` §7；说明见 `docs/technical-design-v0.1.md` §22.1–22.3、`docs/agent-integration.md` |
| 笔记默认进预览（所有者要求） | 打开已有笔记默认停在预览；新建 / 空正文 / 任务详情「新建笔记」直接进编辑；历史恢复保持当前模式；空正文预览提示 | 已落地（v0.2.4，2026-12-22），验收记录见 `docs/reports/S3-notes.md` §6；说明见 `docs/technical-design-v0.1.md` §22.4、`docs/ui-design-v0.3.md` §7.4 / S15 节 |
| 系统托盘（所有者要求） | 托盘图标；左键单击或双击显示主窗口；右键菜单是应用自己的窗口（显示主窗口 / 新建任务 / 前往六个页面 / 设置 / 退出）；关闭按钮默认收进托盘（设置 → 常规「关闭主窗口时收进托盘」可关，关掉后与之前相同）；「退出」走未保存内容处理；退出与升级重启前移除图标；恢复向导期间直接退出 | 已落地（v0.2.4，2026-12-22）；v0.2.4 的原生右键菜单会把应用卡死，已改为菜单窗口（v0.2.5，2026-12-22），验收记录见 `docs/reports/system-tray-2026-12-22.md` §4 与 §8；说明见 `docs/technical-design-v0.1.md` §23、`docs/ui-design-v0.3.md` S16 节 |
| 助手回合里的实时对话（所有者反馈） | 回合进行中实时显示用户消息、分段流式文字与工具行（执行中 → 已返回结果），不再清空已流出的文字；回合结束换成正式消息 | 已落地（v0.2.5，2026-12-22），验收记录见 `docs/reports/S9-agent-enhancements.md` §7；说明见 `docs/technical-design-v0.1.md` §22.5、`docs/ui-design-v0.3.md` S17 节 |
| 清账与稳（所有者批准） | 发布检查单；在线升级的退出收尾（`updater::before_exit`，主线程上移除托盘图标）与更新器插件升到 2.14.1（安装器启动失败不再静默退出）；更新失败时的降级指引与「打开发布页面」；agent.log 轮转；助手浏览器遗留实例清扫；回顾页「安排到今天」；首用提示与 Markdown 边界提示 | 已落地并发布（v0.2.6，2026-12-25）；在线升级退出收尾 20 / 20、遗留实例清扫 14 / 14、界面 14 / 14；验收记录见 `docs/reports/cleanup-foundation-2026-12-24.md`；说明见 `docs/technical-design-v0.1.md` §24、`docs/ui-design-v0.3.md` S18 节 |
| 效率入口（所有者批准的第三批） | GFM 表格渲染（单元格 6em 起步，宽表横向滚动）；任务搜索扩到描述；Markdown 导出（笔记菜单单篇 / 设置里全部，重名与已有文件一律不覆盖）；命令面板（Ctrl+K，22 条命令 + 任务 / 笔记搜索）；快速捕获（`tauri-plugin-global-shortcut` 全局热键，缺省 `Ctrl+Shift+Space`；独立小窗；设置 → 常规 的卡片可改可关、录制热键、恢复默认、试一下） | 已落地并发布（v0.2.7，2026-12-25）；自动化门通过（Rust 207 / 前端 101），本批走查 58 / 58，回归 119 / 119，性能冒烟两遍全部预算达标；第 3 节本批新增的真人确认项（真实热键等）发布时未逐项确认；验收记录 `docs/reports/efficiency-2026-12-25.md`；说明见 `docs/technical-design-v0.1.md` §26、`docs/ui-design-v0.3.md` S20 节 |
| 设置合并更新与关于（所有者要求） | 设置侧栏七节 → 六节：「更新」并入「关于」并收敛为极简入口——品牌卡 + 版本号旁「检查更新」链接，结果一行小字反馈（失败带「打开发布页面」）；**自动检查固定开启，设置开关与 `updates_set_auto` 命令删除**（meta 缺省开的口径保留）；`open_settings` 不再接受 `"updates"`；命令面板 21 条，「更新 / 升级」搜到「打开设置：关于」 | 已落地并发布（v0.2.8，2026-12-26）；前端 101 项、应用壳 54 项、守卫、fmt / clippy 全过；专项走查 10 / 10，回归 143 / 143；验收记录 `docs/reports/settings-about-merge-2026-12-26.md`；说明见 `docs/ui-design-v0.3.md` S21、`docs/technical-design-v0.1.md` §17 修订 |
| 地基（所有者批准的第二批） | 应用日志 + panic 钩子 + 页面错误回传；每日本地快照（保留 7 份，可关）；诊断信息导出（脱敏、不上传）；修饰键快捷键（Ctrl+N / Ctrl+1～6 / Ctrl+E / Ctrl+F）与 `globalKeys.ts`；IPC 命令名守卫（顺带移除死命令 `app_data_info`）；搜索数据量探针；解包冒烟脚本（发布流水线里暂不阻塞） | 已落地并发布（v0.2.6，2026-12-25）；走查 48 / 48；验收记录见 `docs/reports/cleanup-foundation-2026-12-24.md`；说明见 `docs/technical-design-v0.1.md` §25、`docs/ui-design-v0.3.md` S19 节 |
| 第四批「助手真正可用 + 对话交互完善」（所有者批准） | rig 0.47.2（14 crate 锁版）；国产模型预设 chips（URL 由壳侧下发，`ui/src` 零 URL）；上下文窗口字段 → env → `ModelSpec::with_context_window`（压缩时机落地）；**停止回合**（`/cancel` → `StopTurn`；**流式中停止回合实体直接 despawn，TurnOutcome/Settled 永不写——收尾靠 `StopReached` 观察者置位 `StopObserved`**；已流出文字保留；思考行「（Ns）」耗时）；重新生成（`Conversation` 整体替换产生 `Change::Reset` 截会话；展示层删整轮再补回）；回复按受限 Markdown 渲染（`MarkdownBubble` 复用 `note_preview`）；消息复制；字数上限提醒；工具行可展开（壳网关 `ToolTrace` → `detail` 持久化）；对话导出；**多会话**（`meta.agent_sessions` 存储 + 每会话 rig 子目录 + 切换器；**设置变化不再清会话**）；`workspace_overview` 工具（口径 `views::overview`，第 34 个工具）；场景入口今日简报 / 周回顾草稿 | 已落地并发布（v0.2.9，2026-12-26）；走查 26 / 26，回归六项全过、两项依赖所有者实例的前置未跑；全量门（fmt / clippy / 214 Rust / 101 前端 / 守卫 / build）；**真实模型联调门发布时未过**——所有者在列明未验项的汇报后指示发版（v0.2.7 先例），门清单留在验收记录 §6 待补；引用笔记任务批准范围内但实现遗漏，随本发布默认挪下一批（所有者未另行指示）；验收记录 `docs/reports/assistant-usability-2026-12-26.md`；说明见 `docs/technical-design-v0.1.md` §27、`docs/ui-design-v0.3.md` S22 |
| 助手页重设计（所有者要求） | 对话按「文档」排：用户气泡 + 无气泡的回答（笔记正文字阶，居中 760px 一列），操作收进悬停；工具调用收成过程线（人话摘要 → 带竖轨的步骤「动作 · 对象 · 结果」→ 按形状排的明细），回合进行中报告进度；工具栏收成「对话切换 + 更多」两个菜单（对话按最近使用排序，带对勾与时间）；输入区一张卡（回合中可继续打字）；空状态徽标；两段式错误（中文说明 + 小字原文）；Markdown 节拍渲染；浮层菜单项支持图标与次要文字 | 已落地并发布（v0.2.10，2026-12-27）；CI run 52081954527、Release run 52082459160 成功，资产校验 7 / 7，本机解包冒烟 9 / 9（runner 上仍 3 / 4）；截图自评 22 张（深浅 × 1200 / 1600 / 860 宽）+ 三张入库（`docs/reports/assets/S23-*.png`，README 的助手页图已换）；第四批走查 30 / 30（含 4 条过程线断言）、实时对话 8 / 8、batch1 14 / 14、batch2 48 / 48、batch3 58 / 58、托盘 23 / 23、设置合并 10 / 10；全量门（fmt / clippy / 217 Rust / 115 前端 / 守卫 / build）；验收记录 `docs/reports/agent-page-redesign-2026-12-27.md`；说明见 `docs/ui-design-v0.3.md` S23、`docs/technical-design-v0.1.md` §28 |
| 从印象笔记导入（所有者要求） | 设置 → 数据管理：「从印象笔记导入」卡片 → 选 .enex（可多选；印象笔记 2022 年起导出的 .notes 是加密的，明确拒绝并说明原因）→ 试运行 → 确认 sheet（笔记本 / 条数 / 重复 / 附件）→ 导入 → 完成 sheet（「去笔记页看看」）；ENEX 流式解析、ENML → 受限 Markdown、页脚记笔记本 / 标签 / 原文链接、图片附件占位、按标题 + 创建时间去重、文件级错误整次失败 / 笔记级退成纯文字 | 已落地并发布（v0.2.11，2026-12-27）；Rust 250 项（新增 33：转换 16 + 端到端 6 + core 1 + 存储 4 + 壳 6）、前端 118 项（新增 3）、导入走查 26 / 26（含所有者的真实加密文件经真实命令被拒绝）、回归 batch1 14 / 14、batch2 48 / 48、batch3 58 / 58、batch4 30 / 30、托盘 23 / 23、实时对话 8 / 8、设置合并 10 / 10；全量门（fmt / clippy / 守卫 / build / release 配置 clippy）；验收记录 `docs/reports/evernote-import-2026-12-27.md`；说明见 `docs/ui-design-v0.3.md` S24、`docs/technical-design-v0.1.md` §29 |
| 从印象笔记账号导入（所有者要求） | 同一张卡片的第二个按钮「用 Token 导入…」：粘贴印象笔记的开发者 Token → 连接（笔记本清单 + 条数，按条数降序）→ 勾选笔记本 → 导入（进度面板：读取 / 下载 / 限流等待 / 写库）→ 完成 / 先导到这里 / 失败；EDAM over Thrift（`thrift.rs` 协议 + `edam.rs` 客户端，只读五个调用）、`RequestGate` 限速 1.5 秒一次、限流 ≤15 分钟全体自动等、分批落库每 200 条、中止带 `interrupted`（再导一次接着导）；Token 不落盘不进日志、错误文案脱敏 | 已落地并发布（v0.2.11，2026-12-27）；Rust 274 项（在 250 之上新增 24：协议 7 + 客户端与闸门 12 + 编排 5）、前端 123 项（新增 5）、真实账号走查 25 / 25（连接 21 个笔记本 2562 条、小笔记本全流程、全量 456 条后限流中止的「先导到这里」分支、转换质量 457 条 0 降级）；限流实测：全速几百条即被要求等到下一个整点，稳定 5 次/秒也在 491 次后被限——按小时整点重置；全量导入与转换质量统计见验收记录；说明见 `docs/ui-design-v0.3.md` S25、`docs/technical-design-v0.1.md` §30、验收记录 `docs/reports/evernote-account-import-2026-12-27.md` |
| 笔记本与标签（所有者要求） | schema v3（笔记本 / 标签 / 笔记标签三表 + `notes.notebook_id`，默认笔记本「笔记」）；存量升级时页脚自动迁移成真实结构（原文链接保留、空正文清空）；两条导入入口直接进结构、不再写页脚；备份 v3（新段 + 校验 + 恢复顺序，v1 / v2 兼容且恢复旧备份同样跑页脚迁移）；7 个新命令；界面三栏笔记本 / 标签栏（可收起）、范围芯片与交集筛选、笔记面板结构条（芯片 + 选择器就地新建）、标签管理 sheet；移动 / 打标签不动 `updated_at` | 已落地并发布（v0.3.0，2026-12-29；数据库结构变更：是——schema v2 → v3、备份 v2 → v3，升级后首次打开自动迁移）；全量门过（fmt / clippy / Rust 283 / 守卫 / 前端 130 / build / release 配置 clippy / perf-ui-smoke）；新走查 31 / 31（含手造 v2 库迁移、范围切换列表内容与拖拽分隔线断言）、enex 导入 24 / 24、回归 batch1 14 / 14、batch2 48 / 48、batch3 58 / 58（热键检查改环境感知）、batch4 30 / 30、托盘 23 / 23、设置合并 10 / 10；所有者已用真实库副本预览并确认（范围切换、拖宽、芯片行样式调整后答复「没问题」）；发布说明写明数据库结构变更与回滚方式；验收记录 `docs/reports/notebooks-tags-2026-12-29.md`；说明见 `docs/ui-design-v0.3.md` S26、`docs/technical-design-v0.1.md` §31 || 回答里的笔记链接与定位（所有者要求） | 渲染白名单放行 `chronote-note://`（内部笔记链接，前端拦截、零网络）；提示词教助手三种语法（跳笔记 / `#h=章节` / `#t=一句原文`，id 来自工具结果）；前端《精确标题》兜底自动转链接（code / pre / a 里不转）；点击跳转：未保存三选 → 范围里看不到才清范围 → 切笔记页打开；定位：章节 h1–h3 文字匹配滚动短暂高亮、文字去空白归一化命中包 `locate-hit` 滚动居中；失效引用由助手页通知条提示、不假装跳转；外部 http(s) 链接顺带接上系统浏览器（此前点击无反应） | 已落地并发布（v0.4.0，2026-12-30；无数据库结构变更）；门：fmt / clippy / Rust 284 / 守卫 / 前端 136 / build / perf-ui-smoke；新走查 7 / 7（显式链接 + 章节定位高亮 + 兜底 + 失效提示）、回归 batch4 30 / 30、agent-live 8 / 8；红线 §8 修订为「链接仅 http/https 与 chronote-note://」；验收记录 `docs/reports/note-links-2026-12-30.md`；说明见 `docs/ui-design-v0.3.md` S27、`docs/technical-design-v0.1.md` §32 |

