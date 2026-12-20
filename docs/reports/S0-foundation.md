# S0 地基 · 验收记录

- 日期：2026-12-20
- 切片：S0 地基（技术方案 §13）
- 对应验收：AC-01
- 结论：**自动化全过；真机 AC-01 通过**（单实例、空数据目录启动到今日页空状态、无登录与联网提示）

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| Workspace 与 lints | `Cargo.toml`、`clippy.toml`、`.gitignore` | 成员 `crates/chronote-core`、`crates/chronote-storage`、`crates/chronote-markdown`、`src-tauri`；`unsafe_code = "forbid"`、clippy 拒绝 `unwrap_used` / `expect_used` / `undocumented_unsafe_blocks`；依赖版本只在 `[workspace.dependencies]` 声明 |
| `chronote-core` | `crates/chronote-core/src/**` | 实体（`task` / `note` / `link`）、字段校验（`limits`、`validate`，按 Unicode 标量）、状态流转（完成 / 重开 / 改期 / 取消安排 / 编辑）、排序（`sort`，4.7）、回收站（`trash`）、搜索（`search`）、注入时钟（`clock`：`SystemClock` / `FixedClock`）、快照（`workspace`）、五个投影（`views::{today, tasks, plan, review, trash}`） |
| `chronote-storage` | `crates/chronote-storage/src/**` | SQLite（rusqlite bundled）：建表与 `schema_version` 校验、PRAGMA（WAL / foreign_keys / synchronous=FULL / busy_timeout=5000 / locking_mode=EXCLUSIVE）、任务 / 笔记 CRUD、关联（幂等）/ 解除 / `create_note_linked` / `create_task_linked`（单事务）、回收站与级联、快照装载、笔记 `LIKE` 搜索（转义、只读）；测试专用故障注入点（`cfg(test)`） |
| `chronote-markdown` | `crates/chronote-markdown/src/lib.rs` | 白名单渲染：1～3 级标题（4～6 降为 h3）、列表 / 嵌套列表、禁用勾选框、引用、代码块、行内代码、强调、`http`/`https` 链接（其余协议降为文字）、`<br>`、图片只留替代文字、原始 HTML 丢弃、扩展不开启；`pulldown-cmark` 只开 tasklist |
| 契约夹具 | `fixtures/contract/today_view.json`、`today_view_empty.json` | `chronote-core/tests/contract.rs` 产出 / 比对；`ui/tests/unit/contract.test.mjs` 与 `ui/src/shared/contract.ts` 比对 |
| `src-tauri` | `src-tauri/src/{main,lib,state,commands,error}.rs`、`tauri.conf.json`、`capabilities/main.json`、`build.rs`、`icons/` | Tauri 2 最小应用壳：窗口 1200×760（最小 820×560，无边框，底色 `#1c1c1e`，CSP 按技术方案 8.3 + `devCsp`）、单实例插件、启动时打开 `%LOCALAPPDATA%\com.chronote.app\chronote.db` 并装载快照、命令 `view_today` 与 `app_data_info`、IpcError 结构；capability 逐项列出 5 个窗口权限（拖动 / 内部双击最大化 / 最小化 / 切换最大化 / 关闭） |
| 前端外壳 `ui/` | `ui/src/styles/*.css`、`ui/src/shared/*`、`ui/src/app/*`、`ui/src/today/TodayPage.tsx`、`ui/src/main.tsx` | React 19 + TS + Vite（端口 1431）：`tokens.css`（深色默认 + `[data-theme="light"]` 覆盖，全部色 / 字阶 / 间距 / 圆角 / 高度 / 投影令牌）、`fonts.css`（由 `scripts/gen-fonts.mjs` 生成：Inter Variable latin + 思源黑体 66 片 ≥ 50，共 2.88 MB，OFL 许可证入库）、`base.css`、`controls.css`（按钮 / 图标键 / 分段 / 胶囊 / 输入框 / 完成控件 / 标签）、`shell.css`；`icons.tsx` 精灵（41 个符号：31 线性 + 10 图标块字形）；侧栏 6 个 22px 彩色圆角图标块、工具栏、窗口按钮、今日页空状态 / 只读行、错误提示与重试；`theme.ts` 跟随系统深浅色；`ipc.ts` 仅封装 `view_today` |
| 工程文档与脚本 | `AGENTS.md`、`scripts/structure-guards.sh`、`scripts/gen-fonts.mjs`、`scripts/gen-app-icon.mjs` | 结构守卫 6 类；字体与图标生成器 |

S0 的 `view_today` 返回真实投影；空库时为三组皆空的 `TodayView`。今日页在空库时显示空状态；若库里有数据（仅测试可造）则以**只读**行展示三组，完成控件禁用，不声称可交互。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **87 通过 / 0 失败**：chronote-core 36（contract 2、domain 22、views 12）；chronote-markdown 14；chronote-storage 37；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` 10 项（契约 3、格式 4、图标 2、主题 1） |
| `npm --prefix ui run build` | 通过：`ui/dist` 约 3.4 MB（JS 257 KB、CSS 88 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（debug 内嵌 `ui/dist`；首次全量 2m43s，增量 < 5s） |

### 2.1 测试覆盖到的规则（S0 范围）

- **校验（5.1-1、5.2、AC-04/17 领域侧）**：任务标题去空白后 1～200 标量、描述 ≤ 2,000、笔记标题可空 ≤ 200、正文 ≤ 100,000；按 Unicode 标量计数（含增补平面 emoji 用例）；校验失败不创建、不改字段。
- **状态流转（5.1-3/4/5、AC-07/08/11/12 领域侧）**：完成保留计划日期、重开清空完成时间且日期不变、改期作用于同一对象、空操作不改 `updated_at`。
- **笔记空转（2.5、U-11）**：内容未变（含仅空白差异）→ `changed = false`、不开写事务、不动 `updated_at`。
- **今日（4.2）**：三组互斥；完成于昨天但计划日期是今天不进今日已完成；无日期 / 未来 / 回收站不进三组；`linked_notes` 不计回收站内笔记；换“今天”时钟后分组随动。
- **任务页（4.3、AC-05）**：状态 × 未安排 × 搜索交集；搜索只匹配标题、ASCII 大小写不敏感、首尾空白归一；计数覆盖全部未在回收站任务；清空条件不改变快照。
- **计划（4.4、AC-11）**：周一起始的 7 天；跨日完成仍留在原计划日期；周内任一天作参数结果一致。
- **回顾（4.5、AC-24～27）**：完成 / 新建笔记 / 待继续计划三列表与三数字同源；完成日期分组倒序；范围外创建范围内修改不计入；重新打开不计完成但回到待继续；改期到范围外移出且不复制。
- **关联与隐藏（4.8、5.3、AC-28/29/30 语义）**：一端在回收站隐藏、隐藏计数；单方恢复仍隐藏；双方恢复重现；`link` 幂等返回“已关联”；`unlink` 只删关系；永久删除只删所选对象及其关系（数据库外键级联实测）。
- **笔记搜索（4.6、AC-16）**：标题 / 正文匹配；`%` `_` `\` 按字面量；排除回收站；空查询返回空；搜索前后行与 `updated_at` 不变；片段约 72 字符带省略号。
- **事务原子性（5.2、5.3-3、AC-18/19/22 存储侧）**：`create_note_linked` / `create_task_linked` 成功时两行同现；注入故障点 `AfterNoteInsert` / `AfterTaskInsert` 后整体回滚（无新对象、无单向关联），连接可继续使用。
- **建表与不变量（2.2、2.4）**：三表 + meta + 7 个索引；CHECK 拒绝“done 无 completed_at / todo 有 completed_at / 日期长度 ≠ 10”；悬空关联被外键拒绝；关联主键拒绝重复；未知 `schema_version`（99）拒绝打开且不改写库；重开已存在库数据保留。
- **Markdown（8.1、AC-14/36 单元侧）**：14 组对照表（标题降级、嵌套列表、任务列表禁用勾选、代码块转义、链接协议白名单、图片替代文字、原始 HTML 丢弃、实体不作标记、`href` 属性转义、扩展不开启、输出仅白名单标签）。
- **单实例锁探针（5.6-2、U-08）**：见 §3.2。

## 3. 真机验证（自动化驱动，非纯手工）

环境：Windows 11 x64（10.0.26300），WebView2 运行时；`chronote.exe`（debug + `custom-protocol`，内嵌 `ui/dist`）。用 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333` 打开 WebView2 调试端口，经 CDP 检查 DOM、计算样式、字体、网络与进程行为，并截图核对深 / 浅两套主题。

### 3.1 AC-01：空数据目录启动 → 今日页空状态

启动前 `%LOCALAPPDATA%\com.chronote.app` **不存在**（已确认并清空）。首次启动后：

- **32 / 32 项断言通过**，0 页面异常、0 `console.error`。要点：
  - 窗口标题「时简 Chronote」；窗口内尺寸 1200×760；无横向溢出、无纵向滚动。
  - 工具栏「今日　12 月 20 日 周日」；空状态「今天还没有安排 / 数据库里还没有任务。快速录入与今日安排将在 S1 接入。」；无分组卡、无行。
  - 无登录、注册、账号、联网、网络类文案（AC-01“无登录与联网提示”）。
  - 侧栏：6 个图标块（今日 / 任务 / 计划 / 笔记 / 回顾 / 设置）；未选中图标块 22×22、圆角 6px、分区色渐变；选中「今日」整条强调色（浅色 `rgb(0,122,255)` / 深色 `rgb(10,132,255)`）、图标块转白、字形取加深橙 `rgb(217,120,0)`；底部「数据保存在本机」。
  - 窗口按钮 3 个（最小化 / 最大化 / 关闭窗口），12px 线性图标线宽 1.5；空状态图标 32px 线宽 1.5。
  - 主题：首帧 `data-theme=dark`（系统为深色）→ 用 CDP 模拟 `prefers-color-scheme: light`，`data-theme` 变 `light`、窗底 `rgb(242,242,245)`、强调 `rgb(0,122,255)`；模拟深色 → `dark`、窗底 `rgb(28,28,30)`、强调 `rgb(10,132,255)`（跟随系统、无需重启）。
  - 字体：`document.fonts.status === loaded`，Inter Variable 与 Noto Sans SC Variable 均已加载；`body` 的 `font-family` 以 `"Inter Variable"` 开头。
  - 导航：点「任务」→ 任务占位页（「这一页还没有实现 / 任务页将在 S1 落地。…」）；点回「今日」→ 空状态；`aria-current="page"` 随选中项移动。
  - 网络：16 个请求全部是 `http://tauri.localhost/…`（页面、JS、CSS、字体分片），**零外部请求**。
  - 关闭：点右上关闭按钮 → 进程退出，退出码 0。
  - 数据目录已生成 `chronote.db`（4 KB）与 `chronote.db-wal`。
- 截图核对：深色、浅色两张与原型 v0.3 外壳一致（彩色图标块、白色选中块 + 深橙字形、空状态、窗口按钮）。证据：[浅色主题](assets/S0-today-light.png)、[深色主题](assets/S0-today-dark.png)。

### 3.2 单实例与独占锁

- **真机**：第一个实例运行中再启动第二个 `chronote.exe` → 第二个实例**自行退出（退出码 0）**；第一个实例仍存活并可交互（CDP `Runtime.evaluate` 正常）。插件回调会把已有窗口 `unminimize / show / setFocus`。
- **U-08 探针（自动化，`exclusive_locking_blocks_second_connection_until_closed`）**：`Db::open` 以 `locking_mode = EXCLUSIVE` 打开文件库（WAL）。同进程第二个独立 `rusqlite::Connection` 读取被拒（`database is locked`），写入被拒；第一个连接关闭后重新 `Db::open` 成功、数据仍在。→ 结论：WAL + `locking_mode = EXCLUSIVE` **成立**，按技术方案 5.6-2 采用，无需改锁文件。

### 3.3 未验 / 本片不做

- 窄窗口（< 880px 侧栏收成 60px 图标栏）：CSS 容器查询规则已随外壳落（与原型同规则），**真机窄窗口未验**（S8 复核）。
- 设置窗口（独立窗口、外观三卡、回收站、数据管理）：未开始；侧栏「设置」入口当前是禁用态（悬停提示「设置窗口将在后续切片接入」）。
- 今日页的内联新建、完成切换、详情栏、三组的可交互操作：S1。
- 关闭前落盘（`flushOrAsk`）、恢复向导、备份 / 恢复：分别在 S3 / S7。
- 弹层（sheet / popover）、菜单、日历、笔记页、任务详情：后续切片。
- 应用图标为临时占位（系统蓝圆角方块 + 白色时钟，`scripts/gen-app-icon.mjs` 生成）；最终品牌图标待定稿。

## 4. 偏差与待确认

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 主题预设置（`theme`） | S0 固定按 `system` 生效并监听系统变化 | 设置窗口「外观」（U-03）落地时决定持久化位置（候选：`meta` 表键 `theme`，或经新命令读写）；届时同步技术方案 2.2 的 `meta` 键清单 |
| S0 空状态文案 | 「数据库里还没有任务。快速录入与今日安排将在 S1 接入。」 | 原型的「在上面记下一件事…」依赖尚不存在的快速录入行；S1 接入内联新建行时换回原型文案与「前往任务页安排」按钮 |
| 其他页占位 | 任务 / 计划 / 笔记 / 回顾显示「这一页还没有实现 + 将在 Sx 落地」 | 不展示假数据、不提供假操作；各切片接入后移除占位 |
| 只读今日行 | 库里有数据时按三组渲染只读行（完成控件 `disabled`） | 仅用于证明投影链路与核对版式；S1 换成可交互行 |
| `app_data_info` 命令 | 已注册（返回数据目录与 `schema_version`） | 契约里的数据保护类命令；设置窗口切片会用到，S0 前端未调用 |
| `cargo fmt` / clippy 对集成测试助手 | 核心集成测试文件顶部允许 `clippy::unwrap_used` / `expect_used` | `clippy.toml` 的 `allow-unwrap-in-tests` 不覆盖非 `#[test]` 的测试助手函数；仅限 `crates/chronote-core/tests/*.rs`，库代码仍由 lint 拒绝 |
| 版本解析 | `chrono` 解析到 0.4.46、`tauri` 2.12.7、`tauri-build` 2.8.1、`rusqlite` 0.32.1、`pulldown-cmark` 0.13.6、`thiserror` 2.0.21、`serde_json` 1.0.157 | 由 `Cargo.lock` 锁定（根 `Cargo.toml` 声明兼容范围） |

## 5. 下一片（S1 任务与今日）入口

- `chronote-core` 的 `views::today` / `views::tasks` 已就绪；S1 只需在 `src-tauri` 增加写命令（`task_create`、`task_update`、`task_set_status`、`task_set_date`、`task_trash` …）与「提交成功后重建快照」的写路径，并在 `ui/src/today`、`ui/src/tasks` 落交互。
- 写路径模板：`spawn_blocking` → `Db` 方法（一个 `BEGIN IMMEDIATE` 事务）→ 成功后 `db.load_workspace()` → `RwLock` 整体替换 → 返回受影响对象摘要 → 前端重取当前投影。
