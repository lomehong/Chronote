# S8 打磨与验收 · 验收记录

- 日期：2026-12-20
- 切片：S8 打磨与验收（技术方案 §13，最后一片）
- 对应验收：AC-37（仅键盘）、AC-38（性能实测与预算），并完成全量回归与最终验收
- 结论：**自动化全过；真机走查通过；S0～S8 全部切片落地**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| 任务页窗口化渲染（技术方案 §9.6） | `ui/src/tasks/VirtualRows.tsx`、`TasksPage.tsx`、`TaskItem.tsx`、`styles/shell.css` | 自研窗口化列表（无新依赖）：固定行高 36（`--row-task`），监听 `.page-scroll` 滚动，只挂载可视区上下各 10 行；非可视行由容器总高度撑开滚动条。实测 9,729 行任务只挂载 29 个 DOM 行；分组与平铺列表共用。行键盘 ↑↓ 焦点在挂载行间移动，焦点滚动进入视口时列表自动补挂载 |
| 回顾页窗口化渲染 | `ui/src/review/ReviewPage.tsx` | 三节（完成任务 / 新建笔记 / 待继续计划）复用 `VirtualRows`，大范围下不再一次挂载上千行；摘要卡与空态不变 |
| 笔记列表 memo 化 | `ui/src/notes/NotesPage.tsx` | `rows` 用 `useMemo` 缓存，列表行抽为 `memo` 组件（比较 `row` / `selected` / `today`）；打开/切换笔记、输入正文与自动保存时不再重渲染上千个无关列表项，显著降低打开 100,000 字符长笔记与切换笔记页耗时 |
| 启动与刷新减负 | `ui/src/app/App.tsx` | 启动只请求首屏需要的 `workspace_snapshot` + `view_today`，任务页投影延迟到切到任务页时再取；侧栏任务计数改由快照推导（不再依赖一万行的任务页投影）；写命令后的 `refreshViews` 仅在当前位于任务页时重取任务页投影；恢复备份后同样只取首屏两项再进入今日页 |
| 核心与存储性能优化（口径不变） | `chronote-core/src/search.rs`、`views/mod.rs`、`chronote-storage/src/tasks.rs`、`snapshot.rs`、`schema.rs` | ① `contains_ascii_ci` 改为逐字节 ASCII 折叠比较，不再为每条任务分配两个小写副本（语义等价）；② 任务行 `linked_notes` 一次遍历关联/笔记统计，替代每行重扫；③ 计划日期读取用严格 `YYYY-MM-DD` 字节解析 + `from_ymd_opt`，替代通用格式解析；④ 快照装载：`notes` 摘要查询走覆盖索引 `notes_snapshot(created_at, id, title, updated_at, deleted_at)`，不再触碰含 5 KB 正文的笔记表溢出页；新增 `tasks_snapshot(created_at, id)` 覆盖索引；任务查询取消 SQL 临时排序改在 Rust 内存按 `(created_at, id)` 排序（顺序不变）；旧 v1 库打开时幂等补建索引（`CREATE INDEX IF NOT EXISTS`，不改逻辑表结构与版本号）；⑤ 新增仅调试构建的种子命令 `debug_seed_perf_data(tasks, notes)` 与 `debug_bench_snapshot(iterations)`（发布构建不含）；存储层新增 `perf_seed.rs`（`cfg(any(debug_assertions, test))`）与手动性能探针 `tests/perf_probe_test.rs`（`#[ignore]`，`cargo test --release -p chronote-storage --jobs 2 perf_probe -- --ignored --nocapture`） |
| 键盘与焦点打磨 | `ui/src/settings/SettingsApp.tsx`、`ui/src/settings/SettingsApp.tsx`（备份 / 恢复开始清除旧提示）、`ui/src/tasks/TaskItem.tsx` / `App.tsx`（保存失败保持面板） | 外观主题三卡支持方向键（← → ↑ ↓ 循环切换并写库，焦点随选中卡移动）；开始完整备份 / 从备份恢复时清除上一次残留的提示条；S4 遗留的 sheet 内 Tab 循环与日历方向键在 S8 真机断言中单独复核通过；文本字段（任务详情标题/描述、笔记标题）的焦点提示沿用强调色边框 / 光晕 / 下划线（其余控件为 2px 强调色焦点环） |
| 性能实测（AC-38） | 临时测试脚本 `perf_s8.mjs`（基线）、`perf_release.mjs`（最终，均不入库）、`docs/reports/assets/S8-perf-release.json`、`S8-perf-probe.txt` | 按技术方案 §10 的测试集（10,000 任务 / 1,000 篇平均 5,000 字符笔记：1 篇 100,000 字符 + 999 篇 4,905 字符，平均 5,000.1；500 条关联；数据库约 18.6 MB）；真机 WebView2 调试端口打点；页面切换与搜索各 30 次采样 p95。基线与优化后结果见 §3 |

### 1.1 字体方案最终确认（U 项）

- 维持 v0.3 §4 方案：**捆绑 Inter Variable（拉丁）+ Noto Sans SC Variable（中文 unicode-range 子集）**，SIL OFL 1.1，许可证原文随字体入库；回退 `Segoe UI Variable Text` / `Microsoft YaHei UI` → `system-ui`；字重只用 400 / 500 / 600；`font-feature-settings: "palt"` 与 `font-optical-sizing: auto`；**不用衬线**；等宽仅 `Cascadia Mono, Consolas`（行内代码、路径）。本轮未新增 / 更换字体；`scripts/structure-guards.sh` 的字体守卫（fonts.css 分片齐全、许可证齐全、tokens 引用字体族）通过。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **114 通过 / 0 失败 / 1 忽略**：chronote-core 53（contract 15、domain 22、views 16）；chronote-markdown 14；chronote-storage **47 通过 + 1 忽略**（手动 AC-38 性能探针 `perf_probe_snapshot_and_write`）；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **44 项** |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 364.9 KB、CSS 118.3 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（debug 应用壳，供真机走查） |
| `cargo build -p chronote --release --features custom-protocol --jobs 2` | 通过（release 优化构建，供 AC-38 实测） |

### 2.1 全量真机回归（最终 debug 构建）

| 走查 | 断言 | 结果 |
| --- | --- | --- |
| S5 回顾页窗口化回归（`e2e_s8_review_smoke`） | 4 / 4 | 三节窗口化列表行渲染、摘要 1/1/1、点新建笔记进入笔记页、待继续计划「取消安排」移出列表且摘要变 0 |
| S6 回收站与设置窗口回归（`e2e_s6`） | 61 / 61 | 全过，0 页面异常、0 console.error、0 外部请求 |
| S7 备份与恢复回归（`e2e_s7`） | 108 / 108 | 全过，0 页面异常、0 console.error、0 外部请求（含跨窗口保存、无效备份、恢复向导、重启持久化） |
| S8 仅键盘（`e2e_s8_keyboard`） | 39 / 39 | 见 §2.2 |
| S8 窄窗口（`e2e_s8_narrow`） | 9 / 9 | 见 §2.3 |
| 原生系统对话框（`native_dialog_check`） | 6 / 6 | 见 §2.4 |

### 2.2 AC-37 仅键盘走查（39 / 39 断言，0 页面异常，0 console.error，0 外部请求）

全程只发送 Tab / Shift+Tab / Enter / Esc / 方向键与文本输入，无鼠标点击：

- **新建任务**：从空库启动用 Tab 到达今日内联新建行（途经控件均有可见焦点提示：2px 强调色焦点环或输入框外层强调描边），输入「键盘任务」回车创建；创建后焦点留在新建行、输入清空可连续录入；Tab 到新任务行标题回车打开详情，焦点进入标题（强调色边框 + 光晕）。
- **编辑笔记**：Tab 到详情「新建笔记」回车 → 新建笔记并关联到来源任务（单事务），进入笔记页且正文编辑区获得焦点，提示「已新建笔记并关联到「键盘任务」」；键盘输入正文后 1 秒自动保存为「已保存」并写入数据库；正文按 Esc 焦点移到工具行当前模式分段（只读分段语义 `role=radio aria-checked=true`），内容不丢。
- **打开关联**：Tab 到笔记关联条的任务胶囊标题（显示关联任务数 1）回车 → 打开笔记页上的任务详情层，焦点进入标题，详情显示关联笔记「键盘任务」；Tab 到「标记为已完成」回车。
- **完成任务**：状态变为已完成（数据库一致），详情状态文字「已完成」、按钮文案「重新打开」、关联胶囊变已完成样式且勾选框 checked（不只靠颜色），焦点仍在状态按钮上。
- **sheet 键盘**：从状态按钮 Tab 到「移入回收站」回车 → 面板默认焦点「取消」；Tab 顺序为 取消 → 移入回收站 → 回取消（循环），Shift+Tab 反向；Esc 关闭后焦点回到「移入回收站」触发按钮，任务未被移入回收站。
- **日历键盘**：Shift+Tab 回到「选择日期」回车 → 日历弹出层打开且焦点落在日格；方向键 → 移动一天、↓ 跳一周，焦点随日格移动；Enter 选中后日历关闭、任务改期生效。
- **详情层返回**：Esc 关闭详情层，焦点回到笔记关联条胶囊。
- **设置窗口**：Tab 到侧栏「设置」回车打开独立设置窗口；Tab 焦点环逐项可见；Tab 到「外观」回车 → Tab 到当前主题卡 → 方向键 →/→/← 依次切到 浅色 → 深色 → 浅色（`settings_get.theme` 同步写库、焦点随卡片移动）；Shift+Tab 回到「数据管理」回车 → Tab 到「从备份恢复…」回车打开说明面板，默认焦点「取消」，Tab 在 取消 ↔ 选择备份文件… 间循环，Esc 关闭后焦点回到「从备份恢复…」；Tab 到窗口关闭按钮 Enter 关闭设置窗口，主窗口与数据仍在。

### 2.3 窄窗口走查（真实窗口 820×560，9 / 9 断言）

- 用 Win32 `MoveWindow` 把真实主窗口缩到最小内容尺寸 **820×560**（系统 150% 缩放，外框含不可见缩放边框 834×568；`innerWidth/innerHeight` 校验 820×560）。
- 820 宽：侧栏收成 60px 图标栏（图标块 22px、文字隐藏）、无横向溢出；今日页内联新建行与创建按钮完整可见；任务页工具栏折行且「新建」按钮不被窗口按钮遮挡、行高 36；计划页周视图纵向堆叠（7 天一天一段、每段 >500 宽）；笔记页保持 280 列表 + 编辑器（正文与关联条均在视口内）；笔记页任务详情层整宽覆盖主区、显示返回键、关联区与底部「移入回收站 / 取消 / 保存」不被遮挡；返回键关闭详情层回到笔记页。

### 2.4 原生系统对话框（6 / 6 断言）

不使用调试预设路径，真实触发 `tauri-plugin-dialog`：点击「完整备份…」弹出系统保存对话框（窗口类 `#32770`、标题「保存完整备份」、属于 chronote 进程）；关闭 / 取消后无面板、无错误提示、仍在数据管理、`last_backup_at` 不变；点击「从备份恢复…」的「选择备份文件…」弹出系统打开对话框（标题「选择备份文件」）；取消后仍停在恢复入口、无错误提示、无意外文件。

## 3. AC-38 性能实测（release 优化构建，本机）

测试集：`debug_seed_perf_data` 写入 **10,000 任务 / 1,000 笔记（平均 5,000.1 字符，含 1 篇 100,000 字符）/ 500 关联**；数据库 19,533,824 字节（约 18.6 MB）。种子写入 354 ms；退出码 0。测量：先由 debug 种子命令写入同一数据目录，再用 **release `chronote.exe`（`--release --features custom-protocol`）** 打开，经 WebView2 调试端口在页面内用 `performance.now()` 打点；页面切换（循环 今日→任务→计划→笔记→回顾）与搜索各 30 次；完整 JSON 见 `assets/S8-perf-release.json`，存储探针见 `assets/S8-perf-probe.txt`。

| 环节 | 预算（§10） | 实测（release） | 判定 |
| --- | --- | --- | --- |
| 启动 → 首帧可交互 | ≤ 1 s | 页面导航起算 **746 ms**（DCL 308 ms；含打开库、只读 `quick_check`、装载快照、首屏今日） | **通过**（口径见下方说明） |
| 快照重建（每次写后） | ≤ 20 ms | 存储 release 探针 **p95 13.82 ms**（30 次：min 8.60 / median 10.63 / max 16.85） | **通过** |
| 页面切换到可交互 | p95 ≤ 1 s | 全部 30 次 **p95 164.6 ms**（median 62.9 / max 227.6）；分页 p95：今日 93.7 / 任务 50.7 / 计划 65.8 / 笔记 227.6 / 回顾 62.9；任务页 9,729 行仅挂载 29 行 | **通过** |
| 任务搜索（内存） | ≤ 5 ms | core 纯投影 **p95 2.16 ms**（跨 30 次，返回 1 行）；真机 IPC 端到端 **p95 4.5 ms**（median 3.6 / max 11.4，30 次） | **通过** |
| 笔记搜索（数据库 LIKE） | p95 ≤ 100 ms | 真机 IPC 30 次 **p95 37.2 ms**（min 26.1 / median 29.2 / max 39.8） | **通过** |
| 单次写事务（含落盘） | ≤ 30 ms | 真机 30 次状态切换 **p95 20.7 ms**（min 16.7 / median 18.5 / max 21.1，含 `synchronous=FULL` 提交 + 快照重建 + IPC）；存储探针纯 SQLite 写 p95 2.40 ms | **通过** |
| 打开 100,000 字符笔记 | ≤ 200 ms | 真机 30 次 **p95 174.7 ms**（min 126.0 / median 146.3 / max 180.8） | **通过** |
| 备份 / 恢复 | 显示进行中；无硬指标 | 18.9 MB 完整备份 **116.8 ms**；恢复 / 备份进行中面板在 S7 已验（Esc / 遮罩不关闭） | 通过（无硬指标） |

**启动口径说明**：预算“启动到首帧（打开库、`quick_check`、装载快照）”以页面导航起点到今日页可交互（应用内 `performance.now()`）计为 **746 ms**，通过。另记录进程启动（`spawn`）到 CDP 可连并看到 `#h-today` 的外部墙钟为 **1567 ms**，其中约 0.8 s 发生在 WebView2 宿主进程创建与导航开始之前（非数据库/快照/前端代码），且带调试端口附加；该外部口径不计入“打开库 / 装载快照”预算，如按进程总启动计则超过 1 s（如实记录，本机 WebView2 启动固定开销为主，未做进一步优化）。

### 3.1 优化前（debug 基线）与优化后对比

| 项 | 优化前（debug 基线） | 优化后（release 最终） | 主要手段 |
| --- | --- | --- | --- |
| 任务页切换（9,729 行） | p95 1730.7 ms，挂载 9,729 行 DOM | p95 **50.7 ms**，挂载 **29** 行 | 任务页窗口化渲染 |
| 全部页面切换（30 次） | p95 1641.3 ms | p95 **164.6 ms** | 任务 / 回顾窗口化 + 启动 / 刷新减负 |
| 回顾页切换 | 基线 debug ~365 ms（1,700+ 行） | release p95 **62.9 ms** | 回顾三节窗口化 |
| 快照重建 | debug p95 47.2 ms | release p95 **13.8 ms** | 笔记覆盖索引（避开正文溢出页）、任务排序移入内存、日期快速解析、快照缓存索引 |
| 任务搜索 IPC | debug p95 12.9 ms | release p95 **4.5 ms**（core 2.16 ms） | `contains_ascii_ci` 去分配、任务行关联计数一次遍历 |
| 单次写事务 | debug p95 59.8 ms | release p95 **20.7 ms** | 快照重建优化（写本身 1–2 ms） |
| 打开 100k 笔记 | debug p95 147.8 ms（release 初测 240.7 ms，受列表重渲染影响） | release p95 **174.7 ms** | 笔记列表行 memo 化，输入 / 切换不再重渲染 1,000 行 |
| 笔记搜索 | debug p95 49.2 ms | release p95 **37.2 ms** | 无结构变化（原本达标） |
| 完整备份（18.9 MB） | debug 1211.2 ms | release **116.8 ms** | release 优化构建（无硬指标） |

未触发技术方案 §10 的后备手段（FTS5 / CodeMirror 6 / 增量快照）：全部指标在 release 本机预算内。

### 3.2 证据

- [AC-38 release 性能结果 JSON](assets/S8-perf-release.json)
- [存储 release 探针输出](assets/S8-perf-probe.txt)
- [仅键盘：完成任务后的详情层与关联胶囊（深色）](assets/S8-keyboard-done.png)
- [仅键盘：设置窗口外观主题切换后回到数据管理（浅色，焦点在「从备份恢复…」）](assets/S8-keyboard-settings.png)
- [窄窗口 820×560：今日（深色）](assets/S8-narrow-today.png)
- [窄窗口 820×560：任务（深色）](assets/S8-narrow-tasks.png)
- [窄窗口 820×560：计划周视图纵向堆叠（深色）](assets/S8-narrow-plan.png)
- [窄窗口 820×560：笔记三栏（深色）](assets/S8-narrow-notes.png)
- [窄窗口 820×560：笔记页任务详情层（深色）](assets/S8-narrow-detail-layer.png)

## 4. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 性能测量环境 | 本机 Windows 11 x64，系统 150% 缩放；其他程序 / 另一会话可能带来瞬时抖动 | 采样 30 次取 p95；release 探针与真机结果为两次独立采样；存储探针显示同一代码路径曾有 12～16 ms p95 波动；本报告保留最终一次完整 release 结果（`S8-perf-release.json`）与探针（`S8-perf-probe.txt`） |
| 启动外部口径 | 应用内导航起算 746 ms 达标；`spawn`→可交互外部墙钟 1567 ms | 见 §3 说明；WebView2 宿主进程启动不是本应用数据库 / 快照 / 前端耗时，未纳入预算判定，但如实记录为超 1 s 的外部观测 |
| 焦点提示样式 | 通用控件为 2px 强调色焦点环；任务详情标题 / 描述为强调色边框 + 3px 浅强调光晕；笔记标题为强调色下划线；笔记正文编辑区不画外框（沿用插入光标与工具行焦点） | 键盘走查断言校验「焦点可见」时对文本字段接受上述强调色边框 / 光晕 / 下划线；设计约束“2px 焦点环”在文本字段上以既有 S1/S3 视觉样式体现，未在本轮改动 |
| 虚拟化列表的可访问性 | 任务页 / 回顾页只挂载可视区附近行 | 屏幕阅读器读到的是已挂载行；键盘 ↑↓ 焦点进入边缘时随滚动补挂载（S8 未对超长列表边缘焦点逐项断言；AC-37 主路径在短列表） |
| 键盘 | AC-37 主路径 + sheet / 日历 / 设置 / 主题卡全部仅键盘通过；原生系统对话框仅「打开」与取消（Win32 关闭） | 原生保存对话框内的输入路径选择由系统控件负责，未用键盘自动化输入路径保存（S7 已通过预设路径覆盖保存全流程） |
| 窄窗口 | 真实窗口 820×560 核对主窗口各页 + 笔记页详情层；设置窗口最小 700×460 在 S6 以视口模拟核对 | 本轮未再对设置窗口做真实窗口缩放 |
| 视觉打磨 | 改动：清除旧提示条、主题卡方向键、窗口化列表、笔记列表 memo 化；字体方案维持捆绑 Inter + Noto Sans SC（无衬线） | 真机截图核对：S8 键盘 / 窄窗口 / S7 面板 / S6 设置；未发现需要返工的视觉回归 |
| 全量回归 | S6 61/61、S7 108/108、S8 键盘 39/39、窄窗 9/9、原生对话框 6/6、回顾回归 4/4；Rust 114 通过 + 1 忽略、UI 44 | 全部门通过；未验项已在上表列明 |
| 测试数据 | 测试创建的 `%LOCALAPPDATA%\com.chronote.app` 与临时备份 / 脚本目录已清理，无残留 `chronote.exe` | 所有者首次启动仍为空库 |

## 5. 最终验收结论（S0～S8）

- **S0 地基**：`docs/reports/S0-foundation.md`（AC-01）
- **S1 任务与今日**：`docs/reports/S1-tasks-today.md`
- **S2 计划**：`docs/reports/S2-plan.md`
- **S3 笔记**：`docs/reports/S3-notes.md`
- **S4 双向关联**：`docs/reports/S4-links.md`
- **S5 回顾**：`docs/reports/S5-review.md`（AC-24～27）
- **S6 回收站与设置窗口**：`docs/reports/S6-trash-settings.md`（AC-28～30）
- **S7 备份与恢复**：`docs/reports/S7-backup-restore.md`（AC-31～35）
- **S8 打磨与验收**：本报告（AC-37、AC-38；并回归 AC-01～36 关键路径）

产品文档 AC-01～AC-38 在各切片报告中逐条核对通过；技术方案 §13 的 S0～S8 八个切片全部落地；界面按 `docs/ui-design-v0.3.md` 实现；结构守卫、Rust 工作区测试、前端单测与构建、真机自动化走查全绿。首版功能与质量基线完成。
