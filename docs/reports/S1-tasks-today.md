# S1 任务与今日 · 验收记录

- 日期：2026-12-20
- 切片：S1 任务与今日（技术方案 §13）
- 对应验收：AC-02～06、08、11、12
- 结论：**自动化全过；真机走查通过（107 / 107 项断言）**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| `chronote-core` | 沿用 S0 的领域模型、校验、流转、排序与投影；`crates/chronote-core/tests/contract.rs`、`fixtures/contract/` | 口径无改动（今日三组 / 任务页交集 / 排序仍是唯一权威）。契约夹具新增 4 个：`task.json`（含多行描述）、`workspace.json`（全任务 + 笔记摘要 + 关联，含回收站对象）、`tasks_view.json`（未完成在前已完成在后）、`task_query.json`（`TaskQuery` 序列化形状）；`contract.rs` 6 项 |
| `chronote-storage` | 沿用 S0 的任务 CRUD、回收站软删、快照装载与事务单元 | 无口径改动；S1 的写命令直接复用 `create_task` / `update_task` / `set_task_status` / `set_task_date` / `trash_task` |
| `src-tauri` | `src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`、`src-tauri/capabilities/main.json`、`src-tauri/Cargo.toml` | 读命令：`view_tasks(query)`、`workspace_snapshot`；写命令：`task_create`、`task_update`、`task_set_status`、`task_set_date`、`task_trash`。写路径：`spawn_blocking` → `write_task`（锁连接 → `SystemClock.stamp()` → 单个 `BEGIN IMMEDIATE` 事务的 Db 方法 → 成功后 `load_workspace` → `RwLock` 整体替换快照 → 返回受影响 `Task`）；失败时快照不动。`task_set_date` 接收 `Option<NaiveDate>`（`null` = 取消安排）。capability 增补 `core:window:allow-destroy`、`core:event:allow-listen`、`core:event:allow-unlisten`（供 `onCloseRequested` 未保存离开保护）；`chrono` 加入 `src-tauri` 依赖 |
| 前端共享层 `ui/src/shared/` | `contract.ts`、`ipc.ts`、`format.ts`、`dom.ts`、`Segmented.tsx`、`NoticeBar.tsx`、`Sheet.tsx`、`FloatLayer.tsx` | 契约镜像补齐 `Task` / `TaskRow` / `NoteSummary` / `Link` / `Workspace` / `TaskQuery` / `TasksView` / `NewTask`；IPC 封装补齐 7 个命令（错误统一 `toIpcError`）；日期格式化（`fmtStamp` / `fmtMD` / `fmtMDW` / `relDay` 等）；分段控件（radiogroup 方向键）；通知条；底部 sheet（遮罩、自动聚焦取消、Tab 焦点陷阱、Esc = 取消、关闭后回焦）；浮层（菜单 / 日历：锚定触发元素、catch 遮罩、方向键 / Esc / Tab 全局处理、周一为首月网格、今天高亮、`data-date` 单元格） |
| 今日页 `ui/src/today/TodayPage.tsx` | 内联新建行（`QuickAddRow`：输入框 + 固定「今天」胶囊 + 错误行；Enter 提交、Esc 关闭、IME 组合输入保护）；真实三分组：今日待办 / 待续任务（逾期未完成，带「计划于 M 月 D 日」标签，日期不变）/ 今日已完成（默认折叠，显示「完成于 …」）；空状态换成原型文案「今天还没有安排 / 在上面记下一件事，或到任务页把收集的事情安排到今天。」+「前往任务页安排」按钮 |
| 任务页 `ui/src/tasks/` | `TasksPage.tsx`、`QuickAddRow.tsx`、`TaskItem.tsx`、`TaskDetail.tsx`、`grouping.ts` | 工具条：标题、计数「未完成 N · 已完成 M」（全局计数）、状态分段（未完成 / 全部 / 已完成）、「未安排」筛选胶囊、标题搜索（含清空按钮）、「新建」；内联新建行（Esc 关闭并回焦「新建」）；列表分段（未安排 / 有日期 / 已完成，只保留非空段；有搜索或「未安排」筛选时平铺一张卡，顺序完全按后端）；分组只做展示分段（`grouping.ts`，单测覆盖）；空库与无结果两套空态（无结果含「清空筛选与搜索」）；任务行：圆形完成控件、标题按钮、待续标签、计划日期相对文案、关联计数标记、⋯ 菜单；行间 ↑↓ 移动焦点 |
| 任务详情栏 `ui/src/tasks/TaskDetail.tsx` | 宽窗口 340px 右侧栏（主内容 `.page-scroll` 让出 340px，工具条保持整宽）；窄窗口（< 880px）覆盖主区整宽的独立层 + 顶部返回键；标题 / 描述文本域（`is-invalid` + 字段错误行）、状态块（标记为已完成 / 重新打开）、计划日期块（今天 / 选择日期… / 取消安排；显示 `M 月 D 日 周X` 或「未安排」）、创建 / 更新时间；底部「移入回收站」+ 取消 / 保存；打开时聚焦标题（光标在末尾）；描述自动增高 |
| 应用编排 `ui/src/app/` | `App.tsx`、`Sidebar.tsx` | 页面切换、详情栏、浮层、sheet、通知条、焦点恢复（`focusQueue` + 渲染后 effect）集中编排；侧栏新增计数（今日 = 今日待办 + 待续；任务 = 未完成数；笔记为快照内未删除数；0 不显示）；离开保护三选 `askDetailDiscard`（不保存 / 取消[默认] / 保存）在切换页面/关闭详情/关闭窗口三条路径复用；行菜单（安排到今天[已是今天禁用] / 选择日期… / 取消安排[无日期禁用] / 移入回收站[danger，分隔]）；移入回收站确认 sheet；各操作的真实通知（创建 / 改期 / 取消安排 / 日期未变化 / 移入回收站 / 保存失败） |
| 样式 | `tokens.css`、`controls.css`、`shell.css`、新增 `detail.css`、`overlays.css`、`main.tsx` | 取值全部按 `ui-design-v0.3.md`：搜索框、内联新建卡、分组折叠、通知条、详情栏、sheet、菜单、日历、焦点环、入场动效（尊重 reduced-motion）；窄容器查询（< 880px）侧栏 60px + 详情整宽层 + 内容不让栏 |
| 前端单测 | `ui/tests/unit/contract.test.mjs`、`grouping.test.mjs`、`format.test.mjs` | 契约扩展为 9 个接口字段集 + 7 项夹具测试；新增 `grouping.test.mjs` 5 项；格式函数扩到 7 项 |

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **91 通过 / 0 失败**：chronote-core 40（contract 6、domain 22、views 12）；chronote-markdown 14；chronote-storage 37；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **22 项**（契约 7、格式 7、分组 5、图标 2、主题 1） |
| `npm --prefix ui run build` | 通过：`ui/dist` 约 3.5 MB（JS 286.6 KB、CSS 95.8 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（debug 内嵌 `ui/dist`，增量 5.0s；另一会话的 cargo 运行时已错峰等待，未并行） |

### 2.1 本轮新增的自动化覆盖

- **契约夹具（core）**：`Task`（含多行描述、可空字段）、`Workspace`（含回收站对象与关联）、`TasksView`（未完成在前、已完成在后、回收站不进列表）、`TaskQuery` 序列化形状；与 `contract.ts` 字段集在 UI 单测中逐字段比对。
- **任务页投影（views，S0 已测，S1 继续把关）**：状态 × 未安排 × 搜索的交集；计数覆盖全部未进回收站任务；只匹配标题、ASCII 大小写不敏感、首尾空白归一；空操作不改变快照。
- **展示分段（UI 单测，`grouping.test.mjs`）**：默认两段（未安排 / 有日期）；全部三段且只留非空段；已完成只有一段；有搜索或「未安排」筛选时平铺并保持后端顺序（仅空白搜索等于未搜索）；空结果不产生空段。

## 3. 真机验证（自动化驱动，非纯手工）

环境：Windows 11 x64（10.0.26300），WebView2 运行时；`chronote.exe`（debug + `custom-protocol`，内嵌 `ui/dist`）。以 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9335` 打开 WebView2 调试端口，Node WebSocket 脚本经 CDP 驱动真实的键盘 / 点击 / 输入事件、模拟深浅主题与 860×760 窄窗口，并抓取页面截图。测试前 `%LOCALAPPDATA%\com.chronote.app` 不存在（干净数据目录）。

**汇总：107 / 107 项断言通过；0 页面异常；0 `console.error`；0 外部网络请求**（全部 108 个请求均为 `http://tauri.localhost/…` 静态资源或本地 IPC）。两次正常关闭窗口进程退出码均为 0。

### 3.1 AC 对照（真机）

| 验收 | 真机核对结果 |
| --- | --- |
| AC-02 今日快速录入 | 空数据目录启动显示今日空状态；提交空 / 仅空白 / 201 字符标题被阻止，保留输入、显示字段错误、焦点回输入框；有效标题提交后一次创建一个未完成任务，进入「今日待办」，计划日期为今天，输入框清空且焦点留在输入行；连续提交按创建时间升序；底部通知「已创建「…」」+「计划日期为 …」 |
| AC-03 任务页不选日期创建 | 任务页「新建」打开内联新建行（Esc 关闭并回焦「新建」）；不选日期提交 → 进入「未安排」段，不出现在今日页，任务计数同步；重启后仍在未安排。（日 / 周计划页属 S2，未验） |
| AC-04 字段校验 | 今日快速录入的空 / 空白 / 超长（201 标量）标题：阻止提交、保留输入、显示字段错误（「任务标题不能为空」/「任务标题最多 200 个字符（当前 201 个）」）、焦点留在输入框，重新输入后错误清除；任务页快速录入共用同一组件与提交路径（该页真机验证 Esc 关闭回焦「新建」、提交进未安排）；详情栏清空标题点保存：字段错误 + 保留草稿（标题与描述未丢）+ 焦点回标题、不关闭；描述上限 2,000 由 core 校验测试覆盖（含增补平面标量） |
| AC-05 状态 × 未安排 × 搜索交集 | 分段「未完成 / 全部 / 已完成」分别得到 未安排+有日期 / 三段 / 仅已完成；计数始终是全局（未完成 N · 已完成 M）；「未安排」胶囊只留无日期任务；搜索 `RUST` 大小写不敏感命中标题、只含空白的搜索等于未搜索、无结果时显示空态与「清空筛选与搜索」；交集为空显示空态；清空全部条件后恢复默认分组且计数不变（数据未改） |
| AC-06 未保存离开三选 | 详情修改标题后点关闭 → sheet「保存修改？ / 「…」有尚未保存的修改。」三选「不保存 / 取消 / 保存」，默认焦点「取消」；点取消 / 按 Esc 留在详情且草稿保留；「不保存」丢弃并关闭；「保存」先校验，成功才关闭，行标题更新，失败则报字段错误、不关闭；右上角关闭窗口在脏详情时同样被拦截（`preventDefault` + 三选）：取消则窗口仍在，不保存则丢弃并退出（退出码 0） |
| AC-08 待续任务 | 计划日期为昨天的未完成任务出现在今日页「待续任务」组，带「计划于 12 月 19 日」标签，计划日期未被自动改动；「安排到今天」后进入「今日待办」且待续组消失；改为昨天又回到待续（日期字段保持昨天） |
| AC-11 完成 / 重开 | 今日页（及任务页行内、详情栏按钮）完成任务 → 进入「今日已完成」，默认折叠，展开显示「完成于 今天」；计划日期保留；重新打开 → 完成时间清空，按日期回到今日待办 / 待续任务；今日页完成切换后焦点按计划落到下一行 / 上一行 / 首个复选框 / 快速录入行。（计划页保留原计划日期属 S2 未验；计划日期未被改写已在数据与重启中核对） |
| AC-12 重新打开逾期完成 | 昨天计划、后来完成的任务重新打开后回到「待续任务」（完成时间清空、日期仍为昨天）；见 AC-08 与 AC-11 的真机步骤 |
| 改期 / 取消安排（S1 范围） | 日历弹出层：当月标题、今天强调描边与 `is-today`、点选昨天后日期胶囊显示「昨天」且焦点回到胶囊；从行菜单进入日历锚定在行上并选中今天；选昨天、明天、今天、取消安排逐项走查，任务始终是同一 id（无副本），通知分别为「已改期到 M 月 D 日（周X）」「已取消安排「…」的日期」「日期没有变化」；详情栏日期块「今天 / 选择日期… / 取消安排」同样验证（已是今天时「今天」禁用） |
| 关联 / 回收站边界 | 行与详情只提供「移入回收站」（确认 sheet：取消保留 / 确认后任务从列表与今日页隐藏、通知「已将「…」移入回收站」、侧栏计数更新；若当前在详情中打开则同时关闭）；恢复与永久删除属 S6 未验 |

### 3.2 其他真机核对项

- **详情栏布局**：1200 宽时详情栏宽 340px 停靠右侧，工具栏保持整宽（页面 margin-right 0），列表内容区让出 340px（`.page-scroll` margin-right 340px），卡片在详情栏左缘前 28px 收住；打开详情自动聚焦标题、光标在末尾；描述含换行保存后行/详情/重启均保留；元信息「创建 … · 更新 …」按本地时间格式化。
- **行菜单与键盘**：⋯ 打开菜单（四项 + 分隔线，「移入回收站」为 danger）；打开后焦点在第一个可用项；↑↓ 在菜单项间移动（实测「安排到今天」→「选择日期…」）；Esc 关闭并把焦点还给触发按钮；菜单执行改期后焦点回到该行 ⋯ 按钮；行间 ↑↓ 在行标题之间移动焦点；移入回收站确认 sheet 默认焦点在「取消」。
- **窄窗口（CDP 模拟 860×760）**：侧栏收成 60px 图标栏（导航文字隐藏、品牌竖排）；任务页列表正常；打开详情变为覆盖主区的整宽独立层（left 60、top 52、宽 800），顶部带返回键，页面内容不让栏（margin-right 0）；退回 1200 宽恢复 220 侧栏 + 340px 详情栏。
- **深浅主题**：CDP 模拟 `prefers-color-scheme`，在浅色 / 深色下分别截图核对任务页、详情栏、sheet、菜单、日历（令牌随主题切换，无硬编码白底 / 黑字残留）。
- **重启持久化**：关闭后重新启动：今日页「今日待办 1 / 今日已完成 1」且已完成组仍默认折叠；侧栏计数 今日 1 / 任务 4；任务页（全部）未安排 3 / 有日期 1 / 已完成 1 及段内顺序；详情栏标题与多行描述完整保留；回收站任务不出现在任何列表。
- **无虚假成功**：保存仅在命令成功后显示通知并关闭；失败（校验 / 存储）保留草稿与打开状态。

### 3.3 截图证据

- [今日页（已录入，深色）](assets/S1-today-filled.png)
- [任务页（深色）](assets/S1-tasks.png)
- [任务详情栏（浅色）](assets/S1-task-detail-light.png) · [任务详情栏（深色）](assets/S1-task-detail-dark.png)
- [未保存三选 sheet](assets/S1-save-changes-sheet.png)
- [任务行菜单](assets/S1-task-menu.png)
- [日历改期浮层](assets/S1-calendar.png)
- [窄窗口详情整宽层](assets/S1-narrow-detail.png)

## 4. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 详情栏「关联笔记」区 | 未做（S1 不显示该区） | 关联选择器与「新建笔记并关联」属 S4；`TaskRow.linked_notes` 已由投影提供，行上 > 0 时显示关联计数标记 |
| 回收站恢复 / 永久删除界面 | 未做 | S1 只提供「移入回收站」（事务内只写 `deleted_at`，不删行、不删关系）；恢复 / 永久删除 / 清空属 S6 |
| 详情栏关闭动效 | 开门有入场动效（slide / fade，约 180ms，reduced-motion 关闭），关闭即时移除 | 原型即关；若 S8 视觉打磨需要退出动效再补 |
| 主题偏好 | 仍固定跟随系统 | 设置窗口「外观」三卡与持久化属 S6 |
| 计划 / 笔记 / 回顾 / 设置页 | 占位「这一页还没有实现」 | 分别属 S2 / S3 / S5 / S6；不展示假数据、不提供假操作 |
| AC-11 的「计划页保留原计划日期」 | 计划页本身未验 | S2 落地计划页后走查；S1 已验证完成任务不改写计划日期、今日已完成按完成日期显示 |
| AC-07「同一任务出现在目标日期、原日期不留副本」 | 数据层已在 S1 验证（改期作用于同一 id、从原组移出） | 日 / 周计划视图呈现属 S2 |
| 窄窗口真机 | 以 CDP 设备指标模拟 860×760 核对（容器查询生效） | 真实拖动窗口缩放与仅键盘完整走查留 S8 复核 |
| 仅键盘完整路径 | S1 已真机验：Enter 提交、Esc 关新建行、行间 ↑↓、菜单 ↑↓ / Esc / 回焦、sheet 默认焦点与 Esc 取消 | 全应用仅键盘走查按技术方案属 S8；sheet 内 Tab 焦点循环、菜单 / 日历的 Tab 收起、日历方向键（±1 / ±7 天）与上 / 下月按钮已实现但**未单独真机断言**，S8 走查时复核 |
| capability 增补 | `core:window:allow-destroy`、`core:event:allow-listen`、`core:event:allow-unlisten` | `onCloseRequested` 拦截需要事件监听，放行销毁由前端在确认后调用 `destroy()`；仍逐项列出，无 `core:default` / 通配 |
| 运行环境备注 | 另一会话在并行构建另一项目的 cargo；本轮所有 cargo 命令 `--jobs 2`、串行，并在构建前等待 cargo 空闲 | 未并行跑任何 cargo 或大型前端构建 |

## 5. 下一片（S2 计划）入口

- `chronote-core` 的 `views::plan`（日 / 周投影）已就绪并有 12 项视图测试把关；`src-tauri` 的 `task_create`（带 `planned_date`）与 `task_set_date`（安排已有任务）已可供计划页复用。
- 可复用的前端件：`QuickAddRow`（带固定日期标签）、`FloatLayer`（菜单 / 日历）、`TaskDetail`、`TaskItem`、`askDetailDiscard`、`focusQueue`。
- S2 待做：计划页（日 / 周视图切换、日期切换、周一起始的 7 天堆叠）、按所选日期新建任务（默认计划日期为所选日期而非今天，AC-09）、从计划页安排已有任务（获得所选日期、不生成新任务，AC-10）、计划页上的改期（AC-07）与已完成保留原日期显示（AC-11 计划页侧）。
