# 系统性优化验收记录（2027-01-01；v0.5.3 发布）

技术方案 §35。所有者要求「在不改变现有功能的情况下对程序进行系统性优化」。本批不改口径、不改界面、不改 schema / 备份版本（仍为 v4）、不加命令与工具（35 个不变）；只去掉量出来的重复开销。**先量后改、改完再量**：每一项都有改前 / 改后同一台机器、同一份数据的对照；量过没改善的如实写在 §5。

## 0. 概要

| 层 | 改了什么 | 实测（改前 → 改后） |
| --- | --- | --- |
| 存储 | 笔记摘要查询的覆盖索引多覆盖一列 `notebook_id`；标签清单搬所有权不 clone | `load_workspace`（5000 篇）34.6 ms → 6.6–7.0 ms |
| 存储 | 搜索命中批量补标签（`IN` 400 一批）；片段只压平命中附近的窗口 | `search_notes` 命中 ≥ 4000 条 370 ms → 160 ms；只命中 1 条不变（LIKE 扫描，§5） |
| 存储 | 提及缓存按保存方式失效（改自己不清缓存） | 自动保存后的 `note_mentions` 142 ms → 0.03 ms（5000 篇，200 篇提到目标） |
| 存储 | `view_notes` / `list_notes` 借引用排序、不克隆摘要 | 随 `view_notes` 每次保存少 5000 次摘要克隆（含标签字符串），未单独计时 |
| 前端 | 传给 memo 子组件的回调引用稳定；列表展示行按后端行缓存；笔记本 / 标签计数增量补丁 | 编辑时**每键**主线程脚本 4.4 ms → 1.0 ms（−76%）；**自动保存那一窗** 24.3 ms → 5.3 ms（−78%） |
| 前端 | 标签行 `content-visibility: auto`（屏幕外的行跳过布局与绘制） | 切到笔记页 130 ms → 86 ms（−34%；同一构建、同一数据、只差这一行 CSS 也单独量过：126 → 60 ms） |

数据规模：存储层探针 5000 篇（一半带 2 个标签）；界面侧 2500 篇 / 22 笔记本 / 425 个分层标签（所有者真实库 2562 篇 / 22 / 426）。

## 1. 怎么量的

- **存储层**：`cargo test --release -p chronote-storage --jobs 2 perf_probe_notes_list -- --ignored --nocapture`——`tests/perf_probe_test.rs`，本批新增（`--ignored`，手动跑）：种 1000 任务 / 5000 篇，给活笔记一半贴 2 个标签，量 `load_workspace`（30 次）、`list_note_excerpts`（缓存热，30 次）、`search_notes`（只命中 1 条 / 命中 ≥ 4000 条，各 20 次）、`note_mentions`（200 篇提到目标：首次扫描；改目标自己 20 次再读；改一篇来源后重扫）。
- **界面侧**：仓库外的探针 `F:\cargo-target\walkthroughs\perf-opt.mjs`（e2e 标识符构建 + 临时数据目录，不碰真实数据）：debug 构建经真实 IPC 写种子（`debug_seed_perf_data` 1000 任务 / 2500 篇 → `notebook_create` ×21 → `note_move` 轮转 → `note_tags_set` 给一半笔记各 2 个标签），release 构建经 WebView2 CDP 量五组数：
  - **每键**：编辑一篇笔记连打 40 键（约 110 ms 一键，自动保存不会在批次中间触发），`Performance.getMetrics` 的 `ScriptDuration` / `LayoutDuration + RecalcStyleDuration` 差分 ÷ 40，再减去同长度空闲窗口的差分；
  - **自动保存那一窗**：一键后等 1.7 s（1 秒防抖 + 回包渲染）的脚本差分，6 次取中位数，减去 1.6 s 空闲窗口（实测 0）；
  - **页面切换**：今日页 ↔ 笔记页 8 次，wall-clock（点到列表出现）与同一段的脚本 / 布局差分；
  - **打开普通笔记**：点击到预览挂载；**任务页快速录入**：逐字 30 键的脚本差分。
  - **A/B**：`perf-ab.mjs` 把改前 / 改后两个 release 构建各自拷出（`F:\cargo-target\perf-opt\before|after`），在**同一份数据目录**上交替各跑两轮（before → after → after → before），取各轮中位数的中位数。
- 两个教训写进了 AGENTS §4：双 rAF 的「输入到绘制」被 60 Hz 帧量化，改前改后几乎一样（约 12 ms），对 React 开销不敏感，指标差分才看得出；测量期间跑编译会让数字翻倍（另一会话当时在同机编译别的项目，不同时段切到笔记页的绝对值在 56–179 ms 之间飘，所以只认交替 A/B 的相对值）。

## 2. 存储层（改前 → 改后；同一台机器，release）

| 探针 | 改前 | 改后 | 说明 |
| --- | --- | --- | --- |
| `load_workspace`（5000 篇） | median 34.63 ms | median 6.56–6.98 ms | 覆盖索引补 `notebook_id`（摘要查询不回表）+ 标签清单 `HashMap::remove` 搬所有权（后者约 1 ms） |
| `list_note_excerpts`（缓存热） | — | median 2.4–2.9 ms | 未改，作对照 |
| `search_notes` 命中 ≥ 4000 条 | median 370 ms | median 160 ms（min 142） | 批量补标签（370 → 300）+ 片段窗口化（300 → 160） |
| `search_notes` 只命中 1 条 | median 122–144 ms | median 118–138 ms | **未改善**：全在 SQLite 对正文的 LIKE 扫描（见 §5） |
| `note_mentions`（200 篇提到目标） | 每次保存后重扫 | 改目标自己再读 0.03 ms；改来源后重扫 149 ms | 改前每次保存整表清空缓存，等于每次都重扫（首次扫描 142 ms） |

新增单测：`links.rs` 的 `snippet_tests` 4 项（空白折叠与两端省略号、命中前正好 24 个字符、ASCII 不区分大小写与无命中从头取、多字节与边界、`find_ascii_ci` 与 `to_ascii_lowercase().find()` 等价）；`note_links_test.rs` 的 `mentions_cache_survives_unrelated_or_own_body_saves`（无关笔记保存不整表清空、改自己保留自己的缓存、改来源 / 新出现标题才失效并重扫）。`chronote-storage` 89 → 94。

## 3. 前端（A/B 交替各两轮；中位数 [最小..最大]）

| 指标（2500 篇 / 22 笔记本 / 425 标签） | 改前 | 改后 | 变化 |
| --- | --- | --- | --- |
| 每键主线程脚本 | 4.37 [3.76..4.37] ms | 1.03 [0.84..1.03] ms | **−76%** |
| 每键布局 | 2.32 [2.10..2.32] ms | 2.50 [2.18..2.50] ms | +8%（两次 A/B 都在这一量级，是 WeakMap 未命中与增量补丁的常驻成本，量级不变） |
| 自动保存那一窗脚本 | 24.3 [17.6..24.3] ms | 5.29 [4.36..5.29] ms | **−78%** |
| 切到笔记页 wall-clock | 130 [122..130] ms | 86 [69..86] ms | **−34%** |
| 切到笔记页 · 布局部分 | 35.4–36.3 ms ms | 19.4–24.5 ms ms | **约 −36%**（`content-visibility` 的主体收益） |
| 切到笔记页 · 脚本部分 | 16.0–16.5 ms ms | 20.1–23.4 ms ms | 略升（展示行 WeakMap 首次构建与计数补丁在切页路径的固定成本；wall-clock 净改善） |
| 打开普通笔记 | 31 [31..31] ms | 32 [31..32] ms | ±3%（含一次搜索往返，不改动） |
| 任务页快速录入每键 | 1.30 [1.18..1.30] ms | 1.24 [1.21..1.24] ms | −5%（不改动） |

注：「切到笔记页」只加了标签行的 `content-visibility`（§35.3 最后一项）与前端两个缓存——单独拿改后构建只差这一行 CSS 对比过（早期高负载时段，同一份数据）：切页 126 → 60 ms、布局部分 35 → 16 ms；正式 A/B 的 −36% 是四轮交替的保守值。「输入到绘制」（双 rAF）中位数 14.4 → 11.6、p95 22.4 不变——被 60 Hz 帧量化，量不出 React 开销（见 §5）。

新增单测：`ui/tests/unit/noteSummaryPatch.test.mjs` 5 项（普通保存返回同一数组、新建 / 回收 / 恢复只改受影响行、移动 / 换标签按差值加减、本地没有的退回 null、随机 400 步与全量重算逐项一致）、`listRowsProjection.test.mjs` 3 项（同一后端行复用展示行、字段映射与占位、标签比较逐项）。前端 151 → 159。

## 4. 走查与门

- 新走查 `F:\cargo-target\walkthroughs\perf-opt-e2e.mjs`（debug e2e 构建，真实 UI 操作）：**25 / 25**——标签行全部 33px 且带 `content-visibility: auto`、滚动高度与不加时一致；滚到底后屏幕外标签行可见可点、范围筛选正确；键盘聚焦屏幕外标签行拿到焦点并滚入视口；笔记本 / 全部计数的新建 15→16、保存不动、回收 16→15、撤销 15→16 全部正确；未链接提及（改目标自己保存面板仍在、来源删掉提及后面板消失）；长文片段围绕命中、省略号开头、无换行。
- 回归：kb-regression **10 / 10**（范围切换、关联条、搜索、命令面板 23 条）、notes-layout **14 / 14**、window-state **12 / 12 + 1 SKIP**（CDP 缩放不传导的既有限制）；knowledge-base-e2e、notebooks-tags 等全套在同一构建上由本批之前的批次跑过，本批未再重复（改的路径已由上面三项与新走查覆盖）。
- 全量门：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`（313 项：Rust 各 crate 合计 154 项 + 集成；`chronote-storage` 89 → 94）、`bash scripts/structure-guards.sh` 八条全过、`npm --prefix ui run check`（tsc + eslint + **159** 项单测）、`npm --prefix ui run build` 全过。
- perf-ui-smoke：**7 项达标，`input_to_paint_100k` 未达标（median 81 ms / 预算 50 ms）——改前改后同状态对照排除了本批回归**：同一时段用改前构建跑同一脚本 median 93 ms（改后 81 ms 还略快）；v0.5.2 发布当天该指标 median 41–44 ms，当前机器后台（多个 WebView2 / 微信 / 浏览器实例）比当时重，指标本身被 60 Hz 帧量化、对环境极敏感。该指标在本批的 A/B 交替探针里中位数 14.4 → 11.6、p95 22.4 不变（§3 末行）。**发版前建议在安静时段重跑一遍**；若仍超预算，按 §5 的结论评估预算值是否要放宽（它是「发现回退」的哨兵，不是用户可感指标）。

## 4.1 发布验证（2027-01-01）

所有者明确指示「提交推送发新版」。提交 `be0af3e`（perf）、`d4193d3`（docs）、`233fe1e`（发版 v0.5.3）；推送走直连，tag `v0.5.3`。CI 53157304277 **success**，Release 53157316685 **success**（Build signed NSIS release）。`verify-release.mjs 0.5.3`：**7 / 7**——minisign 签名与 trusted comment（version:0.5.3）、latest.json 版本 / windows-x86_64 / 签名一致 / 下载地址指向该 tag、安装包含双 exe；安装包 15,702,401 字节，SHA-256 `01ac87c2aea3da1fe50d77ce3a3aaff4eafd8d911782b2ddb2b3d1784049ec97`。解包冒烟 3 / 4（解包应用等 WebView2 调试端口超时——已安装版单实例在运行，与历次发布相同；CI 上同样 3/4）。smoke 复跑（深夜安静时段）：仍 7 项达标、`input_to_paint_100k` median 95 ms 超预算——与改前构建同时段 93 ms 一致，环境所致，如实保留在检查单记录行。

## 5. 量过但没动的（如实记录）

- **LIKE 搜索**：只命中 1 条时 5000 篇约 120 ms，改前改后一样——瓶颈是 SQLite 对全部正文的逐字节 LIKE，不在 Rust 侧的后处理；FTS5 仍按 §21 的证据门控未启用（触发条件见 `docs/reports/perf-optimization-2026-12-21.md` §6）。
- **切到笔记页的脚本部分**（约 15 ms）：侧栏 500 行的 React 挂载与 DOM 创建。把它虚拟化会改键盘焦点顺序、让页面常驻会改切页后的状态，都算改行为，不做。
- **「输入到绘制」**（双 rAF）：改前改后都约 12 ms（p95 约 22 ms）——被 60 Hz 帧量化，量不出 React 开销的差异；它作为 perf-ui-smoke 的预算项继续守着。
- **任务页快速录入**：每键约 1 ms，不动。
- **`view_notes` 载荷**：每次保存后仍重取 2500 行（约 0.5 MB JSON）；成员与顺序的口径在后端，改成就地补丁会让前端重复口径。
- **`list_note_excerpts` 每次全量取 id**：缓存热时 2–3 ms，未改。
