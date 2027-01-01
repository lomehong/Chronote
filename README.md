# 时简 Chronote

**单人、本地优先的桌面任务与笔记应用。** 任务与笔记多对多关联，围绕「今日 / 任务 / 计划 / 笔记 / 回顾」组织一天的工作；数据只保存在本机 SQLite，不需要账号。默认不主动联网，仅两类功能会访问网络：**在线升级**（默认开启，只访问 GitHub Releases 公开端点读取更新清单与安装包，可关闭）与可选的 **Agent 结合**（内置 AI 助手 / 本地 MCP，仅在用户主动配置后联网或开放本机回环端口；配置模型后助手可使用可关闭的联网搜索 / 网页读取与助手专用本机浏览器）。

基于 Tauri 2 + Rust + React 19 + TypeScript 构建，面向 Windows 10 / 11 x64，界面为 macOS 风格（系统蓝强调色、深浅两套主题）。

| 回顾 | 设置 · 回收站 | 备份与恢复 |
| --- | --- | --- |
| ![回顾页](docs/reports/assets/S5-review-light.png) | ![设置窗口回收站](docs/reports/assets/S6-settings-trash-light.png) | ![备份完成](docs/reports/assets/S7-backup-done-dark.png) |

| 助手（可选 Agent 结合） | 快捷键速查 |
| --- | --- |
| ![助手页](docs/reports/assets/S23-agent-chat-light.png) | ![快捷键面板](docs/reports/assets/S9-shortcuts.png) |

| 在线升级进度提示 | 设置 · 更新 |
| --- | --- |
| ![下载更新进度提示](docs/reports/assets/S10-update-progress.png) | ![设置窗口更新分区](docs/reports/assets/S10-settings-updates.png) |

## 功能

- **今日**：内联快速录入、今日待办 / 待续任务 / 今日已完成三分组、行内完成、任务详情编辑（标题、描述、计划日期、移入回收站）。
- **任务**：状态分段（未完成 / 全部 / 已完成）、未安排筛选、标题与描述搜索、分段列表；一万行规模下按行高窗口化渲染。
- **计划**：日视图 / 周视图、日期切换与日历选日、按日新建、安排已有任务、改期同一任务不产生副本。
- **笔记**：三栏布局（笔记本 / 标签栏可收起）、**笔记本与标签**（笔记可归入不同笔记本、贴多个标签；按笔记本 / 标签与搜索词筛选；就地新建 / 重命名 / 删除，标签管理改名全库生效）、受限 Markdown 编辑 / 预览（标题、列表、引用、代码块、链接、GFM 表格；图片只显示替代文字，原始 HTML 不显示）、四态自动保存状态机（防抖 1 秒、版本号防旧内容覆盖）、保存失败离开保护、标题与正文搜索、字数上限提示；单篇或全部笔记可导出为 Markdown 文件。
- **个人知识库：结构与链接（v0.5.0）**：笔记正文里可以写内部笔记链接 `[《标题》](chronote-note://<笔记id>)`（助手会按提示词写），预览里点击直接跳到那篇笔记（可带 `#h=章节` / `#t=一句原文` 定位）；每篇笔记底部有两组互链信息——「链接到这篇的笔记」（反向链接，可一键解除）与「提到了这篇但未链接」（别的笔记正文里出现了这篇的标题或《标题》引用，可一键「转为链接」改写来源正文，旧内容进历史版本）；标签名里的 `/` 表示层级（`AI/硬件`），侧栏按树显示、可折叠，选父标签会命中所有子标签的笔记，重命名父标签级联改名，标签管理有「按年份批量删除」入口；笔记列表多了日期筛选（任意时间 / 本年 / 去年 / 自定义区间，按更新时间或创建时间）；还可以把「搜索词 + 笔记本 + 标签 + 日期」存成命名视图（已保存的搜索），侧栏点一下恢复。
- **历史版本（S12）**：每次保存自动把保存前的标题与正文留作历史版本（空转与空白初始内容不记；每篇保留最近 50 版）；笔记工具栏「历史版本」打开两栏弹层（左侧列表、右侧安全预览），可一键恢复到任意版本，恢复前的当前内容会自动再存为历史版本（可再恢复回来）；回收站中的笔记历史隐藏、永久删除时级联清理。
- **双向关联**：任务 ↔ 笔记多对多；从任务新建笔记 / 从笔记新建任务并关联（单事务）、关联已有对象、解除关联、来源返回上下文、回收站隐藏关联提示与「前往回收站」。
- **回顾**：最近七天 / 自然周、三张统计卡（完成任务 / 新建笔记 / 待继续计划）、三节列表，按当前记录统计；待继续计划可就地「安排到今天」、改期或取消安排。
- **回收站与设置**：独立设置窗口（常规 / 数据管理 / 回收站 / 外观 / 助手 / 更新 / 关于）；恢复、永久删除（二次确认，只删所选对象及其关联）；浅色 / 深色 / 跟随系统三选并跨窗口即时生效；回收站不会自动清空。
- **从印象笔记导入**：设置 → 数据管理里选印象笔记 / Evernote 导出的 `.enex` 文件（每个笔记本一个，可多选）导入笔记，或用印象笔记的开发者 Token 直接从账号导入（只读、不保存 Token）；保留原来的创建与更新时间，笔记本与标签直接归入时简的笔记本 / 标签结构（网页剪藏的原文链接保留在正文末尾），图片与附件不导入（正文里留一行说明）；从 v0.2.11 及之前导入的旧笔记在升级后第一次打开时自动把正文末尾的「来自印象笔记 · …」页脚还原成真实的笔记本与标签（原文链接保留）；之前导入过的（标题 + 创建时间相同）自动跳过；文件有问题时整次失败、不动现有笔记。印象笔记 2022 年起导出的 `.notes` 是加密的，时简读不了，导入时会明确提示。
- **备份与恢复**：完整备份为版本化 JSON + 规范化 SHA-256 校验和（当前格式版本 4，包含任务、笔记、笔记本与标签、笔记标签关系、笔记历史版本、笔记互链索引、关联与回收站；仍可读取版本 1 / 2 / 3 旧备份——恢复旧备份同样会把正文末尾的旧导入页脚还原成真实结构）；恢复前六步检查（格式 / 版本 / 校验和 / 字段 / 关联完整性 / 数量）；恢复前自动生成恢复前备份，单事务整体替换、不合并；跨窗口保存协调（备份 / 恢复前先完成主窗口未保存编辑）；数据无法打开时不删除原文件，改名保留并进入恢复向导（从备份恢复 / 退出）。
- **每日本地快照**：每天自动在数据目录里留一份完整备份，只保留最近 7 份，不需要记得去点（设置 → 数据管理 可关；「立即创建快照」随时可点）。快照是普通的备份文件，可以直接用「从备份恢复…」恢复。
- **回答里的笔记链接（v0.4.0）**：助手提到或创建的笔记在回答里是可点击的链接——点击跳到对应笔记；引用精确到章节或某句原文时（`#h=章节标题` / `#t=一句原文`），打开后自动滚动定位并高亮；回答里的《精确标题》也会自动识别成链接；引用不存在时明确提示、不假装跳转。
- **Agent 结合（可选，默认关闭；模型配置后助手可使用可关闭的联网与浏览器工具）**：
  - **内置 AI 助手**：侧栏「助手」页；支持 OpenAI 兼容（Chat Completions）与 Anthropic（Messages）两种提供方，可配置 Base URL、模型与 API Key（只存本机数据库、只回显尾号、不进备份），常用国产模型有预设可一键填端点；模型循环由独立的 **rig-harness 0.47.2** headless 助手进程（`chronote-agent.exe`）承担，支持流式文字回复、工具活动提示、会话日志恢复（rig-memory `DirStore`）与上下文压缩；界面展示经 `agent-stream` / `agent-activity` 事件实时更新：发送即显示用户消息，助手文字分段流式出现并按受限 Markdown 渲染，一回合里的工具调用收成一条**过程线**（回合进行中报告进度，结束后收成人话摘要，点开看每一步与明细），整轮结束后换成正式消息；回合可停止、可重新生成，支持多会话与对话导出；接口 / 网络错误先给一句能照着做的说明并附原文，不伪造成功。
  - **本地 MCP 接入**：默认关闭；开启后只监听 `127.0.0.1:<port>`，Bearer Token 认证，无状态 Streamable HTTP JSON-RPC（initialize / ping / tools/list / tools/call）；提供 `chronote --mcp-bridge` stdio 桥与可复制的客户端配置；可改端口、重置 Token、停用并立即关闭端口，重启自动恢复上次启用状态。
  - **共享 35 个工具**：13 只读（含工作区概览、笔记历史版本、笔记标题大纲与联网检索 / 网页读取）、12 直接写入（任务 / 笔记 / 笔记历史恢复 / 关联 / 恢复）、6 本机浏览器操作、4 高风险（任务 / 笔记移入回收站、永久删除）。普通读写直接执行；移入回收站与永久删除（及永久删除校验）在主窗口弹确认卡片，拒绝 / Esc / 遮罩 / 180 秒超时都不执行。详见 [Agent 接入指南](docs/agent-integration.md)。
  - **联网搜索与本机浏览器（S13，设置 → 助手 可分别关闭）**：`web_search` 免密钥解析必应结果页（标题 / 链接 / 摘要，最多 10 条）；`web_fetch` 读取公开网页正文（仅公网 http/https 80/443、拒绝本机与内网地址、重定向逐跳复核、2 MB 上限、HTML→纯文本）；`browser_navigate` / `browser_snapshot` / `browser_click` / `browser_type` / `browser_scroll` / `browser_close` 通过本机回环 CDP 操作一个助手专用的 Microsoft Edge / Google Chrome 实例（独立配置目录，不读取日常浏览器登录态；默认可见窗口）。关闭开关后工具从助手与 MCP 清单隐藏并拒绝调用，关闭浏览器开关会立即关闭专用浏览器。
- **在线升级（默认开启）**：启动后约 4 秒自动检查（之后每 6 小时）GitHub Releases 最新版本；发现新版本自动下载、用内置公钥校验 minisign 签名、通过既有保存握手协调主窗口未保存编辑，然后以 passive 模式启动 NSIS 安装器（仅进度条、无需点击，`/R` 自动重启新版本）；主窗口右下角显示下载 / 安装进度，自动检查失败不打扰主窗口；自动检查固定开启（设置 → 关于 页可手动「检查更新」，失败时附「打开发布页面」）。签名发布与密钥说明见 [在线升级与发布流程](docs/release-update.md)。
- **快捷键与快速录入**：修饰键快捷键——Ctrl+N 新建任务（聚焦快速录入）、Ctrl+1 … Ctrl+6 切换页面、Ctrl+E 切换笔记编辑 / 预览、Ctrl+F 聚焦搜索、Ctrl+K 打开命令面板；集中维护的快捷键清单，按 `?`（或侧栏「快捷键」入口）打开速查面板（主窗口与设置窗口均支持，输入框内不拦截）；把任务 / 笔记移入回收站后的提示条提供「撤销」；任务页新建行支持轻量日期解析（今天 / 明天 / 后天、周X / 下周X / 本周X、M 月 D 日 / YYYY 年 M 月 D 日）并内联高亮日期词，自动日期胶囊可点击日历覆盖或一键清除（清除后日期词保留在标题里）。
- **命令面板（Ctrl+K；第三批「效率入口」，v0.2.7）**：统一入口——23 条命令（前往页面、新建任务 / 笔记、快速捕获、外观、设置的各分区、立即创建本地快照、打开快捷键速查……），同时跨对象搜索任务（标题或描述）与笔记（标题或正文），各取前 5 条；按「名称开头 > 名称包含 > 只在关键字里」排序；↑ ↓ 选择、Enter 执行、Esc / 点遮罩 / 再按一次 Ctrl+K 关闭并把焦点还给入口；选中任务打开详情，选中笔记进入笔记页；侧栏有鼠标入口。
- **快速捕获（第三批「效率入口」，v0.2.7）**：在任何一个应用里按下全局热键（缺省 `Ctrl+Shift+Space`，设置 → 常规 可改可关），弹出一个小输入框；写一句、回车就记到「今天」，句子里带日期词（如「周五 交报告」）自动安排到那天，主窗口的列表随之刷新。按 Esc 收起；有草稿时点到别处不会丢（再按热键把它叫回来）。热键至少要带一个修饰键；被别的程序占用时设置里如实显示。
- **系统托盘**：主窗口关闭按钮默认把窗口收进系统托盘（应用留在后台，助手与本地 MCP 继续可用；设置 → 常规 可关掉，关掉后点关闭即退出）；左键点托盘图标显示主窗口；右键菜单（应用自己的小窗口，样式与应用内菜单一致）：显示主窗口 / 新建任务 / 前往各页面 / 设置 / 退出时简。托盘「退出」与关闭窗口走同一套未保存内容处理（详情三选 / 笔记先落盘）后才退出。Windows 11 默认把新图标收在任务栏「^」隐藏图标区，可拖到常显区。
- **体验**：仅键盘可完成主流程（Tab / Shift+Tab / Enter / Esc / 方向键）；窄窗口（最小 820×560）图标侧栏、周视图纵向堆叠、整宽详情层；`prefers-reduced-motion` 支持；界面零网络请求（CSP 仅允许 IPC；`ui/src` 无网络调用或 URL 字面量）。
- **出了问题能查**：应用日志（数据目录下 `logs/app.log`，超过 1 MiB 自动轮转；只记事件与错误，不记任务 / 笔记内容，不含 API Key）与崩溃记录；设置 → 数据管理「导出诊断信息…」把版本、数据概况、更新与助手设置、最近的日志整理成一个 JSON 文件——只保存到你指定的位置，不上传，不含 API Key 与任务 / 笔记内容。

## 技术栈与架构

| 层 | 技术 | 位置 |
| --- | --- | --- |
| 领域核心（纯逻辑，不依赖 Tauri） | Rust、chrono、serde | `crates/chronote-core` |
| 存储（SQLite WAL，`BEGIN IMMEDIATE` 事务） | Rust、rusqlite（bundled）、sha2 | `crates/chronote-storage` |
| 受限 Markdown 渲染 | Rust、pulldown-cmark | `crates/chronote-markdown` |
| 桌面应用壳（IPC 命令、状态、窗口、对话框、Agent 网关 / MCP / 在线升级 / 联网与浏览器工具） | Tauri 2、tauri-plugin-single-instance / opener / dialog、tauri-plugin-updater 2.14.1、reqwest 0.13（blocking + native-tls + system-proxy）、tiny_http、regex、encoding_rs、tungstenite 0.29（本机 CDP）、base64 | `src-tauri` |
| 助手运行时（headless，不依赖 Tauri） | Rust、rig-harness / rig-ecs / rig-basics / rig-core / rig-memory 0.47.2、Bevy 0.20.1（无渲染）、tiny_http | `crates/chronote-agent` |
| 界面 | React 19、TypeScript、Vite（npm） | `ui` |

依赖方向只能自上而下：

```text
ui ──IPC──▶ src-tauri ──▶ chronote-storage ──▶ chronote-core
                │                                   ▲
                ├────▶ chronote-markdown            └─（core 不依赖本仓 crate）
                │  本机回环（127.0.0.1 + Bearer Token）：工具网关 / 事件
                ▼
        chronote-agent.exe（rig-harness headless，不依赖 Tauri / 不直接访问 SQLite）
```

- 列表口径只在 `chronote-core` 的投影函数中实现；前端不做业务判定，SQL 不重复写口径（笔记正文 `LIKE` 搜索除外）。
- 每次写操作一个事务，提交成功后才整体替换内存快照；失败时快照不动。
- 时间通过 `Clock` 注入；存储层接收 UTC RFC 3339 毫秒时间戳。

## 环境要求

- Windows 10 / 11 x64，WebView2 Runtime
- Rust 工具链（**1.98.1**，见 `rust-toolchain.toml`；MSVC 目标）与 Cargo（rig-harness 0.47.2 要求 ≥ 1.97.1）
- Node.js（已验证 24.x）与 npm
- 注意：`tauri-plugin-dialog` 当前固定 `=2.6.0`（与前端 `@tauri-apps/plugin-dialog` 配套；升级需单独评估）

## 快速开始

在仓库根目录执行：

```bash
# 1) 安装前端依赖并构建 ui/dist
npm --prefix ui ci
npm --prefix ui run build

# 2) 构建助手进程与应用壳（内嵌 ui/dist；两个 exe 输出到同一 target 目录）
cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2
```

> 以上命令构建本地可运行的应用壳，不需要更新签名密钥。构建带更新签名的 NSIS 安装包 / 发布新版本请见 [在线升级与发布流程](docs/release-update.md)。

构建产物为 `chronote.exe` 与同目录的 `chronote-agent.exe`（路径取决于 Cargo target 目录配置），直接运行 `chronote.exe` 即可。首次启动为空数据目录，不预置示例数据或欢迎笔记。

> 编译资源提示：所有会编译的 Cargo 命令请显式加 `--jobs 2`，不要并行运行多个 Cargo 构建；开发机曾因 Cargo 高并发导致整机卡死。
>
> 可选 Agent：启动后到「设置 → 助手」配置模型提供方 / Base URL / 模型 / API Key 即可使用内置助手；同页「联网与浏览器」可开关联网搜索 / 网页读取（默认开）与本机浏览器操作（默认开，需本机安装 Microsoft Edge 或 Google Chrome）；本地 MCP 默认关闭，启用后仅监听本机回环地址。详见 [Agent 接入指南](docs/agent-integration.md)。在线升级：到「设置 → 更新」可开关自动更新、手动检查或查看错误；发布新版本见 [在线升级与发布流程](docs/release-update.md)。系统托盘：点主窗口关闭按钮默认收进托盘，右键托盘图标选「退出时简」才退出（设置 → 常规 可关掉「关闭主窗口时收进托盘」）。自动化 / 便携可用 `CHRONOTE_DATA_DIR` 指定独立数据目录。应用每天自动在数据目录的 `backups/` 下留一份本地快照（保留最近 7 份，设置 → 数据管理 可关）。

## 测试与质量门

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --jobs 2 -- -D warnings
cargo test --workspace --jobs 2
bash scripts/structure-guards.sh
npm --prefix ui run check      # tsc --noEmit + eslint + node --test
npm --prefix ui run build
```

- Rust 工作区测试：**284 通过 / 3 忽略**（src-tauri 85 项、chronote-agent 21 项、chronote-core 59 项、chronote-markdown 47 项、chronote-storage 72 项；忽略项为 `chronote-storage` 的 release 手动性能探针 `perf_probe_snapshot_and_write`、`perf_probe_notes_history_backup`、`perf_probe_note_search_scaling` 与 `chronote-markdown` 的 `perf_probe_render_reported_overhead`，`cargo test --release -p chronote-storage --jobs 2 perf_probe -- --ignored --nocapture`）。
- 前端单测：**136 项**（`node --test`；含合约镜像、格式化、快速录入日期、分组、键位、笔记、笔记范围筛选、更新状态、搜索调度、助手实时对话、过程线与工具呈现、菜单与托盘载荷、列表行、回顾、图标、品牌、双向关联、备份、主题、设置窗口、命令面板、印象笔记导入文案等）。
- 结构守卫：禁止 `unsafe`、纯逻辑 crate 不依赖 Tauri、前端零网络、能力逐项授权、依赖版本只在根 `Cargo.toml` 声明、字体分片与许可证齐全、外联跟随系统代理 / 回环 `no_proxy()`、界面调用的 IPC 命令与应用壳注册的命令逐个对齐。
- 真机走查（WebView2 调试端口 + CDP）覆盖全部验收场景，记录与截图见 [`docs/reports/`](docs/reports/)。S12 / S13 真机 E2E：历史版本 Mock 走查 51 / 51、真实必应搜索 + 公网网页读取 4 / 4、可见窗口浏览器模式 5 / 5（见 `docs/reports/S12-note-revisions.md`、`docs/reports/S13-web-browser.md`）。性能实测（release，10,000 任务 / 1,000 篇平均 5,000 字符笔记）全部预算内，详见 [`docs/reports/S8-polish-acceptance.md`](docs/reports/S8-polish-acceptance.md)。系统托盘真机走查 29 / 29（见 `docs/reports/system-tray-2026-12-22.md`）。清账与稳 / 地基：在线升级退出收尾 20 / 20、遗留实例清扫 14 / 14、界面 14 / 14 + 48 / 48（见 `docs/reports/cleanup-foundation-2026-12-24.md`）。

## 数据与隐私

- 数据目录：`%LOCALAPPDATA%\com.chronote.app\`（`chronote.db`，SQLite WAL，独占锁 + 单实例）；开发 / 测试或便携场景可用环境变量 `CHRONOTE_DATA_DIR` 指定独立目录。数据目录里还有：每日本地快照 `backups\chronote-auto-*.json`（保留最近 7 份，可关）、应用日志 `logs\app.log`（自动轮转；只记事件与错误，不含任务 / 笔记内容与 API Key）、助手进程的日志与会话 `agent\`。
- **诊断信息只在本机**：设置 → 数据管理「导出诊断信息…」把排查需要的现场写成一个 JSON 文件到你指定的位置；应用自己不上传它。文件不含 API Key、令牌与任务 / 笔记内容（已知的密钥、`Bearer` 令牌与长十六进制串在写出前替换成 `***`）。
- **默认联网范围**：界面层始终不直接联网（结构守卫强制 `ui/src` 不含网络调用与 URL 字面量）。网络只发生在 Rust 后端：
  - **在线升级（默认开启，固定开启）**：启动后约 4 秒检查一次（之后每 6 小时）GitHub Releases 公开端点 `latest.json`，发现新版本才下载安装包；只读取公开清单与安装包，不上传任何任务、笔记或本机信息。设置 → 关于 的版本号旁可手动「检查更新」。
  - **可选 Agent**：仅在配置模型端点并发送消息，或启用本地 MCP 时发生；本地 MCP 只监听回环地址。配置模型并发送消息后，助手可调用联网搜索（向必应发送关键词）、网页读取（仅公网地址）与助手专用浏览器（独立配置目录，不读取日常浏览器）——可在 设置 → 助手 → 联网与浏览器 分别关闭；请求跟随系统代理，均在 Rust 侧发生。
- **可选的 Agent 结合**：只有用户在设置 → 助手主动保存模型配置并发送消息后，Rust 后端才会把会话、工具定义与工具结果发送到该模型端点；API Key 仅存本机 `meta.agent_api_key`，界面只显示尾号提示，不写入完整备份。本地 MCP 默认关闭，启用后仅监听本机回环地址并要求 Bearer Token；移入回收站 / 永久删除必须经主窗口确认卡片。没有账号、同步、云协作、附件、提醒等功能。详见 [SECURITY.md](SECURITY.md) 与 [Agent 接入指南](docs/agent-integration.md)。
- **在线升级**：更新包来自固定 GitHub Releases 端点并必须通过内置公钥的 minisign 签名校验才会安装；签名私钥不入库（本机 `%USERPROFILE%\.tauri\chronote.key` 与 GitHub Secret 管理）；安装前通过跨窗口保存握手处理未保存编辑，取消则中止安装。详见 [在线升级与发布流程](docs/release-update.md)。
- 笔记 Markdown 预览仅输出白名单元素：原始 HTML 丢弃、图片只保留替代文字、链接仅放行 `http` / `https` 且由系统浏览器打开。
- 备份文件为 UTF-8（无 BOM）JSON，包含全部任务、笔记、笔记历史版本、关联、时间信息与回收站对象；不含窗口状态、搜索条件与 `meta`。当前备份格式版本 3，兼容读取版本 1 / 2 旧备份（校验与恢复规则见技术方案 §7、§19.2、§31.3）。

## 目录结构

```text
chronote/
├─ crates/
│  ├─ chronote-core/      领域实体、校验、状态流转、排序、搜索与全部页面投影
│  ├─ chronote-storage/   SQLite 建表 / 迁移、CRUD、事务、快照、备份恢复
│  ├─ chronote-markdown/  受限 Markdown → 白名单安全 HTML
│  └─ chronote-agent/     rig-harness headless 助手进程（模型循环 / 会话恢复 / 压缩 / 流式；工具经回环交回应用壳）
├─ src-tauri/             Tauri 2 应用壳：IPC 命令、状态、窗口、能力配置、Agent 网关 / MCP / 工具层
├─ ui/                    React 19 + TypeScript + Vite 前端（src、tests、public/fonts、public/brand）
├─ .github/               CI（Windows 门禁）、issue / PR 模板、dependabot
├─ SECURITY.md / CONTRIBUTING.md / THIRD_PARTY_NOTICES.md
├─ fixtures/contract/     契约夹具（Rust serde 类型 ↔ 前端 TS 镜像）
├─ scripts/               结构守卫、字体 / 图标资源脚本、发布版本校验与 latest.json 生成
├─ docs/                  产品、技术、界面设计文档与各切片验收记录
├─ 原型/                  单文件视觉原型（评审用）
├─ AGENTS.md              仓库开发约定与红线
└─ README.md
```

## 文档索引

- [产品设计 v0.1](docs/product-design-v0.1.md) —— 需求权威（规则 5.x～8.x、验收 AC-01～AC-38）
- [技术方案 v0.1](docs/technical-design-v0.1.md) —— 分层、数据模型、事务边界、IPC、备份格式、测试矩阵、实施切片
- [界面设计 v0.3](docs/ui-design-v0.3.md) —— 令牌、字阶、布局、控件、主题、动效与状态表（当前界面权威；含 S9～S28 扩展节）
- [发布检查单](docs/release-checklist.md) —— 打 tag 之前逐项确认：自动化门、真机走查、必须由所有者亲手做的壳层交互
- [Agent 接入指南](docs/agent-integration.md) —— 内置助手配置、35 个共享工具（含联网搜索 / 网页读取 / 本机浏览器 / 笔记大纲）、本地 MCP / stdio 桥配置与确认语义
- [在线升级与发布流程](docs/release-update.md) —— 更新签名密钥、GitHub Release 发布、自动升级行为与排查
- [安全策略](SECURITY.md) / [贡献指南](CONTRIBUTING.md) / [第三方许可说明](THIRD_PARTY_NOTICES.md)
- [单文件原型](原型/chronote-主界面.html) —— 视觉与交互原型
- [验收记录](docs/reports/)：
  - S0 地基：`S0-foundation.md`
  - S1 任务与今日：`S1-tasks-today.md`
  - S2 计划：`S2-plan.md`
  - S3 笔记：`S3-notes.md`
  - S4 双向关联：`S4-links.md`
  - S5 回顾：`S5-review.md`
  - S6 回收站与设置窗口：`S6-trash-settings.md`
  - S7 备份与恢复：`S7-backup-restore.md`
  - S8 打磨与验收：`S8-polish-acceptance.md`
  - S9 Agent 结合与体验增强：`S9-agent-enhancements.md`
  - S10 在线升级：`S10-online-update.md`
  - S11 rig-harness 助手运行时：`S11-harness-runtime.md`
  - S12 笔记历史版本：`S12-note-revisions.md`
  - S13 联网搜索与本机浏览器：`S13-web-browser.md`
  - 性能优化 P0～P6：`perf-optimization-2026-12-21.md`
  - 系统托盘：`system-tray-2026-12-22.md`
  - 清账与稳 · 地基（含搜索数据量探针）：`cleanup-foundation-2026-12-24.md`
  - 效率入口（第三批：表格、搜索、Markdown 导出、命令面板、快速捕获；v0.2.7）：`efficiency-2026-12-25.md`
  - 个人知识库：结构与链接（方向 A + B；v0.5.0）：`knowledge-base-2027-01-01.md`
- [AGENTS.md](AGENTS.md) —— 开发约定、红线、常用命令与切片状态

## 当前状态

版本 `0.2.6`：GitHub Release [v0.2.6](https://github.com/lomehong/Chronote/releases/tag/v0.2.6) 已于 2026-12-25（UTC 2026-12-24T16:35:36Z）发布，包含**清账与稳**（在线升级的退出收尾、更新器插件升到 2.14.1、更新失败时的降级指引、助手浏览器遗留实例清扫、回顾页「安排到今天」、首用提示）与**地基**（应用日志与崩溃记录、每日本地快照、诊断信息导出、修饰键快捷键 Ctrl+N / Ctrl+1～6 / Ctrl+E / Ctrl+F）；安装包签名与内容校验 7 / 7，见 `docs/reports/cleanup-foundation-2026-12-24.md` §10。此前的 `v0.2.5`（[v0.2.5](https://github.com/lomehong/Chronote/releases/tag/v0.2.5)）已于 2026-12-22（UTC 2026-12-22T13:00:30Z）发布，修复 **v0.2.4 上托盘右键菜单把应用卡死**（原生菜单在 Windows 11 隐藏图标区会进入点不动、关不掉的状态并卡住主线程；菜单改为应用自己的窗口）与**助手回合内不实时显示**（现在发送即显示用户消息、文字分段流式出现、工具调用即时入列）；安装包签名与内容校验 7 / 7，见 `docs/reports/system-tray-2026-12-22.md` §9。此前的 `v0.2.4` 已于 2026-12-22（UTC 2026-12-22T10:39:42Z）发布，包含**系统托盘与菜单**（主窗口关闭按钮默认收进托盘、右键菜单 显示主窗口 / 新建任务 / 前往 / 设置 / 退出，设置 → 常规 可关）、**笔记默认进预览**与**助手联网能力的会话一致性**（修复旧会话里模型沿用「没有联网能力」回答的问题）；安装包签名与内容校验 7 / 7，见 `docs/reports/system-tray-2026-12-22.md` §7。此前的 `v0.2.3` 已于 2026-12-21（UTC 2026-12-21T14:39:07Z）发布，包含**性能优化 P0～P6**与**长中文布局变慢的根因修复（中文字体合并为单文件）**，并去掉了关于页版本号后的「（首版）」（安装包解包版真机冒烟 9 / 9，见 `docs/reports/perf-optimization-2026-12-21.md` §8）。此前的 `v0.2.2`（2026-12-21）包含 **S12 笔记历史版本**与 **S13 联网搜索 / 本机浏览器**（S12 见 `docs/reports/S12-note-revisions.md`，S13 见 `docs/reports/S13-web-browser.md`）。`v0.2.1` 发布于 2026-12-20，修复了应用内更新器不读取 Windows 系统代理导致慢速网络下升级失败的问题（reqwest 启用 `system-proxy`、错误根因展开、下载自动重试最多 3 次、连接 / 卡死超时替代 300 秒硬上限、回环客户端 `no_proxy()`；详见 `docs/reports/S10-online-update.md` §8–§9）。

实施切片 **S0～S13 全部落地并验收**，并在 2026-12-21 完成**性能优化 P0～P6**（`docs/reports/perf-optimization-2026-12-21.md`）、2026-12-22 落地系统托盘（`docs/reports/system-tray-2026-12-22.md`）：存储层摘录 / 历史摘要缓存与任务空转检测、搜索防抖、笔记列表虚拟化、助手流式增量合并，以及长中文布局超线性变慢的根因修复（中文字体由 unicode-range 切片合并为单文件）。release 实测（10k 任务 / 1k 笔记，p95）：10 万字笔记输入到绘制 41–48 ms、搜索含防抖 266–280 ms、历史版本列表打开约 10 ms、页面切换 54–62 ms，全部在预算内；可用 `node scripts/perf-ui-smoke.mjs` 复测。

自动化（v0.2.7）：Rust **207 项测试通过**（+4 手动性能探针忽略项）、前端 **101 项单测**、结构守卫、fmt / clippy 与真机自动化走查（S12/S13 Mock 51 / 51、真实必应 + 公网读取 4 / 4、可见窗口浏览器 5 / 5、笔记列表虚拟化 9 / 9、在线升级退出收尾 20 / 20、遗留实例清扫 14 / 14）全部通过；产品文档 AC-01～AC-38 逐条核对完成。未验项（真实模型端点在线调用、实际 NSIS 安装向导运行、上下文压缩真机触发、真实 NSIS 安装重启、真实模型 + 实时必应联调、安装版 S12/S13 复测等）已在 S9～S13、性能优化与系统托盘报告中列明。

v0.2.6 的两批改动（技术方案 §24 / §25）在发版前由所有者用调试构建亲手确认了发布检查单第 3 节；未验项与后续事项见 `docs/reports/cleanup-foundation-2026-12-24.md` §10（其中发布流水线里的解包冒烟在 GitHub 的 Windows runner 上缺 WebView2 运行时，暂时跑不通）。

v0.2.7（2026-12-25）发布**第三批「效率入口」**（所有者批准；技术方案 §26 / 界面设计 S20）：GFM 表格渲染、任务搜索扩到描述、笔记导出为 Markdown（单篇 / 全部笔记）、命令面板（Ctrl+K）、快速捕获（全局热键 + 独立小窗）。自动化门（Rust 207 项 / 前端 101 项单测）、真机走查（本批 58 / 58，回归 119 / 119）与性能冒烟两遍全部通过；发布检查单第 3 节本批新增的真人确认项（真实热键等）未逐项确认，见 `docs/reports/efficiency-2026-12-25.md`。

v0.2.8（2026-12-26）按所有者要求**合并设置里的「更新」与「关于」**并收敛为极简更新入口（技术方案 §17 修订 / 界面设计 S21）：侧栏六节，关于页只有品牌卡——版本号旁一个「检查更新」链接，结果一行小字反馈（失败时附「打开发布页面」）；自动检查固定开启，设置里的自动更新开关删除。前端 101 项单测、专项走查 10 / 10、回归 143 / 143 全部通过，见 `docs/reports/settings-about-merge-2026-12-26.md`。

v0.2.9（2026-12-26）发布**第四批「助手真正可用 + 对话交互完善」**（所有者批准；技术方案 §27 / 界面设计 S22）：rig 0.47.2、国产模型预设（DeepSeek / Kimi / 智谱 / Ollama 一键填端点）、自定义模型「上下文窗口」设置（长对话自动压缩的时机落地）、助手回合可**停止**（保留已流出文字、显示用时）与**重新生成本回合**、回复按受限 Markdown 渲染、消息复制、多会话（新建 / 切换 / 删除，换模型不再清空对话）、工具行可展开看完整参数与结果、对话导出为 Markdown、接近上限提醒、`workspace_overview` 一次调用看清工作区、场景入口「今日简报 / 周回顾草稿」。走查 26 / 26、回归与全量门（Rust 214 项 / 前端 101 项）通过；**真实模型端点联调门发布时未过**（清单见 `docs/reports/assistant-usability-2026-12-26.md` §6，待补验）。

v0.2.10（2026-12-27）发布**助手页重设计**（所有者要求）（技术方案 §28 / 界面设计 S23）：对话按「文档」排——用户的话是右侧气泡，助手的回答不套气泡、居中一列、一行约 45 个汉字；一回合里的工具调用收成一条**过程线**（人话摘要 → 带竖轨的步骤「动作 · 对象 · 结果」→ 按形状排的明细，不再是系统名与一堵 JSON），回合进行中报告进度；工具栏收成「对话切换 + 更多」两个菜单；输入区一张卡；模型接口失败时先给一句能照着做的话。走查 191 / 191、全量门（Rust 217 项 / 前端 115 项）通过；所有者看过助手页的观感之前即指示发版，见 `docs/reports/agent-page-redesign-2026-12-27.md`。

**从印象笔记导入**（2026-12-27，所有者要求，v0.2.11 发布；技术方案 §29 / §30 / 界面设计 S24 / S25）：设置 → 数据管理里选印象笔记 / Evernote 导出的 `.enex` 文件导入笔记，或用印象笔记的开发者 Token 直接从账号导入（官方只读接口、限速与限流等待、分批落库、Token 不保存）——保留原来的创建与更新时间，笔记本 / 标签 / 原文链接记在正文末尾，图片与附件不导入，按标题 + 创建时间去重；印象笔记 2022 年起导出的 `.notes` 是加密的，会明确提示读不了。文件导入走查 26 / 26（含一个真实的加密导出文件）、账号导入走查 25 / 25 用所有者的真实账号（21 个笔记本 2562 条，全量 456 条后限流中止的分支与转换质量 457 条 0 降级都验过），全量门（Rust 274 项 / 前端 123 项）通过，见 `docs/reports/evernote-import-2026-12-27.md` 与 `docs/reports/evernote-account-import-2026-12-27.md`。

v0.5.0（2027-01-01，所有者批准）**个人知识库：结构与链接**（方向 A + B；技术方案 §33 / 界面设计 S28）：正文里的笔记链接可点跳转与章节 / 文字定位；笔记底部「链接到这篇的笔记」（反向链接）与「提到了这篇但未链接」（未链接提及 →「转为链接」）两组；分层标签树（`/` 层级、折叠、父含子筛选、重命名级联）；日期筛选；已保存的搜索（侧栏区 + 命令面板 23 条）；`get_note_outline` 工具（35 个）。数据库结构变更：schema v3 → v4（新增 `note_links` 派生索引表，升级首次打开自动回填）、备份格式 v3 → v4；回滚方式：恢复升级前的备份。全量门（Rust 309 项 / 前端 151 项）、专项走查 41 / 41、回归 10 / 10 通过；perf 两遍中第二遍全部预算达标（第一遍仅 `input_to_paint_100k` p95 51ms 比预算高 1ms，median 41–44ms，属环境抖动），见 `docs/reports/knowledge-base-2027-01-01.md`。

v0.5.1（2027-01-01）修正笔记页的两处界面问题（界面设计 S28.8）：笔记本栏顶部与右侧阅读区顶部（标题上方留白）现在都能拖窗口 / 双击最大化；笔记正文（预览与编辑）去掉了居中的 760px 版心，宽窗口下铺满整栏。无数据库结构变更（schema v4 / 备份 v4）；回滚方式：直接覆盖安装 v0.5.0。见 `docs/reports/knowledge-base-2027-01-01.md` §9。

v0.5.2（2027-01-01）**窗口与布局记忆**（技术方案 §34 / 界面设计 S29）：关掉再打开，主窗口回到关闭前的位置、大小与最大化状态；笔记页的侧栏开合与笔记本栏宽度也一并记住（保存的位置整个在屏幕外时自动回默认，显示器布局变了也不怕）。无数据库结构变更（schema v4 / 备份 v4）；回滚方式：直接覆盖安装 v0.5.1。见 `docs/reports/knowledge-base-2027-01-01.md` §10。

## 字体与许可

界面捆绑 **Inter Variable**（拉丁）与 **Noto Sans SC Variable**（中文子集，单个文件覆盖约 9,400 个常用码点，生僻字由系统字体兜底），均采用 SIL Open Font License 1.1；许可证原文随字体位于 `ui/public/fonts/`（`LICENSE-Inter.txt`、`LICENSE-NotoSansSC.txt`）。其余第三方组件许可见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)；仓库项目代码的许可证尚未声明。
