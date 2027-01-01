# 个人知识库：结构与链接验收记录（2027-01-01；v0.5.0 发布）

技术方案 §33 / 界面设计 S28。方向 A「结构与链接」全做 + 方向 B「Agent 检索层」的 `get_note_outline`。

## 0. 概要

所有者在 2027-01-01 提出「设计个人知识库」并要求从 GitHub 找灵感——要一个**给人用、也对个人助理型 Agent 友好**的知识库。调研（Obsidian 的反向链接 / 未链接提及 / 嵌套标签 / 保存搜索；Logseq、Anytype 的标签即类型；思源、Trilium；Basic Memory 的「Markdown 正文 + MCP」双接口；Khoj 的本地检索）后定下三层方向：**A 结构与链接**（本批全做）、**B Agent 检索层**（`get_note_outline` + 提示词规则 10 联动）、**C 语义层（向量检索）缓行**。所有者选定的取舍：未链接提及按「标题 + 《书名号》引用」判定；笔记互链**写进正文**（正文是唯一真相）；本批做方向 A 全做。

本批交付：正文里的笔记链接可点跳转与章节 / 文字定位；笔记底部「链接到这篇的笔记」（反向链接，可解除）与「提到了这篇但未链接」（未链接提及，可一键转为链接）；分层标签（`/` 建树、折叠、父含子筛选、重命名级联）；日期筛选（任意 / 本年 / 去年 / 自定义 × 更新 / 创建）；已保存的搜索（`meta.saved_searches`，侧栏区 + 命令面板 23 条）；`get_note_outline` 工具（34 → 35）；**schema v3 → v4**（`note_links` 派生索引 + 迁移回填）、**备份 v3 → v4**。

## 1. 数据层（schema v4、备份 v4）

- `SCHEMA_VERSION = "4"`；新表 `note_links(id, from_note_id → notes CASCADE, to_note_id → notes CASCADE, anchor DEFAULT '', created_at, UNIQUE(from_note_id, to_note_id, anchor))` + `note_links_from` / `note_links_to` 索引；全新库的 `SCHEMA_SQL` 含此表。
- **迁移链重构**：`Some(version @ ("1" | "2" | "3"))` 单事务逐级升级——v1 补 `note_revisions`；v1/v2 建笔记本 / 标签三表 + 默认笔记本回填 + 页脚迁移；所有分支最后建 `NOTE_LINKS_SQL` + `backfill_links_tx`（扫全库正文解析 `chronote-note://` 链接建索引）→ 版本号写 4。未知版本（5+）照旧拒绝。
- **备份 v4**：`VERSION = 4`；`BackupData` / `BackupCounts` 增 `note_links`（`default + skip_serializing_if`，旧校验和不变）；`check_structure` 校验 id 唯一 / 时间戳 / 两端存在 / 三元组不重复；`version < 4` 出现链接段拒绝；恢复时先 `DELETE FROM note_links`，备份带链接逐行插入、不带则 `backfill_links_tx` 回填；**`from_v3` 为字面量 `>= 3`**（恢复 v3 备份不重跑页脚迁移）。
- **三陷阱**对应的测试：① v3 库（手造：v4 库里 `DROP TABLE note_links` + 版本改回 3）升级到 4 时回填索引且**不重跑页脚迁移**（正文里像页脚的文字原样保留）；② v3 备份（清掉链接段 + 版本改 3）恢复后按正文回填索引、**不重跑页脚迁移**、不建出页脚里的笔记本；③ `contract.ts` 的 `BackupCounts` 镜像补上 v0.3.0 起缺的 `notebooks` / `tags` / `note_tags` 并加 `note_links`（`contract.test.mjs` 的字段清单同步）。
- 新增存储测试（`note_links_test.rs` + `backup_test.rs` 追加 + `mentions.rs` 单测）：保存同步索引 / 去链接清索引、指向不存在目标不建索引、移回收站保留索引、永久删除级联；`note_link_add` 书名号优先 / 记历史版本 / 已含同目标链接空转、`note_link_remove` 还原文字再记历史；未链接提及排除自己与已链接来源、写完即刷新缓存、改标题后旧提及消失、回收站来源不算；`tag_rename` 级联（含冲突整体回滚、按段前缀不误伤 `AIO`）；备份 v4 往返保留锚、v3 备份恢复回填、悬空 / 重复 / 低版本带链接段拒绝。

## 2. 存储与 core

- `note_links.rs`：`parse_note_links`（`pulldown-cmark` 事件流：只认 `Tag::Link` 的 `dest_url`，代码块 / 行内代码不算；scheme 大小写不敏感；同目标同锚去重）、`sync_note_links_tx`（删旧行再插；目标不存在静默跳过）、`backfill_links_tx`、`links_to_tx` / `links_from_tx` / `link_by_id_tx`、`strip_links_to`（`into_offset_iter` 精确取区间，从后往前还原成链接文字）；`Db::note_links_around / note_link_add / note_link_remove`。`insert_note_row`、`update_note`、`restore_note_revision`、`import_notes`（批次结束后回填）、`restore_backup`、迁移均接入同步。
- `mentions.rs`：`Db::note_mentions(note_id)`（`LIKE` 粗筛 + Rust 精确判定；书名号优先；排除自己与已链接来源整篇；摘要前后各 28 标量、空白折叠、`【】` 包住完整命中段）；`Db.mentions_cache` 按目标笔记缓存，任何笔记的标题 / 正文 / 回收站状态 / 删除变化后整体清空（`create_note` / `create_note_in` / `update_note(changed)` / `restore_note_revision(changed)` / `trash_note` / `restore_note` / `purge_note` / `create_note_linked` / `import_notes` / `restore_backup` / `perf_seed` 调用 `clear_mentions_cache`）。
- `tags.rs::tag_rename`：同事务级联（自己改新名，所有 `旧名/…` 子孙改 `新名/…`；新子标签名超 50 标量 → validation；与集合外已有标签重名 → validation，整体回滚）。`chronote-core::tag` 新增 `tag_ancestors` / `tag_in_scope` 纯函数 + 单测。
- `chronote-markdown::outline(body) -> Vec<OutlineHeading { level, text }>`（原始 Markdown 的 h1–h6 保真；代码块不算；行内代码 / 强调只取文字、空白折叠、空标题跳过、软换行当一个空格）+ `tests/outline.rs` 4 项。
- core `views::links`：`NoteLinksView` 增 `note_links: Vec<LinkedNote>`（`link_id, note_id, anchor, broken`）与 `mentions: Vec<NoteMention>`（`note_id, kind: title|bracketed, excerpt`），空时 `skip_serializing_if` 不序列化（`note_links_view.json` 夹具未变、`contract.rs` 17 项照旧通过）；`broken` 语义：来源笔记在回收站（或快照里已找不到）。
- 壳测试数：`chronote` 86（+1 `get_note_outline_is_a_read_only_tool`）、`chronote-storage` 89（+9：6 个 `note_links_test` + 3 个备份测试）、`chronote-markdown` +4（outline）、`chronote-core` +2（tag 纯函数）、`chronote-agent` 21（提示词断言加 `get_note_outline`）。

## 3. 应用壳与工具

- `view_note_links` 改为 `async`：`spawn_blocking` 里快照读锁下只算任务关联与活笔记集合（随后放锁），再拿 `db.lock()` 调 `note_links_around` / `note_mentions` 填充两组；来源在回收站 → `broken: true`；笔记不存在 / 在回收站 → 空视图。
- 新命令 **4 个**（原计划的 6 个里 `note_mentions` / `note_outline` 不单独开 IPC：提及随 `view_note_links` 返回；`note_outline` 只作工具内部实现，界面没有第二个调用点——结构守卫第 8 条不允许没人调用的命令）：`note_link_add(noteId, targetId)`、`note_link_remove(linkId)`、`saved_searches_get()`、`saved_searches_set(json)`（形状校验：≤64 KiB、JSON 数组、≤100 项、每项非空字符串 id/name）。均注册进两处 `generate_handler` 列表。
- `get_note_outline(note_id)` 工具（只读，返回 `{ note_id, title, headings }`）——`tools.rs` 四处同步（`tool_defs` / `execute_tool` / `is_read_only` / 计数断言 34→35）；提示词规则 10 加「章节标题先用 get_note_outline 拿到，不要凭记忆写 #h= 链接」。`docs/agent-integration.md` 工具表（35 个 / 只读 13）同步。

## 4. 前端

- 正文链接可点：`handlePreviewClick` 认 `chronote-note://` → `openNoteLink`（§32 全套；`noteInScope` 现在含日期筛选）。点正文链接跳到目标笔记并高亮定位章节（走查 1–2）。
- `#note-links` 两组：反向链接芯片（标题 = 来源笔记标题；点击跳来源笔记——锚属于目标侧，不带过去；× 解除；回收站来源划线）；未链接提及行（来源标题 + 【】摘要 +「转为链接」）。成功 / 失败提示条；改完 `reloadStructure()` → `view_note_links` effect 重取（走查 3–14）。
- 分层标签：`tagTree.ts`（合成中间层、`total` 合计、`tagDescendantCount`）；侧栏树缩进 14px + 折叠箭头（`data-tag-path` / `data-depth` / `data-tag-id`）；选父标签 `tagInScope` 按 `/` 段前缀 + `scopeLabel` 加「（含子标签）」；标签管理按树形顺序 + 级联提示「将同时重命名 N 个子标签」+「按年份批量删除（两段式确认、只删 4 位数字顶层标签）」（走查 15–25）。
- 日期筛选：`NoteDateFilter` + `noteInDateFilter` / `dateFilterLabel` / `normalizeDateFilter`；`NoteDateFloat`（`FloatLayer` 新 kind `"noteDate"`：更新时间 / 创建时间、任意时间 / 本年 / 去年 / 自定义区间、两个原生 date 输入、起晚于止校验、清除筛选 / 应用）；列表头日历按钮 `#notes-date-btn`；范围芯片行日期芯片 `[data-date-chip]`；筛到 0 篇的「当前筛选下没有笔记 / 清除筛选」空状态（走查 26–31）。
- 已保存的搜索：`savedSearches.ts`（容错解析 / 序列化 / `matchesSavedSearch` 四项全等高亮 / `describeSavedSearch`）；侧栏「已保存的搜索」区（+ 钮、行 `data-saved-search`、管理入口）；保存 / 管理两个 Sheet（`SavedSearches.tsx`）；命令面板 21 → 23 条（`save-search` / `manage-saved-searches`）；`applyExternalRestore` 清范围 + 重读已保存搜索（走查 32–38）。
- 单测：前端 151 项（+15：`noteFilter` 前缀匹配 + 日期筛选 / `tagTree` 4 项 / `savedSearches` 5 项；`palette` 断言 23 条与「智能视图」；`contract` 字段清单）。`tsc --noEmit` / `eslint` 通过。

## 5. 全量门

- `cargo fmt --all --check` 通过。
- `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` 通过。
- `cargo test --workspace --jobs 2`：**308 项通过**（chronote 86 + chronote-agent 21 + core 2+17+25+17 + markdown 16+6+4+19+6 + storage 89；另有 4 个手动探针 / 性能探针忽略项）。
- `bash scripts/structure-guards.sh` 通过（含 IPC 命令名守卫：4 个新命令都被 `ui/src` 调用）。
- `npm --prefix ui run check`：tsc + eslint + node --test **151 项通过**；`npm --prefix ui run build` 成功。
- `cargo clippy -p chronote --release --jobs 2 -- -D warnings`：通过。

## 6. 走查

### 6.1 本批走查（隔离标识符 + 临时目录，`knowledge-base-e2e.mjs`）：**41 / 41**

覆盖并逐条断言：正文 `chronote-note://` 锚渲染与点击跳转、`#h=` 章节定位高亮；反向链接组 1 条 / 标题 / 未链接提及组（书名号优先）/ 【】摘要；点反向链接芯片跳来源笔记且不把目标侧锚带过去；「转为链接」改来源正文（优先改书名号那处、残留裸标题不影响）、留历史版本、提示条、反向链接组收入；「解除链接」还原文字、回未链接提及组、再留历史版本；分层标签树（AI→AI/硬件→AI/硬件/GPU 深度 0/1/2 与 AIO 另起根）、父计数含子孙合计 3、折叠 / 展开、选父标签芯片「#AI（含子标签）」+ 命中两篇不含 AIO / 无标签、标签管理树形顺序 + 级联提示「2 个子标签」+ 保存后 `workspace_snapshot` 全部改名 + 笔记标签跟着变 + 侧栏树同步；日期筛选面板四预设、去年 → 0 篇（「当前筛选下没有笔记」）、本年 + 创建 → 4 篇、自定义 2020 → 0 篇、自定义 2027 → 4 篇、芯片 × 清除；已保存搜索（摘要含本年 / 搜“知识”、保存后行高亮、`meta.saved_searches` 内容含 thisYear / 知识、清筛选高亮消失、点行恢复搜索词与日期 3 条结果并重新高亮、管理面板说明 / 删除、回到「没有已保存的视图」且 `saved_searches_get` 为 `[]`）；MCP：启动拿到地址令牌、`tools/list` 35 个含 `get_note_outline`、`tools/call` 返回 `[{1,知识地图},{2,使用方法},{3,细节}]` 保真大纲。

### 6.2 回归走查（`kb-regression.mjs`）：**10 / 10**

笔记本范围切换（点「工作」只剩工作里的笔记 + 范围芯片；回「全部笔记」两篇）、笔记页关联任务胶囊与勾选完成（`#note-links` 扩展没挤坏旧胶囊）、搜索正文命中 + 清空、命令面板 23 条 / 搜「保存当前搜索」出现保存命令 / Esc 收起。

说明：v0.2.x–v0.4.0 的旧走查脚本（batch1–4、托盘、设置合并、note-links、notebooks-tags）是当时的临时脚本、不在仓库里，本次没有原件可重跑；受本批改动直接影响的路径（笔记页范围 / 关联条 / 搜索 / 命令面板 / 正文链接点击）已由上面的 `kb-regression` 覆盖，托盘 / 记住窗口等壳层交互本批未改动（沿 v0.4.0 的走查结论）。**旧走查全量重跑：未验**（如实记录）。

### 6.3 性能冒烟（`node scripts/perf-ui-smoke.mjs`，因所有者正在运行已安装应用，两套构建用隔离标识符 `com.chronote.app.e2e` 构建后以 `CHRONOTE_DEBUG_EXE` / `CHRONOTE_RELEASE_EXE` 指定）

- 第 1 遍：notes_page_switch p95 64ms、open_100k_note 116ms、input_to_paint_5k 34ms、notes_search 256ms、history_open 9.9ms、history_full_preview 91.5ms、backup_create 159ms 均达标；**`input_to_paint_100k` p95 51ms 比预算 50ms 高 1ms**（median 44ms、min 36ms），脚本判未达标。
- 第 2 遍：**全部预算达标**——notes_page_switch 63ms、open_100k_note 80ms、input_to_paint_100k 50.0ms（median 41ms）、input_to_paint_5k 34ms、notes_search 276ms、history_open 43ms、history_full_preview 154.4ms、backup_create 145ms。
- 判定：`input_to_paint_100k` 在 50ms 预算边界上抖动（两遍 median 41–44ms，v0.4.0 时的 A/B 已证明同机环境负载会让这一项整体漂移），非本批回归；本批 diff 不涉及笔记编辑器输入路径（`NoteEditor` 未改）。

## 7. 未验与已知边界

- **真实库副本上的 v3 → v4 迁移预览：未验**（编写时所有者已安装的应用正在运行、库持有独占锁；发布时它退出了，但没有再复制真实库去试）。迁移由 `schema_v3_database_migrates_to_v4_...` 等测试覆盖（含回填与不重跑页脚迁移）；回滚方式：恢复升级前备份（每日本地快照 / 手动备份）。**发布说明里写明数据库结构变更与回滚方式。**
- 旧版本走查脚本全量重跑：未验（见 §6.2）。
- 真实模型联调门：沿 v0.2.9 未过（本批工具只新增只读 `get_note_outline`，提示词加一句；MCP 路径经走查验证）。
- 发布检查单第 3 节真人确认项：本批未新增壳层交互（新的交互都在笔记页内部，全部 CDP 可驱动并已走查）；沿此前版本由所有者确认过的项。
- 已知边界（技术方案 §33.6）：分层标签只认 `/`；不做标签层级表、颜色、批量改标签；正文是唯一真相、`note_links` 只作派生索引（不提供独立可写 API）；未链接提及只认裸标题与《书名号》精确出现；日期筛选纯客户端；已保存搜索只存 meta JSON；语义层 / FTS5 不做；工具数 35。

## 8. 发布验证（v0.5.0，2027-01-01）

- 提交：`59cda50`（功能 + 文档）→ 首轮 CI run **53115159227 失败**在「Frontend check」——新增的日期筛选单测把时间戳写死成东八区跨年时刻（`2026-12-31T16:30Z`），GitHub 的 UTC runner 上 `localDateOf` 落到 2026-12-31，断言翻车。改成「本地正午时间戳」（`new Date(y, m-1, d, 12).toISOString()`）后本地 `TZ=UTC` 复测通过；`d1f29ff` push 后 CI run **53115336233 成功**；AGENTS §4 记了这个坑（写死时区会在 UTC 的 CI 上翻车）。
- tag `v0.5.0` 推上去后 Release run **53116238950 成功**；发布说明已用 `gh release edit` 写成中文说明，并写明**数据库结构变更：是**（schema v3 → v4 新增 `note_links` 索引表并自动回填；备份 v3 → v4）与**回滚方式：恢复升级前的备份**。
- 资产校验 **7 / 7**：`Chronote_0.5.0_x64-setup.exe` 15,661,255 字节、SHA-256 `53af4a3c7a0051a59a179188bd2540c6bf7e3a1505b18333fa87c61f623fae2a`；minisign 签名与 trusted comment（`version:0.5.0`）通过；`latest.json` 版本 0.5.0、含 `windows-x86_64`、签名与 `.sig` 一致、下载地址指向 v0.5.0 的安装包；安装包内含 `chronote.exe` 与 `chronote-agent.exe`。
- 本机解包冒烟 **9 / 9**（`node scripts/unpacked-smoke.mjs --installer … --version 0.5.0`）：安装包解开双 exe 就位、主窗口加载、数据可打开、版本 0.5.0 一致、数据库可写、助手进程拉起、托盘「退出」正常结束（退出码 0）。
- CI 上的解包冒烟步骤仍报 3 / 4（runner 缺 WebView2 运行时，被 `continue-on-error` 掩盖为步骤成功——看日志确认），沿 v0.2.6 起的记录，未去掉 `continue-on-error`。
- `docs/release-checklist.md` 已追加 v0.5.0 行。

### 8.1 未确认的项（如实记录）

- 第 3 节真人确认项本批未新增壳层交互（新的交互都在笔记页内部，全部 CDP 可驱动并已走查）；沿此前所有者确认过的项。
- **真实库副本上的 v3 → v4 迁移预览未做**：发布时所有者已安装的 Chronote 没有在运行（未能确认其真实数据的迁移观感）；迁移逻辑由合成 v3 库 / v3 备份的测试覆盖（§1）。若迁移后发现异常，回滚方式：在 设置 → 数据管理 用升级前的每日本地快照或手动备份恢复。
- 真实模型端点联调门沿 v0.2.9 未过；本批新增的 `get_note_outline` 经 MCP 走查（tools/list 35 个、tools/call 返回保真大纲），不经真实模型。

## 9. 后续修正（v0.5.1，2027-01-01）

所有者装上 v0.5.0 后反馈两处界面问题（附截图）：① 笔记本栏顶部、右侧阅读区标题上方那条留白都拖不动窗口；② 窗口拉大后，最右栏的阅读 / 编辑正文被限制在居中的 760px 版心里，左右各留一大块空白。修正（`35d6428`，界面设计 S28.8）：

- **拖动区**：`NotebookRail` 最顶上加 `.rail-drag`（高 14 + 列间距 2 = 原 16px 顶部留白；负外边距铺满整列，栏 `overflow-x: hidden`；React 把布尔属性渲染成 `"true"`，Tauri drag.js 把 `''` / `"true"` 当 bare = 只直接点它自身触发拖动、双击最大化）。`<div className="note-head">` 与空状态 `.note-empty` 加 `data-tauri-drag-region="deep"`：deep 沿事件路径向上找，非交互子元素（顶部 18px 留白、`#note-origin` 空容器）都算拖动区；`#note-title` 输入框（INPUT）、来源返回按钮（BUTTON）仍按可点击元素拦下拖动，窗口按钮 `.winbtns` 是绝对定位独立层不受影响。中间列表栏 `.notes-list-head` 原有 bare 拖动区不动。
- **宽屏铺满**：`.note-editor, .note-preview` 去掉 `max-width: 760px; margin: 0 auto`，改 `width: 100%`（内边距仍 `var(--sp-5) 32px 80px`，窄窗口覆盖不变）；`.note-preview-err` / `.note-preview-empty` / `.note-preview-note` 同步去居中。助手回答栏的 760px 居中（S23 对话列口径）未动。
- **走查**（`notes-layout-e2e.mjs`，隔离标识符 + 临时目录）：**14 / 14**——拖动条尺寸 / 属性 / 命中测试、`「全部笔记」行位置基本不变`；`.note-head` deep 属性、占满整栏宽、顶部三点 `elementFromPoint` 都落在 `.note-head` 内且不是 INPUT/BUTTON；标题输入框与窗口按钮仍命中自身；视口 1900px 宽时预览区宽度≈栏宽、贴左、`max-width: none`、段落只留 32px 内边距，编辑态 `#note-editor` 同样铺满；宽屏截图人工复核左右无大块空白。**真实鼠标拖动**是自动化驱动不了的壳层交互，已请所有者在更新后用真鼠标确认。
- **门**：`npm --prefix ui run check` 151 项 + tsc / eslint 通过、build 成功；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`（308 通过）、`bash scripts/structure-guards.sh`、release 配置 clippy 全部通过（版本号 0.5.0 → 0.5.1，三处一致）。
- **性能冒烟**（隔离标识符双构建，`CHRONOTE_DEBUG_EXE` / `CHRONOTE_RELEASE_EXE`）：共 5 遍——第 1 遍 `input_to_paint_100k` p95 62ms（median 50）超预算、第 2 遍 `notes_search_including_debounce` p95 321ms（median 284）超预算、第 3 遍 `notes_search` p95 358ms（median 246）超预算，**第 4、5 遍全部预算达标**（input 49 / 47ms，search 281 / 273ms，其余各项均达标）。超预算的三遍都只差在单个指标的 p95 离群值（`n=10` 时 p95 就是最大样本），各遍 median 与 v0.5.0 持平（search 246–284ms、input 41–50ms）；本批 diff 只有 CSS 宽度 / 顶部拖动条，不触及搜索或输入路径（加宽编辑区只会减少折行），判定为同机环境抖动，如实记录。
- **发布**：提交 `35d6428`；CI run 53123765773 成功；tag `v0.5.1`；Release run 53124122868 成功；资产校验 **7 / 7**——`Chronote_0.5.1_x64-setup.exe` 15,667,837 字节、SHA-256 `d4d2dc8781c8c6bd38298a9188d6e655a0a9f7e7e333c5e6dccb7f0ded846c0b`，minisign 与 trusted comment（`version:0.5.1`）通过，`latest.json` 版本 0.5.1、含 `windows-x86_64`、签名一致、下载地址指向 v0.5.1；发布说明已用 `gh release edit` 写成中文（数据库结构变更：否，schema v4 / 备份 v4 不变；回滚方式：直接覆盖安装 v0.5.0）。
- **未验**：本机解包冒烟**被正在运行的所有者已安装 Chronote（同标识符单实例）挡掉**——`unpacked-smoke.mjs` SUMMARY 3/4（解包 / 双 exe / 非零字节通过，启动后被单实例弹回；与 v0.5.0 的 9 / 9 同一安装包布局，本批只改前端资源与版本号）；CI 上该步仍 3/4（runner 缺 WebView2 运行时，`continue-on-error`）。真实鼠标拖动窗口的亲手确认待所有者更新后做。

## 10. 窗口与布局记忆（v0.5.2，2027-01-01）

所有者反馈「关闭程序重新打开没有记住程序关闭前的状态，比如位置、大小，各个列的大小布局等等」。实现（`src-tauri/src/window_state.rs`，技术方案 §34、界面设计 S29）：

- **主窗口**：`meta.win_geometry`（物理像素 + maximized）。写：Moved / Resized 防抖 800ms（in-flight 标记单任务）、CloseRequested 立即、前端 `destroyWindow` / `hideToTray` 销毁 / 隐藏前 `window_geometry_save`（托盘「退出」销毁路径必须在销毁前写）、升级 `before_exit`。读：setup 里恢复（主窗口 `visible: false` → 恢复后 `show()`，不闪跳）；`parse_geometry` 丢坏数据；**显示器相交校验**（相交部分横竖 ≥160 物理像素，`MonitorRect` 纯函数）失败回默认 1200×760 居中；保存过最大化重启即最大化；最小化时坐标不可信、跳过不写。
- **笔记页**：`meta.notes_rail_open` / `meta.notes_rail_w`。读：`settings_get` 增 `notes_rail_open` / `notes_rail_width`（`Option`，null = 未设置），App 启动应用；写：侧栏开关 `toggleNotesRail` → `notes_layout_set(rail_open, null)`，分隔线拖宽松手 `onRailResizeEnd` → `onRailWidthCommit` → `notes_layout_set(null, width)`（NotesPage 本地状态照旧驱动拖动，松手才落库）。宽度 150–420 后端校验。
- **门**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`（**315 通过**，+7：`window_state` 纯函数单测——合法解析 / 坏数据 / 主屏 / 负坐标副屏 / 露边 100px 拒 / 露边 200px 过 / 完全屏幕外拒 / 纵向缝拒）、`bash scripts/structure-guards.sh`、`npm --prefix ui run check`（151）+ build、release 配置 clippy 全部通过。
- **走查**（`window-state-e2e.mjs`，隔离标识符 + 临时目录 + node:sqlite 直改 meta，**12 / 12**）：① 首启退出 meta 留默认几何；② 写入几何 + rail 300 + rail_open 开 → 重启恢复大小（物理 / dpr → 逻辑）、位置（screenX/Y）、`settings_get` 带回记忆、侧栏宽 300；③ 点开关收起即时生效；④ 再退出 meta 落 `notes_rail_open=0` 且几何保持；⑤ 写屏幕外几何 → 重启回默认居中，**其它记忆保留**（侧栏仍收起、再展开宽 300）；⑥ 存过最大化 → 重启即最大化；⑦ CDP 缩放传导不到外层 HWND（tao 收不到 Resized），如实 SKIP——事件侧防抖保存的正确性由纯函数单测 + 销毁路径端到端（①④）覆盖，真实鼠标拖动由所有者更新后确认。
- **回归**：`notes-layout-e2e.mjs` 14 / 14（v0.5.1 的拖动区与宽屏正文不受影响）、`kb-regression.mjs` 10 / 10。
- **未验**：真实鼠标拖动 / 缩放后的防抖保存与双击最大化记忆（自动化驱动不了，待所有者更新后亲手确认）；本机解包冒烟（同 v0.5.1：所有者应用运行中会被单实例挡掉，视发布时状态代跑或如实记录）。
- **发布**：功能提交 `6f9f9e3`；CI run 53131309180 成功；发版提交 `1a3e72f`（版本号三处 0.5.2）；tag `v0.5.2`；Release run 53134746557 成功；资产校验 **7 / 7**——`Chronote_0.5.2_x64-setup.exe` 15,679,087 字节、SHA-256 `d09eb49858e0069c2df0dfec76009c1f478b3a040760169152a470a2b4648db8`，minisign 与 trusted comment（`version:0.5.2`）通过，`latest.json` 版本 0.5.2、含 `windows-x86_64`、签名一致、下载地址指向 v0.5.2；发布说明已用 `gh release edit` 写成中文（数据库结构变更：否，schema v4 / 备份 v4 不变；回滚方式：直接覆盖安装 v0.5.1）。
- **未验（解包冒烟）**：所有者的已安装 Chronote 正在运行（单实例），本机解包冒烟被挡（SUMMARY 3/4——解包 / 双 exe / 非零字节通过，启动被单实例弹回）；CI 上该步仍 3/4（缺 WebView2 运行时，`continue-on-error`）。安装包布局与 v0.5.0（本机 9/9）一致，本批只改前端资源、版本号与应用壳新增模块。
- **未验（真人确认）**：真实鼠标拖动 / 缩放窗口后的位置大小记忆与双击最大化记忆——CDP 驱动不了外层 HWND，待所有者更新后亲手确认（发布说明已写）。
- `docs/release-checklist.md` 已追加 v0.5.2 行。
