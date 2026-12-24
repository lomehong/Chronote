# 性能优化实施记录（P0–P6，2026-12-21）

- 范围：所有者同意《性能优化：分阶段设计与实施方案》评审修订后的 P0～P6；P3-B（列表虚拟化）、P4-B（generation / 刷新协调）、P7（结构性优化）按证据门控。
- 基线：`main` `699682d`（代码与 v0.2.2 / `585e37f` 相同）；本机 Windows 11 x64；Rust 1.98.1 release 探针；WebView2 Chrome/159。
- 状态：P0、P1、P2、P3-A/B、P4-A、P5（部分）、P6-A/B 已实现并通过自动化门；**额外的根因修复：中文字体由 unicode-range 切片合并为单文件**（见 §3）。P4-B、P5 余项与 P7 未实施，触发条件见 §6。优化完成后随 v0.2.3 统一发版。

## 1. 结果总览（release 存储探针）

场景：10,000 任务 / 1,000 篇笔记（平均约 5,000 字符）/ 500 关联；历史探针对长笔记追加 20 版；每项预热后采样，报告 p95。

| 指标 | 基线 p95 | 优化后 p95 | 说明 |
| --- | ---: | ---: | --- |
| 快照重建 `load_workspace` | 11.91 ms | 11.73 ms | 预算 ≤20 ms，无回退 |
| 默认笔记摘录 `list_note_excerpts`（暖缓存） | 45.31 ms | **0.57 ms** | 首次冷读 max 20.84 ms；之后只读缓存 |
| 笔记搜索（高命中「性能」） | 69.64 ms | 77.91 ms | SQL 未改；波动范围内；P2 减少的是请求次数，SQL 预算 ≤100 ms |
| 笔记搜索（无命中） | 24.43 ms | 25.08 ms | 同上 |
| 长笔记保存（10 万字） | 12.84 ms | 10.79 ms | 流式摘录减少分配 |
| 历史版本列表（20 版，暖缓存） | 20.45 ms | **0.30 ms** | 首次冷读；摘要缓存 1000 条 LRU |
| 备份创建（C0，20 版历史） | 148.02 ms | 135.79 ms | 锁内只捕获数据，序列化 / 写文件在锁外 |
| 备份恢复（含恢复前备份） | 429.49 ms | 426.81 ms | 恢复前备份文件写入仍在锁内（低频维护操作，未再拆） |
| core 任务搜索 | 1.13 ms | 1.23 ms | 噪声范围内 |

## 2. UI 端到端时延（release 应用，WebView2 CDP，10k 任务 / 1k 笔记）

测法：release `chronote.exe` + 临时数据目录；种子由 debug 构建写入；页面内 `performance.now()` 计时，「绘制」= 提交后再等两帧（60 Hz 下限约 32 ms）；搜索含 150 ms 防抖。优化前为同一脚本在基线代码上的结果。

| 场景 | 目标 | 优化前 p95 | 优化后 p95 |
| --- | --- | ---: | ---: |
| 冷启动（进程启动 → 应用可操作） | — | 795 ms | 538–631 ms |
| 今日 ↔ 笔记页切换（首次挂载列表） | ≤300 ms | 144 ms | 59 ms（中位 15 ms） |
| 打开 10 万字笔记（首次） | ≤200 ms | 148 ms | 61 ms |
| 输入到绘制 · 10 万字笔记 | ≤50 ms | 125–171 ms | **46 ms** |
| 输入到绘制 · 约 5k 字普通笔记 | ≤50 ms | 未测 | **34 ms**（≈两帧下限） |
| 笔记搜索（含防抖） | ≤300 ms | 313–343 ms | **265 ms** |
| 历史版本打开（列表出现；计划 P6 预算暖打开 ≤100 ms） | ≤100 ms | ~950 ms* | **9–11 ms** |
| 历史版本完整预览绘制（9 万字；记录值，非计划预算） | — | ~950 ms* | **85–124 ms**（四次运行） |
| 备份创建（含 11 个历史版本） | — | 126–143 ms | 138 ms |

\* 优化前的数值是轮询测量被长布局阻塞后的读数：点击到列表提交其实只有 4–5 ms，真正耗时的是右侧 9 万字预览的**一次布局**（`LayoutDuration` 940 ms）。见 §3。

## 3. 根因：中文字体的 unicode-range 切片

剖析（CDP `Performance.getMetrics` + `Profiler`）：

- 历史版本打开：脚本 4 ms、列表提交 5 ms；随后预览插入触发布局 940 ms。
- 10 万字笔记每次按键：脚本 2–4 ms，布局 65–84 ms（每键两次布局）。
- 隔离实验（同一段中文，600px 宽容器强制布局一次）：

| 文本 / 字体 | 首次布局 |
| --- | ---: |
| 9 万字自然中文，默认字体栈（Noto 65 片 unicode-range） | 728–921 ms |
| 同文本，只把系统微软雅黑放到最前 | 9–12 ms |
| 同文本，Noto 切片但整段只有一种字体（单字重复 ×9 万） | 12 ms |
| 同文本，Noto 切片 + 每行硬换行（`white-space: pre-wrap`） | 46 ms |
| 2 万 / 4 万 / 6 万 / 9 万字自然中文，默认字体栈 | 42 / 153 / 334 / 730 ms（超线性） |
| 同长度拉丁文本，默认字体栈 | 8 ms |

结论：Google 按字频把常用汉字分散在几十个 unicode-range 子集里，自然中文每隔几个字就要在切片之间切换字体，产生成千上万个字形运行段；Blink 的行布局代价 ≈ 行数 × 运行段数，长中文因此呈超线性变慢。`overflow-wrap` / `word-break` / `text-autospace` / 关闭 OpenType 特性 / 把切片拆成独立字体家族都无效（实测 212–959 ms）。它同时影响预览、历史预览、编辑器以及任何长中文文本。

修复（字形与排版不变）：

- `scripts/gen-fonts-noto.py`：用 Google Fonts 仓库里同一版本（`2.004;ADBO`，fontsource v41）的完整可变字体，按「编号 ≥ 50 的切片 + latin 片」的**码点并集**（9,431 码点 / 9,695 字形）子集化为单个 `NotoSansSC-common.woff2`（2.37 MB，原切片合计 2.97 MB）。逐码点核对：默认母版轮廓与 gvar 元组 9,908 对全部一致；实例化 wght=700 后步进与轮廓 0 差异。
- `scripts/gen-fonts.mjs`：Noto 只输出一条不带 `unicode-range` 的 `@font-face`；平时运行只校验入库的子集文件与 sidecar（fontsource 版本 + SHA-256），`--regen-noto` 才调用 Python 重新子集化。完整字体来源按提交号与 SHA-256 锁定，缓存到不入库的 `scripts/.font-cache/`。
- 结构守卫第 7 条（fonts.css 引用的文件必须存在）继续生效；CSS 由 131.5 kB 降到 65.5 kB；冷启动无回退（见 §2）。

配套：`.note-editor` 改用 CSS `field-sizing: content` 原生自适应高度，每次输入由「强制同步布局 + 帧末布局」变为一次布局；不支持 `field-sizing` 的旧 WebView2 运行时回退到原脚本测量。

## 4. 各阶段实现

### P0：基线与观测

- 扩展 `crates/chronote-storage/src/tests/perf_probe_test.rs`：新增 `perf_probe_notes_history_backup`，覆盖默认摘录、高命中 / 无命中搜索、长笔记保存、历史列表、备份创建 / 恢复。
- 可重复验收：`node scripts/perf-ui-smoke.mjs`（release + WebView2 CDP，临时数据目录；先构建 debug 与 release 双 exe）按 §2 的测法输出各场景 p95 并对照预算给出 PASS / FAIL。CDP 剖析（`Performance.getMetrics` + `Profiler`）与字体隔离实验的脚本只用于本次根因分析，不入库。

### P1：摘录与默认列表减负

- `chronote_core::views::notes::excerpt_of` 改为流式折叠空白：不构造完整折叠字符串 / 全文字符数组；新增 40/41 边界、emoji、超长空白测试。
- `Db` 增加 `note_excerpts: RefCell<HashMap<String, String>>` 派生缓存（只存短摘录）：`create_note` / `create_note_linked` 填充；`update_note` / `restore_note_revision` 仅在 `changed` 时更新；`purge_note` 移除；`backup_restore` / `seed_perf_data` 清空。`list_note_excerpts` 先读 ID，再只为缺失项查询正文（分块 `IN`），并清理已不存在的缓存项。
- `view_notes` 与 Agent `list_notes` 持有 DB 锁直到快照读取完成，避免「旧摘录 + 新摘要」；写路径仍是 DB 锁 → 提交 → 重建 / 替换快照。
- UI `notes/listRows.ts`：默认列表按 `id + 全部展示字段` 复用未变行对象；3 项单测。

### P2：搜索请求整形

- `notes/searchScheduler.ts`：150 ms 尾沿防抖、单在途请求、`runNow`（保存后刷新）、取消；4 项单测。`App.applyNotesQuery` 立即递增序号使旧响应失效；清空 / 离开页面取消计时器；`NotesPage` 在 IME 组合期间不发起 SQL。
- `note_search` 改为 `async + spawn_blocking`，SQL 在阻塞线程执行。
- storage `search_notes_limited(query, limit)`：同一读事务返回准确 `total` 与至多 L 条片段；Agent `list_notes` 不再为全部命中生成片段；新增等价测试。

### P3：编辑与列表

- P3-A：`charCount` 直接遍历 Unicode 标量；字符数 `useMemo`。
- P3-B（本次由证据触发）：笔记列表虚拟化——超过 120 行时只挂载视口 ± 10 行（行高 66 px，上下占位撑起滚动高度），1,000 篇笔记 DOM 行数由 1,000 降到 21；`aria-posinset` / `aria-setsize` 保持完整列表语义；方向键越过已挂载窗口时先扩展窗口再聚焦。查询变化回到顶部，行数变化（保存 / 新建 / 删除）不重置滚动位置。脚本化走查 9 / 9（挂载行数、底部最后一行、键盘逐行与末尾停住、焦点行可见、滚动位置保持、搜索回到顶部）。

### P4：空转检测与投影优化

- storage `TaskSaveOutcome` 与 `*_outcome` 写方法；应用壳任务写命令只在 `changed` 时重建快照 / 广播 `workspace-changed`；Agent / MCP 任务工具同样使用 outcome，`link_task_note` 以 `LinkOutcome::Linked` 判断 dirty。
- core `view_plan_week` 单次扫描按日期分桶 + 一次 `RowStats`；`view_task_links` / `view_note_links` 用 ID 索引单次扫描关联。
- P4-B 未实施，见 §6。

### P5：助手流式链路（部分）

- `chronote_agent::bridge::EventSink`：文字增量按 30 ms / 8 KiB 合并；活动 / 工具事件作为屏障，先冲刷文字再发送；断开时冲刷。单测 `event_sink_batches_delta_posts`：10,000 个文字片段 + 1 个屏障，POST 次数 < 1,000。
- `AgentPage`：`agent-stream` 增量写入 ref，`requestAnimationFrame` 每帧最多提交一次；工具活动 / 回合结束 / 卸载清理。
- 未完成部分见 §6。

### P6：历史摘要与备份锁边界

- `Db.revision_summaries`（`revision_id → 摘要`，1,000 条 LRU）：`list_note_revisions` 只为缺失项读取正文；保存 / 恢复新增摘要；永久删除移除；完整恢复 / 种子清空。
- `BackupCapture`：`capture_backup()` 在 DB 锁内读取一致数据；`write()` 在锁外序列化、计算 SHA-256、原子写文件；`backup_create` 释放 DB 锁后写文件，再短锁写 `last_backup_at`。`AppState.backup_epoch`：恢复开始 / 结束递增，旧备份结束后若 epoch 已变化不覆盖 `last_backup_at`。
- 备份 v1/v2 兼容、校验和与事务替换测试全部通过；无 schema / 备份版本变化。

## 5. 自动化门

见 §7。

## 6. 未实施项与触发条件

| 项 | 结论 | 触发条件 |
| --- | --- | --- |
| P7 增量快照 | 未触发 | 快照 p95 11.73 ms ≤ 20 ms |
| P7 FTS5 全文索引 | 未触发 | 搜索 SQL p95 77.91 ms ≤ 100 ms |
| P7 历史摘要持久化 | 未触发 | 暖列表 0.30 ms；冷打开首读 |
| P7 CodeMirror / 结构化编辑器 | 未触发 | 10 万字输入到绘制 41–48 ms ≤ 50 ms（字体修复 + `field-sizing` 后） |
| P6 冷打开历史（含 9 万字预览） | 未触发 | 计划拟议目标 ≤200 ms；实测完整预览绘制 85–124 ms |
| P4-B generation / 刷新协调 | 未实施 | 页面切换中位 15 ms，未观测到刷新合并造成的卡顿；需 UI 证据与 IPC 合约清单评审 |
| P5 `turn_id` / `segment_id` / 递增 `seq` | 未实施 | 未观测到跨回合迟到片段；只有 EventSink 单测与 rAF 合并 |
| P5 有界事件缓冲（1 MiB / 256 条控制事件）与降级 UI 标记 | 未实施 | 未观测到事件堆积；需真实模型长输出的负载证据 |
| P5 网关 `/event` 有限处理通道 | 未实施 | 同上 |
| 恢复前备份文件写入的锁边界 | 未拆 | 恢复是低频维护操作（426.81 ms） |

## 7. 自动化门与未验项

提交前全量门（2026-12-21，优化代码 + 字体单文件 + 关于页去掉「（首版）」后）：

- `cargo fmt --all --check` 通过（首次检查发现 `bridge.rs` 新增测试未格式化，`cargo fmt` 后复查通过）。
- `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` 通过。
- `cargo test --workspace --jobs 2`：**153 通过 + 2 忽略**（src-tauri 17、chronote-agent 9、chronote-core 55、chronote-markdown 14、chronote-storage 58 + 2 忽略）。
- `bash scripts/structure-guards.sh` 通过（含第 7 条字体文件存在性检查，现指向单个 `NotoSansSC-common.woff2`）。
- `npm --prefix ui run check`：**69 项**通过（新增 `searchScheduler` 4 项、`listRows` 3 项）；`npm --prefix ui run build` 通过。
- release 端到端复测：§2 表格「优化后」列即最终二进制（含字体单文件与 `field-sizing`）的结果；笔记列表虚拟化脚本化走查 9 / 9（§4 P3-B）。
- 可重复验收脚本 `node scripts/perf-ui-smoke.mjs` 已入库并实际跑通（退出码 0，「全部预算达标」）；多次运行间页面切换 54–62 ms、搜索 264–280 ms、10 万字输入 41–48 ms，属机器噪声范围。
- 字体一致性：`scripts/gen-fonts-noto.py` 产物与原切片逐码点核对（§3），`gen-fonts.mjs` 在无 sidecar 时以退出码 1 中止、恢复 sidecar 后正常。

- **未验**：
  - P5 真实 mock 10,000 片段的端到端 POST 次数与展示 p95（仅有 EventSink 单测）。
  - C3 1,000 篇 × 50 版的备份大小 / 峰值内存 / 恢复耗时。
  - 不支持 `field-sizing` 的旧 WebView2 运行时（脚本回退路径未在真机复测）。
  - 真实模型长输出下的事件堆积（未实现有界缓冲的前提是未观测到堆积）。

## 8. v0.2.3 发布验证（2026-12-21）

- 提交与发布：`28c115c`（perf: P0～P6 性能优化与中文字体单文件）；main CI 通过（3 分 11 秒）；tag `v0.2.3` 触发 Release workflow 成功（23 分 48 秒，run `50819982564`）；GitHub Release 正式发布于 2026-12-21T14:39:07Z，非 draft / prerelease。
- 资产：`Chronote_0.2.3_x64-setup.exe` 14,947,898 字节（v0.2.2 为 15,525,501，字体合并后小了约 0.58 MB），SHA-256 `1effde42b9de6b1d9303604f2feb542b07c0a7ea1233dd191b075acc4d2ff3d8`；`.sig` 436 字节；`latest.json` 717 字节。
- `node scripts/verify-release.mjs 0.2.3 <下载目录>` 7 / 7 通过：安装包 minisign 签名（Ed25519 over BLAKE2b-512，公钥取自 `tauri.conf.json`）与 trusted comment 全局签名、`latest.json` 版本 / 平台 / 签名一致 / 下载地址指向该 tag、安装包含 `chronote.exe` 与 `chronote-agent.exe`。公网 `releases/latest/download/latest.json` 返回 `0.2.3`。
- 安装包解包版冒烟（Actions 构建的发布件解包到临时目录，临时数据目录 + WebView2 CDP）**9 / 9**：版本 0.2.3 / schema 2；数据目录为临时目录；Noto Sans SC Variable 已加载且 9 万字单段布局 15 ms（字体单文件修复在发布件中）；151 行笔记列表虚拟化（DOM 21 行、`aria-setsize` 151）；9 万字笔记输入到绘制 10 次 26–35 ms；历史版本面板列表 + 预览完整绘制 72 ms；备份文件写出；设置 → 关于显示 `0.2.3` 且不含「（首版）」。
- 真实用户数据目录未被触碰（`chronote.db` 修改时间仍为 2026-12-20）；测试进程与临时目录已清理。
- 未验：真实 NSIS 安装向导运行与从 v0.2.2 的应用内自动升级（代码路径与 v0.2.1～v0.2.2 相同，本次未改动更新器）。

## 9. 补记：搜索数据量探针（2026-12-24，随 v0.2.6 发布）

§6 里 FTS5 的触发条件是「搜索 SQL p95 > 100 ms」，当时的依据只有 1,000 篇笔记的一个点（77.91 ms）。这里补上它在更大笔记数量下的距离；本节不改写上面的任何结论，P7 仍然没有实施。探针是 `chronote-storage` 的 `perf_probe_note_search_scaling`（手动运行：`cargo test --release -p chronote-storage --jobs 2 perf_probe_note_search -- --ignored --nocapture`），数据是 10,000 任务 + 1,000 / 3,000 / 5,000 篇约 5,000 字符的笔记（与上面的种子相同），每项 20 次取 p95：

| 笔记数 | 界面 `search_notes`，全命中「性能」 | 界面 `search_notes`，命不中 | 助手 `search_notes_limited(q, 50)`，全命中 | 助手，命不中 |
| --- | --- | --- | --- | --- |
| 1,000 | 65.78 ms | 25.18 ms | 9.88 ms | 62.99 ms |
| 3,000 | 267.29 ms | 106.51 ms | 27.35 ms | 199.46 ms |
| 5,000 | 431.95 ms | 168.92 ms | 41.24 ms | 343.22 ms |

- 1,000 篇时界面搜索 65.78 ms，与 §2 的 77.91 ms（整条界面路径）一致，预算余量约 35 ms。
- 随笔记数近似线性：界面搜索的斜率约 90 ms / 千篇（全命中）、36 ms / 千篇（命不中）。外推到 100 ms 预算：**全命中查询在约 1,300～1,500 篇之间碰到，命不中的查询在约 2,800～4,000 篇之间碰到**（按哪个点外推有所不同；3,000 篇那一点已经是 106.51 ms）。界面还有 150 ms 防抖，5,000 篇时一次搜索从停下输入到出结果约 0.6 秒。
- 限量的 `search_notes_limited` 只给助手用：全命中时便宜（只为 50 条构造片段），命不中时要扫两遍（先数总数再取片段），比界面搜索还慢。
- 探针第一版量错了函数（只量了限量搜索，查询词又只命中标题、正文根本没被扫描），上表是改正后的结果；设计与取舍见技术方案 §25.5。
