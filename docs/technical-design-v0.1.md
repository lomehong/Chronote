---
title: 时简 Chronote 技术方案
status: v0.1（2026-12-19，首版评审稿；选型已由所有者确认“Tauri 2 + React 19 + TS”；界面设计已改为 macOS 风格，见 docs/ui-design-v0.3.md；S0 已落地，验收见 docs/reports/S0-foundation.md；S1 已落地，验收见 docs/reports/S1-tasks-today.md；S2 已落地，验收见 docs/reports/S2-plan.md；S3 已落地，验收见 docs/reports/S3-notes.md；S4 已落地，验收见 docs/reports/S4-links.md；S5 已落地，验收见 docs/reports/S5-review.md；S6 已落地，验收见 docs/reports/S6-trash-settings.md；S7 已落地，验收见 docs/reports/S7-backup-restore.md；S8 已落地，验收见 docs/reports/S8-polish-acceptance.md；S0～S8 全部切片已落地；S9 Agent 结合与体验增强已落地（2026-12-20，所有者批准的可选扩展，验收见 docs/reports/S9-agent-enhancements.md）；S10 在线升级已落地（2026-12-20，验收见 docs/reports/S10-online-update.md）；性能优化 P0～P6 已落地（2026-12-21，所有者批准，验收见 docs/reports/perf-optimization-2026-12-21.md））
created: 2026-12-19
parent: docs/product-design-v0.1.md
related: docs/ui-design-v0.3.md、原型/chronote-主界面.html
---

# 时简 Chronote 技术方案

> 定位：**实现级设计的评审稿**——技术选型、分层、数据模型、规则落点、查询口径、一致性与安全、测试矩阵、实施切片。
> 需求以 `docs/product-design-v0.1.md` 为准（下文的 5.x / 6.x / 7.x / 8.x / 9.x / AC-xx 均指该文档的编号）；界面视觉、布局与交互以 `docs/ui-design-v0.3.md`（macOS 风格对齐；v0.1「纸墨」已作废）为准；两者冲突时先改文档再改代码。
> 本文是方案；落地进度以 docs/reports/ 的验收记录为准（S0、S1、S2、S3、S4、S5、S6、S7、S8 已落地）。文中“由 / 将”均为设计约定；未在报告中标为通过的条目，验证状态仍为“未验”。

## 目录

- [0. 约定与基线](#0-约定与基线)
- [1. 总体结构](#1-总体结构)
- [2. 数据模型](#2-数据模型)
- [3. 领域规则落点](#3-领域规则落点)
- [4. 查询与口径](#4-查询与口径)
- [5. 保存与一致性](#5-保存与一致性)
- [6. 回收站](#6-回收站)
- [7. 备份与恢复](#7-备份与恢复)
- [8. Markdown 与安全](#8-markdown-与安全)
- [9. 前端结构](#9-前端结构)
- [10. 性能预算](#10-性能预算)
- [11. 测试设计](#11-测试设计)
- [12. 构建与工程纪律](#12-构建与工程纪律)
- [13. 实施切片](#13-实施切片)
- [14. 方案覆盖自检](#14-方案覆盖自检)
- [15. 不确定性与待定](#15-不确定性与待定)

## 0. 约定与基线

### 0.1 读法

- 本文只回答“怎么做”，不新增产品功能。凡是本文出现而产品文档没有的要求，都在 [15](#15-不确定性与待定) 列为“待确认”，不当作既定需求。
- “必须 / 不得”表示实现时的硬约束；“建议”表示可在切片内调整。

### 0.2 基线

产品文档 D-01～D-05 是“建议默认值”。本方案**按默认值采用**，评审时可逐项推翻；推翻后需同步修改对应章节。

| 决策 | 本方案采用的值 | 受影响章节 |
| --- | --- | --- |
| D-01 | 单人本地桌面应用，优先 Windows 10 / 11 x64 | 1、9、12 |
| D-02 | 不设账号，核心功能离线可用 | 8（无网络能力）、10 |
| D-03 | 笔记为 Markdown 文本编辑 + 预览 | 8 |
| D-04 | 任务只安排到日期，不安排到时刻 | 2、4 |
| D-05 | 回收站、完整备份与恢复纳入首版 | 6、7 |

### 0.3 术语

| 术语 | 含义 |
| --- | --- |
| 快照（Workspace） | 内存中的全量摘要：全部任务、全部笔记摘要（不含正文）、全部关联，含回收站内的对象 |
| 投影（View） | 由快照按口径算出的某个页面所需数据，例如“今日三组”“周视图” |
| 计划日期 | 任务的本地日历日期，不带时刻、不随时区变化（5.4） |
| 今天 | 读取时由时钟得到的本地日期；只用于计算，不写入对象 |
| 范围 | 回顾页的一段连续自然日：最近七天，或某个自然周（周一至周日） |
| 恢复前备份 | 恢复备份之前，为当前数据自动生成的完整备份（7.8） |

### 0.4 技术选型

| 项 | 选择 | 理由 |
| --- | --- | --- |
| 应用形态 | Tauri 2 桌面应用（WebView2），NSIS 安装包 | 与所有者现有桌面项目同一形态；文本编辑、键盘无障碍、窄窗口适配最成熟 |
| 后端语言 | Rust（stable，MSVC） | 所有者既定（仓库位于 `Code/Rust`） |
| 前端 | React 19 + TypeScript + Vite，npm；自建控件 | 所有者已确认；与 atoll 的目录和依赖习惯一致 |
| 存储 | SQLite（`rusqlite` 的 `bundled` 特性），单文件 + WAL | 事务保证“创建并关联”“恢复替换”不留半完成状态（7.3、7.8） |
| 时间 | `chrono`；计划日期用 `NaiveDate`，时间戳存 UTC | 符合 5.4：日期不随时区变，分组按本地时区 |
| Markdown | `pulldown-cmark`（只开 tasklist）+ `pulldown-cmark-escape`，Rust 侧渲染受限 HTML | 单一安全边界，AC-36 可单测 |
| 标识 | `uuid` v7 | 时间有序，便于排序与排查 |
| 插件 | `single-instance`、`dialog`、`opener`、`log` | 单实例、文件选择、外链交给系统浏览器、本地日志 |
| 备份文件 | 带版本号与 SHA-256 校验的 JSON | 可校验格式、版本与关联完整性（7.8） |

**评估后不采用**：

| 备选 | 不采用的原因 |
| --- | --- |
| 纯 Rust GUI（egui / iced / Slint） | 十万字符正文编辑、Markdown 预览、键盘无障碍、窄窗口布局都要自研；风险与工作量明显更高 |
| 笔记落盘为 Markdown 文件 | 关联多对多、回收站、事务一致性难以保证；与“完整备份替换”模型冲突 |
| `tauri-plugin-sql` 由前端直连 | 口径散落在前端 SQL 里；无法与领域规则共用一处权威 |
| FTS5 全文索引 | 测试集仅 5 MB 正文，`LIKE` 扫描足够；实测超标再引入（10） |
| CodeMirror 6 编辑器 | 十万字符的原生 `textarea` 预计可用；S3 实测不达标再引入 |

## 1. 总体结构

### 1.1 目录

```text
chronote/
├─ Cargo.toml                 workspace：依赖版本与 lints 只在这里声明
├─ clippy.toml                测试代码放行 unwrap / expect
├─ crates/
│  ├─ chronote-core/          领域：实体、校验、状态流转、排序、全部投影（纯逻辑）
│  ├─ chronote-storage/       SQLite 仓储、迁移、事务单元、备份与恢复
│  └─ chronote-markdown/      受限 Markdown → 安全 HTML（纯逻辑）
├─ src-tauri/                 应用壳：命令、状态、单实例、对话框、关闭前落盘
├─ ui/                        React 19 + TypeScript（Vite）
├─ scripts/structure-guards.sh
├─ AGENTS.md
├─ docs/
└─ 原型/
```

### 1.2 依赖方向

只能自上而下依赖，不得反向或跨层：

```text
ui ──IPC──▶ src-tauri ──▶ chronote-storage ──▶ chronote-core
                 │                                   ▲
                 └────▶ chronote-markdown            └─（core 不依赖任何本仓 crate）
```

### 1.3 硬约束

1. `chronote-core`、`chronote-storage`、`chronote-markdown` 不得依赖 Tauri；`unsafe_code = "forbid"`。
2. 全仓不写 `unsafe`（本产品没有 Win32 需求，不设例外目录）。
3. 非测试代码不得出现 `unwrap` / `expect`（clippy 拒绝；`clippy.toml` 只对测试放行）。
4. 前端不得直接读写数据库或文件系统；所有数据读写经 Rust 命令（[9.3](#93-命令ipc契约)）。不向前端暴露 `sql`、`fs` 插件。
5. 依赖版本只在根 `Cargo.toml` 的 `[workspace.dependencies]` 声明一次，成员 crate 只写 `workspace = true`。
6. 口径只有一处权威：所有“哪些对象进哪个列表、怎么排”的判定只在 `chronote-core` 的投影函数里实现（[4](#4-查询与口径)）。前端不做业务判定，SQL 里不重复写口径（笔记正文搜索是唯一例外，见 4.6）。

## 2. 数据模型

### 2.1 文件与位置

| 项 | 值 |
| --- | --- |
| 数据目录 | Tauri `app_local_data_dir()`，即 `%LOCALAPPDATA%\<identifier>\` |
| 数据库文件 | `chronote.db`（WAL 模式，另有 `chronote.db-wal`、`chronote.db-shm`） |
| 标识 | `com.chronote.app`（待定，见 15） |
| PRAGMA | `journal_mode=WAL`、`foreign_keys=ON`、`synchronous=FULL`、`busy_timeout=5000` |

设置页“当前数据位置”显示数据目录的完整路径。

### 2.2 表结构

```sql
CREATE TABLE tasks (
  id           TEXT PRIMARY KEY,              -- UUID v7
  title        TEXT NOT NULL,
  description  TEXT NOT NULL DEFAULT '',
  status       TEXT NOT NULL CHECK (status IN ('todo', 'done')),
  planned_date TEXT,                          -- 'YYYY-MM-DD'，本地日历日期，可空
  completed_at TEXT,                          -- RFC 3339 UTC，可空
  created_at   TEXT NOT NULL,                 -- RFC 3339 UTC
  updated_at   TEXT NOT NULL,                 -- RFC 3339 UTC
  deleted_at   TEXT,                          -- 非空 = 已移入回收站
  CHECK ((status = 'done') = (completed_at IS NOT NULL)),
  CHECK (planned_date IS NULL OR length(planned_date) = 10)
);

CREATE TABLE notes (
  id         TEXT PRIMARY KEY,                -- UUID v7
  title      TEXT NOT NULL DEFAULT '',        -- 空 = 展示为“未命名笔记”
  body       TEXT NOT NULL DEFAULT '',        -- Markdown 原文
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE task_note_links (
  task_id    TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  note_id    TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (task_id, note_id)              -- 同一关系只有一条（5.3-4）
);

CREATE TABLE meta (                             -- 应用状态，不进备份
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE INDEX tasks_planned   ON tasks(planned_date) WHERE deleted_at IS NULL;
CREATE INDEX tasks_status    ON tasks(status, completed_at) WHERE deleted_at IS NULL;
CREATE INDEX tasks_trash     ON tasks(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX notes_updated   ON notes(updated_at) WHERE deleted_at IS NULL;
CREATE INDEX notes_trash     ON notes(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX links_by_task   ON task_note_links(task_id);
CREATE INDEX links_by_note   ON task_note_links(note_id);
```

`meta` 现定键：`schema_version`、`last_backup_at`（最近一次备份成功时间）、`last_restore_at`。

### 2.3 字段对照

| 产品文档字段（5.1 / 5.2） | 列 | 落实方式 |
| --- | --- | --- |
| 任务标题 | `tasks.title` | 保存时去首尾空白；之后为 1～200 个 Unicode 标量 |
| 任务描述 | `tasks.description` | 可空；最多 2,000 个标量；原样保存 |
| 任务状态 | `tasks.status` + `completed_at` | 仅 `todo` / `done`；CHECK 保证“已完成当且仅当有完成时间” |
| 计划日期 | `tasks.planned_date` | 可空；一个任务最多一个 |
| 完成时间 | `tasks.completed_at` | 完成时写入；重新打开清空 |
| 创建／更新时间 | `created_at` / `updated_at` | 只由应用写入，不提供修改入口 |
| 关联笔记 | `task_note_links` | 多对多；主键去重 |
| 回收站状态 | `deleted_at` | 非空即已移出工作区 |
| 笔记标题 | `notes.title` | 可空；保存时去首尾空白；最多 200 个标量 |
| 笔记正文 | `notes.body` | Markdown 原文；最多 100,000 个标量 |
| 关联任务 | `task_note_links` | 同一张表，另一方向 |

### 2.4 不变量

实现与测试都必须维持：

1. `status = 'done'` 当且仅当 `completed_at` 非空。
2. 同一对 `(task_id, note_id)` 至多一条关系。
3. 关联的两端一定存在（外键 + 导入校验）。
4. 回收站只改变 `deleted_at`，不删除行、不删除关系。
5. 对象存在期间 `id` 不变；改期、完成、移入回收站都作用于同一个 `id`。
6. 时间戳一律 UTC 的 RFC 3339 文本（毫秒精度，`Z` 结尾），同一格式下字典序即时间序。

### 2.5 “更新时间”的口径

对应产品文档 8.2“对象创建或实际修改成功”时记录：

| 操作 | 是否更新 `updated_at` |
| --- | --- |
| 新建任务 / 笔记 | 是（等于 `created_at`） |
| 改任务标题、描述 | 是 |
| 完成、重新打开 | 是 |
| 改期、取消安排 | 是 |
| 保存笔记且标题或正文确有变化 | 是 |
| 保存笔记但内容未变（自动保存空转） | 否，且不产生写事务 |
| 新增、解除关联 | 否（关系不是对象内容；笔记列表按更新时间排序，不应因被关联而跳动） |
| 移入回收站、恢复 | 否（回收站按 `deleted_at` 排序展示） |
| 打开、搜索、筛选、预览 | 否 |

## 3. 领域规则落点

`chronote-core` 的模块与职责。除特别说明，规则在 core 里是纯函数，配单元测试。

| 模块 | 职责 | 对应产品规则 |
| --- | --- | --- |
| `limits` | 标题 200、描述 2,000、笔记标题 200、正文 100,000（均按 Unicode 标量计） | 5.1、5.2 |
| `task` | `Task`、`TaskStatus`；`complete(now)`、`reopen()`、`schedule(date)`、`edit(title, description)` | 5.1 规则 3～5、7.5 |
| `note` | `Note`；`display_title()`（空则“未命名笔记”）；`edit(title, body)` | 5.2 |
| `link` | 关联集合的增删与去重；可见关系与隐藏关系的判定 | 5.3、7.7-3 |
| `trash` | 移入、恢复、永久删除对对象与关系的影响 | 7.7 |
| `clock` | `Clock` trait（`now_utc()`、`today_local()`）；`SystemClock` 与测试用 `FixedClock` | 5.4 |
| `sort` | 全部默认排序（[4.7](#47-排序)） | 5.4 |
| `views::today` / `views::tasks` / `views::plan` / `views::review` / `views::trash` | 五个页面的投影（[4](#4-查询与口径)） | 6.2～6.7 |
| `search` | 查询归一化（去首尾空白）与 ASCII 大小写不敏感匹配 | 6.3、6.5 |

### 3.1 逐条落点

| 产品规则 | 落点 | 关键判定 |
| --- | --- | --- |
| 5.1-1 创建只要求标题；空或超长阻止提交并保留输入 | `task::validate_title` + 前端表单 | 返回字段级错误（哪个字段、什么要求），不创建对象 |
| 5.1-2 无计划日期不等于逾期 | `views::tasks`（未安排）、`views::today` | 无日期任务不进今日三组 |
| 5.1-3 改期修改同一任务 | `task::schedule` + `storage` | 单条 `UPDATE`，不复制 |
| 5.1-4 完成保留计划日期 | `task::complete` | 只写 `status`、`completed_at` |
| 5.1-5 重新打开恢复为未完成，日期不变 | `task::reopen` → `views::today` | `completed_at` 置空；日期早于今天则进“待续任务” |
| 5.1-6 提交成功后才同步到其他页面 | 快照只在事务提交后刷新（5.1） | 失败时快照不变 |
| 5.1-7 没有“截止时间”概念 | 全文无该字段 | “待续任务”只是计划日在过去 |
| 5.3-1 多对多，无所有权 | `task_note_links` | — |
| 5.3-2 解除关联不删对象、改正文 | `storage::unlink` | 只删关系行 |
| 5.3-3 “新建并关联”要么都成要么都不成 | `storage::create_note_linked`、`create_task_linked` | 单事务（5.2） |
| 5.3-4 同一关系不可重复 | 主键 + `storage::link` 幂等 | 重复请求返回“已关联”，不报错 |
| 5.3-5 任务完成不锁定笔记 | 无任何限制逻辑 | — |
| 5.3-6 不识别正文里的隐式关联 | 正文只是文本 | — |
| 5.4 日期与排序 | `clock`、`sort` | 见 4 |
| 5.2 编辑能力限定、勾选列表不是任务 | `chronote-markdown` | 白名单渲染（8）；正文不产生任务 |

## 4. 查询与口径

### 4.1 快照与投影

- **快照**在启动时和每次写事务提交后重建：三条 `SELECT`（任务全列、笔记摘要、关联），不含笔记正文。测试集规模下约 11,000 行，重建预算 20 ms（10）。
- **投影**是对快照的纯函数，输入为“快照 + 参数 + 今天”。每次页面请求现算，不缓存——“今天”随时钟变化。
- 前端不缓存业务列表；每个页面渲染自己最近一次请求到的投影。

### 4.2 今日（P-01）

设 `T` = 今天的本地日期。三组互斥，均排除回收站对象：

| 分组 | 条件 |
| --- | --- |
| 今日待办 | `status = todo` 且 `planned_date = T` |
| 待续任务 | `status = todo` 且 `planned_date < T` |
| 今日已完成 | `status = done` 且 `completed_at` 的本地日期 = T |

无计划日期的任务不进今日页。完成于之前日期的任务不进今日已完成，即使计划日期是今天（6.2）。

### 4.3 任务页（P-02）

范围：未在回收站的全部任务。三个条件取交集：

| 条件 | 取值 | 判定 |
| --- | --- | --- |
| 状态 | `todo`（默认）/ `all` / `done` | 按 `status` |
| 未安排 | 开 / 关 | 开：`planned_date` 为空 |
| 搜索 | 关键字 | 去首尾空白；为空则不过滤；否则**标题或描述**包含该串，ASCII 字母不区分大小写（2026-12-25 起扩到描述，所有者批准的有意差异，见 §26.5；此前只匹配标题） |

任务行需要：标题、状态、计划日期、**可见关联笔记数量**（不含回收站内的笔记）。描述不进列表。

### 4.4 计划页（P-03）

| 视图 | 参数 | 范围 | 分组 |
| --- | --- | --- | --- |
| 日 | 日期 `D` | `planned_date = D`，未在回收站 | 未完成 / 已完成 |
| 周 | 该周内任一日期 | `planned_date` 落在 `D` 所在自然周（周一至周日） | 先按日期（周一→周日），再分未完成 / 已完成 |

周起始日 = `D` 减去“自周一起的天数”。任务保持原计划日期，即使已在别的日期完成（6.4）。

### 4.5 回顾（P-05）

范围是一段连续自然日 `[起, 止]`：最近七天 = `T-6 … T`；自然周 = 所选日期所在周。三个列表与三个摘要数字由同一函数产出，保证数字等于列表长度：

| 列表 | 条件 | 排除 |
| --- | --- | --- |
| 完成任务 | `status = done` 且 `completed_at` 的本地日期在范围内 | 回收站任务；已重新打开的任务（`completed_at` 为空自然排除） |
| 新建笔记 | `created_at` 的本地日期在范围内 | 回收站笔记 |
| 待继续计划 | `status = todo` 且 `planned_date` 在范围内 | 无日期任务；回收站任务 |

页面标注“按当前记录统计”（8.1）。不计算完成率。

### 4.6 笔记搜索（P-04）

唯一的 SQL 口径例外：正文不入快照，搜索必须落在数据库。

- 查询去首尾空白；为空返回空结果（不过滤由前端处理为“未搜索”）。
- SQLite `LIKE` 对 ASCII 字母不区分大小写，与 6.5“不区分拉丁字母大小写”一致；`%`、`_`、`\` 作字面量转义。
- 匹配标题或正文；只返回未在回收站的笔记摘要，附正文片段。
- 只读：不写任何行，因此不改动 `updated_at`（AC-16）。
- 口径由 `storage` 的集成测试守住（11）。

### 4.7 排序

| 场景 | 顺序 |
| --- | --- |
| 未完成任务 | 计划日期升序，无日期置后；同一天按创建时间升序 |
| 已完成任务 | 完成时间倒序 |
| 今日待办、待续任务 | 计划日期升序，再创建时间升序 |
| 今日已完成 | 完成时间倒序 |
| 回顾·完成任务 | 先按完成日期分组（倒序），组内完成时间倒序 |
| 回顾·新建笔记 | 创建时间倒序 |
| 回顾·待继续计划 | 计划日期升序 |
| 笔记列表与搜索结果 | 更新时间倒序 |
| 回收站 | 删除时间倒序 |

并列时以 `id` 作稳定兜底。筛选与搜索不改变排序规则（5.4）。

### 4.8 隐藏关联

对象在回收站时关系保留但隐藏（7.7-3）：

- 任务详情的关联区：只列未在回收站的笔记；另有“N 篇关联笔记在回收站”提示与“前往回收站”入口，不给跳转按钮。
- 笔记关联区同理。
- 一端恢复、另一端仍在回收站：关系继续隐藏；两端都恢复后重新显示（AC-29）。
- 统计（回顾三个数字）不含回收站对象。

## 5. 保存与一致性

### 5.1 写路径

```text
前端调用命令
  → tauri async_runtime::spawn_blocking
  → Db（Mutex<Connection>）：BEGIN IMMEDIATE … COMMIT
  → 提交成功：重建快照（RwLock 写锁替换）
  → 返回结果；失败：返回 Err，快照不动
```

- 任何时刻只有一个写事务（互斥锁 + `BEGIN IMMEDIATE`）。
- 页面看到的数据永远来自“最后一次成功提交”的快照，所以 5.1-6、7.1“不显示虚假的成功”由结构保证，不靠前端自觉。
- 写命令返回受影响对象的最新摘要；前端据此重新请求当前视图的投影。

### 5.2 事务边界

每个原子操作一个事务，不多不少：

| 原子操作 | 事务内的写 |
| --- | --- |
| 新建任务 / 新建笔记 | 一行 `INSERT` |
| 改任务标题与描述 | 一行 `UPDATE` |
| 完成 / 重新打开 | 一行 `UPDATE` |
| 改期 / 取消安排 | 一行 `UPDATE` |
| 保存笔记 | 一行 `UPDATE`（标题与正文同时写入；内容未变则不开启事务） |
| 新建笔记并关联来源任务（7.2） | `INSERT notes` + `INSERT links` |
| 新建任务并关联来源笔记（7.3） | `INSERT tasks` + `INSERT links` |
| 关联 / 解除关联 | 一行 `INSERT` / `DELETE` |
| 移入回收站 / 恢复 | 一行 `UPDATE deleted_at` |
| 永久删除 | 一行 `DELETE`，关系由外键级联 |
| 从备份恢复（7.8） | 清空三表 + 全量 `INSERT` |

### 5.3 自动保存状态机（笔记）

对应 7.6 的状态表：

| 状态 | 含义 | 进入条件 |
| --- | --- | --- |
| `saved` 已保存 | 无待保存内容 | 打开笔记；保存成功且期间没有新输入 |
| `dirty` 未保存 | 有修改 | 文本变化 |
| `saving` 保存中 | 正在写入 | 停止输入满 1 秒；或触发立即保存 |
| `failed` 保存失败 | 最近一次写入失败 | 写入返回错误；内容保留在编辑器 |

规则：

1. 防抖：最后一次输入后 1 秒发起保存；输入期间不发起。
2. 版本号：每次文本变化递增。保存携带发起时的版本号；成功返回时若版本号已是最新 → `saved`，否则仍是 `dirty` 并重新计时。不会出现“旧内容写完就显示已保存、而新内容还没写”。
3. 保存成功前不得显示“已保存”。
4. `failed` 后用户继续输入 → 回到 `dirty` 并重新计时（相当于自动重试）；也可点“重试”立即保存。
5. 保存不中断输入：保存期间编辑器保持可用。

### 5.4 离开保护

统一的 `flushOrAsk()`，在以下时机调用：切换笔记、离开笔记页、切换到预览不触发（预览不离开编辑状态）、关闭窗口、开始备份、开始恢复。

| 结果 | 条件 |
| --- | --- |
| 可离开 | `saved`，或立即保存成功 |
| 弹出三选 | 立即保存失败：**重试**、**取消离开**、**放弃未保存修改**（放弃需再次确认） |

- 关闭窗口：拦截 `CloseRequested`，先走 `flushOrAsk()`；确认可离开后再真正关闭。
- 强制结束进程时，最后一次尚未保存的输入不保证保留；界面状态如实反映这一点（7.6），不做额外承诺。
- 任务详情的未提交修改只存在于前端编辑缓冲：关闭、切换对象、退出时提供“保存 / 放弃 / 取消”（AC-06）。

### 5.5 防重复提交

- 前端：每个提交入口有一个同步置位的“进行中”标志（在第一次 `await` 之前置位），进行中禁用对应按钮并忽略重复触发。
- 后端：关联由主键保证幂等；其余创建类命令不做去重表——前端的同步标志已覆盖“连点 / 双击 / 重复回车”，去重表带来的状态不值得引入。若真机测试发现漏网，再在 S8 加 `client_request_id` 去重（15）。

### 5.6 单实例

对应 10“并发边界”：

1. `tauri-plugin-single-instance`：第二个实例启动时把已有窗口带到前台，然后退出。
2. 兜底：数据库连接以 `locking_mode = EXCLUSIVE` 打开，另一进程打不开数据集时提示“数据正被另一个实例使用”并退出，不静默覆盖。此行为在 S0 用探针验证；不成立则改为数据目录下的锁文件（15）。

## 6. 回收站

| 操作 | 实现 | 对关系的影响 |
| --- | --- | --- |
| 移入回收站 | `deleted_at = now` | 不动 |
| 恢复 | `deleted_at = NULL` | 不动；可见性按两端状态重新判定（4.8） |
| 永久删除 | `DELETE` 该行 | 该对象的关系全部删除（级联）；另一端对象不动 |

- 回收站不自动清空、不按时间过期（7.7）。
- 设置页回收站视图切换“任务 / 笔记”，显示标题、类型、删除时间；单项恢复、单项永久删除（二次确认，说明不可恢复、只删所选对象及其关联）；不提供一键清空（6.7）。
- 确认“移入回收站”的对话框说明：对象会从工作区隐藏，关联内容不会被删除。

## 7. 备份与恢复

### 7.1 备份文件

JSON（UTF-8，无 BOM），默认文件名 `chronote-backup-YYYYMMDD-HHMMSS.json`。

```json
{
  "format": "chronote-backup",
  "version": 1,
  "app": { "name": "chronote", "version": "0.1.0" },
  "created_at": "2026-12-19T07:30:00.000Z",
  "counts": { "tasks": 12, "notes": 4, "links": 5, "trashed_tasks": 2, "trashed_notes": 0 },
  "data": {
    "tasks": [ { "id": "…", "title": "…", "description": "…", "status": "todo",
                 "planned_date": "2026-12-19", "completed_at": null,
                 "created_at": "…", "updated_at": "…", "deleted_at": null } ],
    "notes": [ { "id": "…", "title": "…", "body": "…",
                 "created_at": "…", "updated_at": "…", "deleted_at": null } ],
    "links": [ { "task_id": "…", "note_id": "…", "created_at": "…" } ]
  },
  "checksum": { "algorithm": "sha256", "value": "<data 规范化序列化后的 SHA-256>" }
}
```

- 包含全部任务、笔记、关联、时间信息与回收站数据；不含窗口位置、搜索条件、`meta`（7.8-3）。
- **S12 起**：备份格式版本升为 `2`，`counts` 增加 `note_revisions`，`data` 可包含 `note_revisions`（无历史版本时省略该字段）；仍可读取版本 `1` 旧备份，规则见 §19.2。
- 规范化：记录按 `id` 排序、字段顺序固定；读取时把解析出的 `data` 重新规范化再算校验和并比对。

### 7.2 备份流程

1. 先走 `flushOrAsk()`，完成待保存编辑；用户取消则中止备份。
2. 在事务内读取三表的一致快照。
3. 序列化，写入目标目录下的临时文件，`flush` + 同步到磁盘，计算校验和并补入文件头，再改名为目标文件名。
4. 任一步失败：删除临时文件，返回失败与原因；**不更新** `last_backup_at`，目标位置不留“看起来有效”的文件。
5. 成功：显示位置与完成时间，写入 `last_backup_at`。

备份期间显示“进行中”；文件选择对话框关闭前不做任何写入。

### 7.3 备份检查（恢复前）

选定文件后先检查，任一项不通过即拒绝，当前数据不变：

| 步骤 | 检查 | 失败含义 |
| --- | --- | --- |
| 1 | 文件可读、不超过 256 MB、是合法 JSON | 文件无效 |
| 2 | `format` 为 `chronote-backup` | 文件无效 |
| 3 | `version` 为 `1` 或 `2`（S12 起；v1 不得携带 `note_revisions`） | 版本不支持 |
| 4 | 校验和一致 | 文件损坏 |
| 5 | 字段齐全、类型正确、状态与完成时间一致、日期与时间格式正确、长度不超限（2.3） | 文件无效 |
| 6 | `id` 不重复；每条关系两端都存在；同一对关系不重复 | 关联不完整 |

通过后向确认对话框提供：任务数、笔记数、其中回收站对象数。

### 7.4 恢复流程

1. 走 `flushOrAsk()`；失败或取消则不恢复。
2. 备份检查（7.3），展示数量与“将替换当前数据，不进行合并”。
3. 用户确认后，先为**当前**数据生成恢复前备份，默认保存在所选备份文件同目录，文件名 `chronote-before-restore-YYYYMMDD-HHMMSS.json`，并显示保存位置。**这一步失败则停止恢复。**
4. 单事务：清空三表，写入备份中的全部记录，提交。
5. 提交成功后重建快照、写入 `last_restore_at`，通知前端；前端重新取快照并进入今日页。
6. 第 4 步失败：事务回滚，当前数据完整可用。

事务保证不会留下部分覆盖：进程在第 4 步中途被结束，下次打开数据库时由 WAL 回滚到恢复前的状态。

### 7.5 数据无法打开

对应 9.2“数据无法正常打开”：启动时打开数据库并执行 `PRAGMA quick_check`。

| 情况 | 处理 |
| --- | --- |
| 数据目录为空 | 首次启动，建库 |
| 打开或检查失败 | **不删除、不改写任何现有文件**。把 `chronote.db*` 改名为 `chronote.db.corrupt-<时间戳>*` 保留在原处，新建空库，然后进入恢复向导 |
| 恢复向导 | 两个选项：“从备份恢复”（7.4，跳过恢复前备份，因为当前是空库）、“退出” |

不把“打不开”当作“首次启动”。

## 8. Markdown 与安全

### 8.1 渲染白名单

对应 5.2 的编辑能力限定。`chronote-markdown::render(markdown) -> String` 只输出下表元素，其余语法按“降级”列处理：

| 语法 | 输出 | 说明 |
| --- | --- | --- |
| 段落 | `<p>` | |
| 一至三级标题 | `<h1>`～`<h3>` | 四至六级降为 `<h3>` |
| 有序 / 无序列表 | `<ol>` / `<ul>` + `<li>` | 支持嵌套 |
| 勾选列表 | `<li>` 内含禁用的 `<input type="checkbox">` | 只展示，不可勾选；不是应用任务 |
| 引用 | `<blockquote>` | |
| 围栏与缩进代码块 | `<pre><code>` | 内容转义 |
| 行内代码 | `<code>` | 内容转义 |
| 加粗、斜体 | `<strong>`、`<em>` | |
| 链接 | `<a href>` | 仅 `http:` / `https:`；其他协议降为纯文字 |
| 硬换行 | `<br>` | |
| 表格 | `<table>` + `<thead>` / `<tbody>` + `<tr>` + `<th scope="col">` / `<td>` | 2026-12-25 起渲染（所有者批准，见 §26.4）；对齐用类名 `md-a-left` / `md-a-center` / `md-a-right`，不写内联样式；单元格内沿用同一套行内规则 |

| 不在白名单 | 处理 |
| --- | --- |
| 图片 | 不输出 `<img>`，只输出替代文字 |
| 原始 HTML | 整体丢弃，不输出、不转义显示 |
| 脚注、删除线、标题属性等扩展 | 不开启对应解析选项（表格自 2026-12-25 起开启，见上表） |
| HTML 实体 | 按字面文字输出（经转义） |

所有文字输出前经 `pulldown-cmark-escape` 转义；`href` 另经 URL 转义。

### 8.2 预览区

- 渲染结果经 `innerHTML` 放入预览容器。内容里不含脚本与事件属性；即使有，下一节的 CSP 也会拦下。
- 预览中的链接：拦截点击，校验协议后交给系统浏览器打开（`opener` 插件）。只在用户点击时发生，不自动访问任何外部内容。
- 预览不提供编辑与勾选交互；修改正文回到编辑模式（6.5）。

### 8.3 内容安全策略

```text
default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';
img-src 'self' data:; font-src 'self' data:; connect-src ipc: http://ipc.localhost;
object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'
```

开发模式下 `connect-src` 追加本地 Vite 的 `ws://localhost:<端口>`。没有任何远程来源：页面不会自动加载外部资源（AC-36）。

### 8.4 能力最小化

- 主窗口的 capability 只列所需权限：核心窗口操作、`dialog` 的打开与保存、`opener` 的打开 URL（限定 `http` / `https`）、日志。
- 不使用 `deny-` 表达“不允许”（Tauri 的 deny 不按窗口生效）。
- 应用不依赖任何网络插件，不发起出站请求。

### 8.5 导入安全

- 备份文件只被解析为数据；字段长度上限在检查阶段执行（7.3），异常大的文件被拒绝。
- 恢复只写数据行，不能改变应用配置、权限或执行内容（10“安全”）。

## 9. 前端结构

### 9.1 目录

```text
ui/src/
├─ main.tsx
├─ app/          应用外壳：导航、页面状态、来源返回、关闭前落盘、全局键盘
├─ shared/       IPC 封装与错误映射、契约类型、日期格式化、对话框、虚拟列表
├─ today/  tasks/  plan/  notes/  review/  settings/
└─ styles/       tokens.css（令牌）、base.css、controls.css、markdown.css
```

### 9.2 页面状态

- 不引入路由库与状态库。应用级状态只有：当前页面、页面参数（选中的笔记、计划页日期与日/周、回顾范围、任务页筛选）、任务详情的打开对象与来源。
- 这些是“临时状态”，不进备份；不持久化到磁盘。
- 页面数据来自最近的投影请求；写命令成功后重新请求当前可见视图。

### 9.3 命令（IPC）契约

| 类别 | 命令 | 说明 |
| --- | --- | --- |
| 启动 | `workspace_snapshot` | 全量摘要；启动与恢复后调用一次 |
| 投影 | `view_today`、`view_tasks`、`view_plan_day`、`view_plan_week`、`view_review`、`view_trash` | 参数为筛选 / 日期 / 范围；返回可直接渲染的行 |
| 笔记 | `note_get`、`note_search` | 正文按需加载；搜索走数据库 |
| 任务写 | `task_create`、`task_update`、`task_set_status`、`task_set_date`、`task_trash`、`task_restore`、`task_purge` | — |
| 笔记写 | `note_create`、`note_update`、`note_trash`、`note_restore`、`note_purge` | `note_create` 可带 `link_task_id` |
| 关联写 | `link_add`、`link_remove`、`task_create_linked` | 后者对应“从笔记新建任务” |
| 数据保护 | `backup_create`、`backup_inspect`、`backup_restore`（`app_data_info` 自 2026-12-24 起移除：S0 注册后前端从未调用，设置窗口一直用 `settings_get` 取数据目录与库结构版本；见 §25.5） | 文件对话框由前端经 `dialog` 插件打开，路径传给后端 |
| 生命周期 | `app_close_confirmed` | 关闭前落盘完成后放行关闭 |
| 效率入口（2026-12-25） | `capture_settings_get`、`capture_settings_set`、`capture_open`、`capture_hide`、`capture_ready`、`note_export_markdown`、`notes_export_all` | §26.7；`task_create` 自此在不是主窗口调用时广播 `workspace-changed` |

- 类型由 `chronote-core` 的 serde 类型定义，`ui/src/shared/contract.ts` 手工镜像；一致性由契约测试守住：Rust 测试输出样例到 `fixtures/`，前端测试比对（11）。
- 错误统一为带代码的结构：`validation`（含字段与要求）、`not_found`、`conflict`（如已关联）、`storage`、`invalid_backup`、`unsupported_version`。前端据此显示文案，不解析错误字符串。
- 命令是细粒度的（`task_set_date` 而非通用 `task_patch`），让每个事务边界在类型上可见（5.2）。

### 9.4 来源返回

对应 6.2、6.5“保留来源上下文”：

- 从任务进入笔记、从笔记打开任务详情时，导航状态带 `origin`（来源类型与 `id`、来源页面的滚动位置）。
- 进入笔记页时若存在会隐藏目标的筛选，暂时清除并记下“被清除的条件”；返回来源时恢复这些条件。
- 关闭任务详情后回到原列表与原滚动位置。

### 9.5 任务详情的两种形态

- 宽布局：内容区右侧的侧栏（同一 `TaskDetail` 组件）。
- 窄布局（应用壳宽度 < 880 px）：同一组件渲染为覆盖内容区的独立层，顶部有“返回”。断点用容器查询，不按窗口宽度硬编码；调整窗口大小时状态不丢。

### 9.6 列表性能

任务页“全部”可能一次出现一万行。列表组件按行高做窗口化渲染（自研，约百行，不引入依赖），只挂载可视区附近的行。

## 10. 性能预算

测试集（10）：10,000 个任务、1,000 篇平均 5,000 字符的笔记。以下为本机预算，验收机器待定（15）。

| 环节 | 预算 | 依据 |
| --- | --- | --- |
| 启动到首帧 | ≤ 1 s | 打开库、`quick_check`、装载快照 |
| 快照重建（每次写之后） | ≤ 20 ms | 约 11,000 行摘要 |
| 页面切换到可交互 | p95 ≤ 1 s | 投影 ≤ 10 ms + 渲染 ≤ 100 ms + 余量 |
| 任务搜索（内存） | ≤ 5 ms | 一万条标题的子串匹配 |
| 笔记搜索（数据库） | p95 ≤ 100 ms | `LIKE` 扫描约 5 MB 正文 |
| 单次写事务 | ≤ 30 ms | 含 `synchronous=FULL` 的落盘 |
| 打开一篇 100,000 字符的笔记 | ≤ 200 ms | 单行读取 + 首次渲染 |
| 备份 / 恢复 | 显示进行中；无硬指标 | 文件选择等待不计入响应指标 |

测量方法（AC-38）：用种子命令生成测试集；在真实应用里通过 WebView2 调试端口注入打点，页面切换与搜索各采样不少于 30 次，报告 p95，写入 `docs/reports/`。预算不达标时的后备手段按顺序：笔记搜索 → FTS5；正文编辑 → CodeMirror 6；快照 → 增量更新而非整体重建。

## 11. 测试设计

### 11.1 层次

| 层 | 位置 | 工具 | 特点 |
| --- | --- | --- | --- |
| 领域单元 | `chronote-core` | `cargo test` | 纯函数 + `FixedClock`；口径类规则的主战场 |
| 存储集成 | `chronote-storage` | `cargo test`，每例一个临时数据库文件 | 事务边界、回滚、备份与恢复 |
| Markdown 单元 | `chronote-markdown` | `cargo test` | 输入 → 期望 HTML 的对照表 |
| 前端单元 | `ui/tests/unit` | `node --test` | 契约比对、日期格式化、纯函数 |
| 真机端到端 | 真实应用 | WebView2 调试端口 + CDP | 启动、页面、键盘、关闭前落盘 |
| 真机手工 | 真实应用 | 按检查单走查 | 仅键盘、窄窗口、断网 |

“自动化通过”不等于“真机可用”；每个切片的真机核对项单独列出，未验的写“未验”。

### 11.2 验收映射

| AC | 层 | 判据要点 |
| --- | --- | --- |
| AC-01 | 真机端到端 | 空数据目录启动，进入今日页空状态，无登录与联网提示 |
| AC-02 | 领域单元 + 真机 | 快速录入创建一个 `todo`、计划日期为今天 |
| AC-03 | 领域单元 + 真机 | 无日期任务进“未安排”，不进今日与日 / 周投影 |
| AC-04 | 领域单元 + 前端单元 | 空、仅空白、超长标题被拒；输入保留；错误定位到字段 |
| AC-05 | 领域单元 | 状态、未安排、搜索取交集；清空条件后列表与数据不变 |
| AC-06 | 前端 + 真机 | 详情有未提交修改时关闭出现三选，不静默丢失 |
| AC-07 | 领域单元 + 存储集成 | 改期后只出现在目标日期，原日期无副本，`id` 不变 |
| AC-08 | 领域单元 | 计划日期早于今天的未完成任务进“待续任务”，日期字段不变 |
| AC-09 | 真机 | 周视图里从非本周的日期入口新建，默认日期为该日期 |
| AC-10 | 存储集成 + 真机 | “安排已有任务”是更新既有 `id`，任务总数不变 |
| AC-11 | 领域单元 | 今天完成 → 进今日已完成；日 / 周投影仍按原计划日期展示 |
| AC-12 | 领域单元 | 重新打开后 `completed_at` 为空，进“待续任务” |
| AC-13 | 真机 | 新建笔记可编辑，空标题显示“未命名笔记”，保存状态真实 |
| AC-14 | Markdown 单元 + 真机 | 白名单语法按约定输出；切换预览正文不变；勾选列表不生成任务 |
| AC-15 | 真机（故障注入） | 保存失败时离开被阻止，出现重试 / 取消 / 放弃 |
| AC-16 | 存储集成 | 标题匹配与正文匹配的笔记都返回；搜索前后 `updated_at` 不变 |
| AC-17 | 领域单元 + 前端 | 超过 100,000 标量被拒并提示；已保存正文不被截断；不显示已保存 |
| AC-18 | 存储集成 + 真机 | 从任务新建笔记：一个事务，双向可见，并进入该笔记 |
| AC-19 | 存储集成 + 真机 | 从笔记新建任务：无日期，双向可见，原正文不变 |
| AC-20 | 存储集成 + 真机 | 重复关联返回“已关联”，关系仍只有一条 |
| AC-21 | 存储集成 + 真机 | 解除后两侧都不显示，两个对象都还在 |
| AC-22 | 存储集成（故障注入） | 创建或关联任一步失败 → 整体回滚，无新对象、无单向关联 |
| AC-23 | 真机 | 已完成任务的关联笔记可保存；任务状态与关系不变 |
| AC-24 | 领域单元 | 范围内三类对象与三个数字严格按 4.5 |
| AC-25 | 领域单元 + 前端 | 重新打开后不再计入；页面有“按当前记录统计”说明 |
| AC-26 | 领域单元 | 范围外创建的笔记在范围内修改，不计入新建 |
| AC-27 | 领域单元 + 真机 | 改期到范围外后移出“待继续计划”，无副本、无总结 |
| AC-28 | 领域单元 + 真机 | 一端进回收站：从工作区与统计隐藏；另一端不删；出现隐藏关联提示 |
| AC-29 | 领域单元 | 单方恢复时关系仍隐藏；双方恢复后重新显示 |
| AC-30 | 存储集成 | 永久删除只删所选对象及其关系，另一端对象保留 |
| AC-31 | 存储集成 + 真机 | 备份 → 修改 → 恢复：数据与备份时一致；恢复前备份存在且本身可恢复 |
| AC-32 | 存储集成 | 无效文件与不支持版本都被拒绝，当前数据逐表不变 |
| AC-33 | 存储集成（故障注入） | 恢复前备份失败 → 停止恢复，当前数据完整 |
| AC-34 | 存储集成（故障注入） | 备份失败：`last_backup_at` 不变，目标位置无有效文件残留 |
| AC-35 | 真机手工 | 断网后重启，核心闭环全部可用 |
| AC-36 | Markdown 单元 + 真机 | 脚本、`javascript:`、`data:`、原始 HTML、外链均不执行、不自动访问 |
| AC-37 | 真机手工 | 按键盘路径表（ui-design 9.3）逐项走查 |
| AC-38 | 真机实测 | 按第 10 节方法采样，报告 p95 |

### 11.3 故障注入

`storage` 的写入口接受一个测试专用的“故障点”钩子（仅在 `cfg(test)` 与测试特性下编译），可在指定步骤返回错误，用于 AC-22、AC-33、AC-34；前端层面的 AC-15 通过调试命令让 `note_update` 返回 `storage` 错误。

## 12. 构建与工程纪律

### 12.1 命令

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --jobs 2 -- -D warnings
cargo test --workspace --jobs 2
bash scripts/structure-guards.sh
npm --prefix ui ci
npm --prefix ui run check      # tsc --noEmit + eslint + node --test
npm --prefix ui run build
```

### 12.2 资源红线

开发机曾因 cargo 高并发导致整机冻结。所有会编译的 cargo 命令显式加 `--jobs 2`；不并行跑两个 cargo 命令；不在跑 cargo 的同时跑大型前端构建；不随手 `cargo clean`。

### 12.3 Lints

与 atoll 一致：`[workspace.lints.rust] unsafe_code = "forbid"`；`[workspace.lints.clippy]` 拒绝 `undocumented_unsafe_blocks`、`unwrap_used`、`expect_used`；`clippy.toml` 设 `allow-unwrap-in-tests` 与 `allow-expect-in-tests`。

### 12.4 结构守卫

`scripts/structure-guards.sh` 在每次报“完成”前运行：

1. 全仓 `.rs` 不出现 `unsafe`（注释除外）。
2. `chronote-core`、`chronote-storage`、`chronote-markdown` 的依赖树里没有 `tauri`。
3. `ui/src` 不出现 `fetch(`、`XMLHttpRequest`、`http://` / `https://` 字面量（允许名单：无）。
4. capability 文件不含 `:deny-`，权限逐项列出。
5. 依赖版本只在根 `Cargo.toml` 声明一次。

### 12.5 仓库约定

- 文档与注释以中文为主。
- 改功能时同步本文与 `ui-design`；验收记录追加到 `docs/reports/`，不改写历史结论。
- 提交用简短的 conventional 风格；未经所有者要求不推送、不发版。
- AGENTS.md 在 S0 建立：项目速览、常用命令、红线、架构与依赖规则、不要做。

## 13. 实施切片

按序落地；每片结束跑全量检查，并在 `docs/reports/` 追加该片的验收记录。

| 切片 | 范围 | 退出条件（自动化） | 退出条件（真机） | 对应验收 |
| --- | --- | --- | --- | --- |
| S0 地基 | workspace、lints、守卫脚本、AGENTS.md；`chronote-core`（实体、校验、状态流转、排序、五个投影、注入时钟）；`chronote-storage`（建表、CRUD、事务单元、快照装载）；`chronote-markdown`；最小应用壳与前端外壳 | 三个 crate 单测覆盖第 11 节标为“领域单元 / 存储集成 / Markdown 单元”的规则；clippy 零警告；守卫通过 | 空数据目录启动到今日页空状态；单实例生效 | AC-01 |
| S1 任务与今日 | 快速录入、任务页列表 / 筛选 / 搜索、详情侧栏、编辑、完成 / 重开、改期 / 取消安排 | 对应规则的单测与存储测试 | AC-02～06、08、11、12 逐条走查 | AC-02～06、08、11、12 |
| S2 计划 | 日 / 周视图、日期切换、按日新建、安排已有任务、目标日期不在范围时的提示 | 投影单测 | AC-07、09、10 | AC-07、09、10 |
| S3 笔记 | 列表、编辑 / 预览、自动保存状态机、离开保护、搜索、上限 | Markdown 对照表；状态机单测；存储搜索测试 | AC-13～17、36；关闭窗口前落盘 | AC-13～17、36 |
| S4 双向关联 | 关联选择器、两个方向的新建并关联、解除、来源返回 | 事务与幂等测试；AC-22 故障注入 | AC-18～23 | AC-18～23 |
| S5 回顾 | 最近七天 / 自然周、三列表与摘要、待继续计划改期 | 回顾口径单测（AC-24～27） | 页面说明与数字一致 | AC-24～27 |
| S6 回收站 | 移入、隐藏关联提示、恢复、永久删除 | 级联与恢复测试（AC-28～30） | 设置页回收站视图走查 | AC-28～30 |
| S7 备份与恢复 | 备份、检查、恢复前备份、事务替换、恢复向导 | AC-31～34 含故障注入 | 全流程走查；进程中断后重开数据完整 | AC-31～35 |
| S8 打磨与验收 | 仅键盘、窄窗口、性能实测、视觉打磨、字体方案 | 契约测试；守卫；全量回归 | AC-37 键盘走查；AC-38 性能报告；断网重启 | AC-37、38 |

## 14. 方案覆盖自检

| 产品文档章节 | 本文落点 | 界面设计落点 |
| --- | --- | --- |
| 5.1 任务 | 2.2～2.4、3、4 | ui-design v0.3 §7.1、§7.2、§7.6 |
| 5.2 笔记 | 2、3、5.3、8.1 | ui-design v0.3 §7.4 |
| 5.3 双向关联 | 2.4、3.1、5.2、4.8 | ui-design v0.3 §7.4、§7.6、§13 |
| 5.4 日期与排序 | 3、4.7 | ui-design v0.3 §3.2、§7.3 |
| 6.1 页面结构 | 9 | ui-design v0.3 §6、§13 |
| 6.2 今日 | 4.2 | ui-design v0.3 §7.1 |
| 6.3 任务 | 4.3 | ui-design v0.3 §7.2 |
| 6.4 计划 | 4.4 | ui-design v0.3 §7.3 |
| 6.5 笔记 | 4.6、5.3、8 | ui-design v0.3 §7.4 |
| 6.6 回顾 | 4.5 | ui-design v0.3 §7.5 |
| 6.7 设置 | 6、7 | ui-design v0.3 §7.7（独立设置窗口） |
| 7.1～7.5 任务流程 | 3、5.2 | ui-design v0.3 §7.1～§7.4、§7.6 |
| 7.6 编辑与保存 | 5.3、5.4 | ui-design v0.3 §7.4、§7.6 |
| 7.7 删除、恢复、永久删除 | 6、4.8 | ui-design v0.3 §7.7、§7.8 |
| 7.8 备份与恢复 | 7 | ui-design v0.3 §7.7、§7.8 |
| 8 回顾口径与数据边界 | 4.5、2.5 | ui-design v0.3 §7.5 |
| 9 通用交互、异常、可访问性 | 5.4、7.5、8 | ui-design v0.3 §9、§10 |
| 10 非功能验收 | 5.6、8、10、11 | ui-design v0.3 §6、§12 |
| 11 验收用例 | 11.2、13 | ui-design v0.3 §14 |

自检结论：

- 产品文档的每条编号规则在上表都有落点；每条 AC 在 11.2 有测试层、在 13 有切片。
- 首版明确排除的能力（账号、同步、云、协作、AI、附件、提醒等）在选型与命令契约里都没有入口。
- 本文新增而产品文档未规定的内容全部列在 15，不以“技术既定事实”出现。

## 15. 不确定性与待定

评审时请顺带确认。各项都已给出建议值；未确认前实现按建议值进行，并在 `docs/reports/` 标注“待确认”。

| 编号 | 事项 | 建议值 | 说明 |
| --- | --- | --- | --- |
| U-01 | 字数上限的计数单位 | Unicode 标量；前端用 `[...str].length` 保持一致 | JavaScript 的 `length` 按 UTF-16 单元计，遇到增补平面字符会与后端不一致 |
| U-02 | 四至六级标题、图片、链接协议 | 降为三级；只留替代文字；仅 `http` / `https` | 产品文档只列出允许项，未说其余如何降级 |
| U-03 | 主题 | **已确认（2026-12-19，随 macOS 风格）**：深浅两套令牌 + 主题三选（跟随系统 / 浅色 / 深色，跟随系统为默认），深色是令牌默认值，浅色在 `[data-theme="light"]` 覆盖（深色为默认令牌，浅色覆盖）；设置窗口「外观」页切换，切换不重启 | ui-design v0.3 §8；产品文档 P-06 未含主题，差异清单见 ui-design v0.3 §13 |
| U-04 | “数据无法正常打开”的入口 | 启动自检失败 → 恢复向导（7.5） | 9.2 只规定结果，未规定流程 |
| U-05 | 字体 | **已确认（2026-12-19，随 macOS 风格）**：捆绑 Inter Variable + Noto Sans SC Variable（unicode-range 子集，SIL OFL 1.1 许可随字体入库，照 atoll 的 gen-fonts 做法），回退 Microsoft YaHei UI；中文标点 `palt` 按比例；不用衬线 | ui-design v0.3 §4 |
| U-06 | 性能验收机器 | 先用本机，报告注明配置 | 10 要求“约定的 Windows 验收机器” |
| U-07 | 应用标识 | `com.chronote.app` | 对外发布前需与名称检索一并确认（产品文档 13） |
| U-08 | 单实例兜底方式 | SQLite `locking_mode = EXCLUSIVE` | S0 用探针验证在 WAL 下是否如预期独占；不成立改为锁文件 |
| U-09 | 创建类命令是否加去重 | 不加，依赖前端同步标志（5.5） | 真机发现漏网再在 S8 引入 `client_request_id` |
| U-10 | 标题类字段是否去首尾空白后保存 | 任务标题、笔记标题去首尾空白；描述与正文原样 | 产品文档只对任务标题写了“去除首尾空白后”计数 |
| U-11 | 笔记自动保存空转是否写库 | 不写（2.5） | 避免无意义的磁盘写入与时间跳变 |
| U-12 | 界面方向与呈现差异 | **方向已确认（2026-12-19）**：macOS 风格（系统蓝强调色；布局与交互按 macOS 应用习惯重排：源列表三段式、任务详情栏、内联新建行、sheet 确认、弹出层、独立设置窗口）；设计取值于 2026-12-20 重做为 v0.3——不照搬 atoll 008 的紧凑数值，字号 / 间距 / 行高 / 图标重新设计（正文 14、控件 13、页标题 22、笔记正文 16/27、4px 间距节奏、16px 线性图标、圆形完成控件） | 与产品文档的呈现差异清单见 ui-design v0.3 §13（设置独立窗口、外观分区、详情栏、内联新建、sheet、日历弹出层、主题、字体、窗口尺寸），逐项待评审确认 |

评审已通过（2026-12-20 所有者确认继续）；S0、S1、S2、S3、S4、S5、S6、S7、S8 已落地，§13 全部切片完成（验收记录追加在 docs/reports/）。


## 16. S9 扩展：Agent 结合与体验增强（2026-12-20，所有者批准）

> 来源：所有者评审 yoji 借鉴项后确认三项改进（CI / 社区文件、`?` 快捷键速查 + 回收站提示撤销、快速录入日期解析）并追加「Agent 结合」。Agreement：**内置 AI 助手 + 本地 MCP 两者都要**，共享一套工具层与权限；写入权限为**完全读写**——普通创建 / 编辑 / 完成 / 改期 / 关联 / 恢复直接执行，**仅移入回收站、永久删除等高风险操作经确认卡片**。`docs/product-design-v0.1.md` 未修改；本文档与 `docs/agent-integration.md`、`docs/reports/S9-agent-enhancements.md` 记录该扩展。默认离线边界保留：未配置模型且未启用 MCP 时不联网；`ui/src` 零网络约束不变。

> 注：本节记录 S9 落地时的 22 个工具与当时架构；S12 增至 25 个工具（§19），S13 增至 33 个工具并新增联网 / 浏览器开关（§20）。当前工具清单以 `docs/agent-integration.md` §3 为准。

### 16.1 模块与依赖方向

```text
ui（助手页 / 设置·助手 / 全局确认 sheet / `?` 面板 / 快速录入高亮）
   │ IPC（invoke / events）              ← 前端不发网络请求、不出现 URL 字面量
   ▼
src-tauri
   ├─ agent.rs  模型配置、OpenAI 兼容 / Anthropic 调用、工具回合循环、会话持久化、测试连接
   ├─ mcp.rs    127.0.0.1 Streamable HTTP JSON-RPC 服务、Token 生命周期、stdio 桥（--mcp-bridge）
   └─ tools.rs  22 个共享工具定义 / 参数校验 / 执行、确认队列与确认命令
   ▼
chronote-storage（Db 事务 + 快照） → chronote-core（投影 / 校验 / 时钟）
```

- 新依赖仅在根 `Cargo.toml` 的 `[workspace.dependencies]` 声明一次：`reqwest = { version = "0.13", default-features = false, features = ["blocking", "json", "native-tls"] }`（Windows 走 schannel，不引入 CMake / C 工具链；`Cargo.lock` 已锁定）。前端未新增依赖。
- 无 `unsafe`、非测试无 `unwrap` / `expect`；三个纯逻辑 / 存储 crate 仍不依赖 Tauri；capabilities 未新增权限（MCP 服务与模型调用在 Rust 侧，前端只用既有 `invoke` 与事件监听）。
- CSP 保持不变（`connect-src ipc: http://ipc.localhost`）；模型与本地 MCP 的网络出入口都在 Rust 后端。

### 16.2 共享工具层（`src-tauri/src/tools.rs`）

- 22 个工具：7 只读（`get_today`、`list_tasks`、`get_task`、`list_notes`、`get_note`、`get_plan`、`get_review`）、11 直接写入（`create_task`、`update_task`、`set_task_status`、`set_task_date`、`create_note`、`update_note`、`link_task_note`、`unlink_task_note`、`create_task_linked`、`restore_task`、`restore_note`）、4 高风险（`trash_task`、`trash_note`、`purge_task`、`purge_note`）。完整参数与说明见 `docs/agent-integration.md` §3。
- 写工具复用与 IPC 命令一致的写路径：锁 `Db` → storage 方法（`BEGIN IMMEDIATE` 事务）→ 成功后 `load_workspace()` 整体替换快照 → 广播 `workspace-changed`。事务失败不改快照、不广播；参数与不变量校验沿用 core / storage。
- `purge_*` 先校验对象必须在回收站（否则直接报错，不弹确认）；`trash_*` 已删除对象直接报错。确认前不持任何数据库 / 快照锁。
- 高风险确认队列 `AppState.pending_confirmations: Mutex<HashMap<String, PendingConfirmation>>`（`ConfirmationInfo { id, source, tool, title, detail, created_at }` + `Sender<bool>`）；`confirm_action` 写入队列、把主窗口带到前台、`emit("agent-confirmation", info)`，在 `recv_timeout(180s)` 上阻塞等待；决定后移除条目并 `emit("agent-confirmation-closed", id)`。`agent_resolve_confirmation(id, approved)` 命令从队列移除并发送决定；超时 / 拒绝均返回 `ToolError("用户拒绝了该操作（或确认超时），未执行")`。
- 主窗口 `App.tsx` 监听 `agent-confirmation` / `agent-confirmation-closed`，在既有 `SheetView` 上渲染确认面板（标题区分「助手请求执行操作」/「MCP 客户端请求执行操作」，默认焦点「拒绝」，Esc / 遮罩 = 拒绝，Tab 循环沿用 SheetView）；启动时经 `agent_pending_confirmations` 补取可能错过的待确认项。
- 助手展示用的工具轨迹摘要是 `agent::tool_preview`（任务 / 笔记标题、关联数、计划视图等），不替代发给模型的完整结果。

### 16.3 内置 AI 助手（`src-tauri/src/agent.rs` + `ui/src/agent/AgentPage.tsx`）

- 设置存 `meta`：`agent_provider`（openai / anthropic；未知按 openai）、`agent_base_url`、`agent_model`、`agent_api_key`、`agent_session`。`agent_settings_get` 只返回 `has_api_key` 与 `••••` + 末 4 位提示；`agent_settings_set` 校验提供方、Base URL（仅 http / https、无空白）与模型长度，空 Base URL / 模型回退默认值；修改提供方 / Base URL / 模型会清空会话；`clear_api_key` 将 Key 置空。API Key 只在内存与数据库出现，不返回前端明文、不进备份。
- 请求在 `spawn_blocking` 线程中以 `reqwest::blocking::Client`（连接超时 15s、总超时 120s、User-Agent `Chronote/<version>`）发起：
  - OpenAI 兼容：`POST <base>/chat/completions`（已是 `/chat/completions` 不重复拼接），消息前置 system；工具映射为 `tools[{type:"function", function:{name, description, parameters}}]`，`tool_choice: "auto"`；响应取 `choices[0].message` 原样存回会话（保留 `tool_calls`），工具结果以 `role:"tool", tool_call_id` 追加。
  - Anthropic：`POST <base>/messages`（已是 `/messages` 不重复拼接），请求头 `x-api-key`、`anthropic-version: 2023-06-01`；`system` 单独字段、`max_tokens: 4096`、工具映射为 `{name, description, input_schema}`；响应 `content` 块原样存回助手消息；每个 `tool_use` 的执行结果合并为一条 `user` 消息中的 `tool_result` 块（`tool_use_id`、`content`、`is_error`）。
- 系统提示注入本地今天 `YYYY-MM-DD`，要求必须调用工具、不编造 ID / 结果、相对日期按今天换算、高危操作被拒绝时如实说明、纯文本简洁回复。
- 单次用户消息最多 8 轮工具调用；工具结果 > 16,000 字符截断并注明；单条用户消息上限 8,000 字；展示消息最多保留 200 条（`agent_session` 内 provider 对话与显示消息一起持久化，单会话 v1）。循环在每轮后保存会话；活动状态经 `agent-activity` / `agent-activity-done` 事件推送到助手页；HTTP / JSON 错误转成 `role:"error"` 展示消息返回（不抛出为假成功），配置缺失 / 空消息 / 超长作为结构化 `IpcError` 返回。
- `agent_test_connection` 用当前已保存配置发送一次最小对话（OpenAI 或 Anthropic 同一调用路径），返回成功摘要或原始错误；不伪造成功。
- 助手页（`AgentPage.tsx`）：未配置时显示「先连接一个模型」设置引导；已配置时显示消息流（用户 / 助手气泡、工具轨迹、错误气泡 / 进行中状态）、建议 chip、输入框（Enter 发送、Shift+Enter 换行、输入法组字不触发）与发送按钮；提供「模型设置」「清空对话」。监听 `agent-settings-changed` 与窗口 focus，设置窗口保存后即时更新配置状态；切换提供方清空上下文后回到空态。

### 16.4 本地 MCP（`src-tauri/src/mcp.rs`）

- `meta.mcp_enabled` 默认 `"0"`、`meta.mcp_port` 默认 `3939`、`meta.mcp_token` 首次启用时生成 64 位十六进制（两个 UUID v7 去连字符）。端口校验 1024–65535。
- `start_server`：先停旧实例并等待监听线程退出（`shutdown: Arc<AtomicBool>` + join）→ `TcpListener::bind(("127.0.0.1", port))`（失败直接返回错误，不改启用状态）→ 非阻塞 accept 循环，每连接一个线程；启动成功后写 `<data_dir>/mcp.json`（`{url, token, port}`），并把 `McpRuntime` 存入 `AppState.mcp`。`stop_server` 置停止标志、join、移除 `mcp.json`。
- 应用启动 `setup` 中 `mcp::auto_start`：若 `meta.mcp_enabled == "1"` 按保存的端口与 Token 重启；失败只忽略（不影响启动，设置页显示未运行）。
- HTTP：仅接受 `POST /mcp`；无 / 错 `Authorization: Bearer` → 401；`OPTIONS` 204；其它方法 405；路径不符 404；JSON 解析失败返回 JSON-RPC -32700；请求体上限 4 MiB、请求头上限 128 KiB。响应 `Content-Type: application/json`；初始化响应带 `Mcp-Session-Id: chronote-local`（无状态，不校验会话）；通知返回 202 空体。
- JSON-RPC：`initialize`（协商 `2024-11-05` / `2025-03-26` / `2025-06-18`，否则回落 `2025-03-26`；`capabilities.tools`；`serverInfo.name = chronote`）、`ping`、`tools/list`（22 工具，`inputSchema` 为 object）、`tools/call`（`content[0].text` 为 JSON 文本，错误 `isError: true`）、未知方法 -32601、缺工具名 -32602。
- stdio 桥：`chronote --mcp-bridge`（`main.rs` 在初始化 Tauri 前判断并调用 `run_mcp_bridge`）从 `<data_dir>/mcp.json`（`CHRONOTE_DATA_DIR` 优先，其次 `LOCALAPPDATA%\com.chronote.app`）读取配置，逐行读 stdin JSON-RPC，用本机 HTTP/1.1 连接转发到 `127.0.0.1:<port>`，把非空响应体逐行写回 stdout；连接失败 / 401 / HTTP 错误对带 `id` 的请求返回 JSON-RPC `-32000` 错误；通知（无 `id`）不输出内容。不初始化窗口，不触发单实例逻辑。
- 数据目录覆盖：`setup` 读取 `CHRONOTE_DATA_DIR`（非空时替代 `app_local_data_dir`），供自动化 / 便携场景使用；真实默认仍是 `%LOCALAPPDATA%\com.chronote.app\`。

### 16.5 体验增强（yoji 借鉴三项 + 社区工程文件）

1. **CI / 社区文件**：`.github/workflows/ci.yml`（`windows-latest`、Node 24、Rust 1.93.0、只读 `contents: read`、并发取消、npm not pnpm、`cargo fmt --check` / `clippy --jobs 2 -D warnings` / `cargo test --jobs 2` / structure guards / 前端 check + build / `cargo build -p chronote --features custom-protocol --jobs 2`）；`SECURITY.md`（威胁模型与私密报告）、`CONTRIBUTING.md`（门禁与红线）、`THIRD_PARTY_NOTICES.md`、issue 模板（缺陷 / 功能 / 安全私密链接）、PR 模板、`.github/dependabot.yml`、`.github/CODEOWNERS`。仓库代码许可证尚未声明，由所有者决定（第三方组件许可见 notices）。
2. **快捷键速查与撤销**：`ui/src/shared/keymap.ts` 集中维护四组快捷键（全局 / 快速录入 / 任务详情与笔记 / 设置）与 `isEditableTarget` / `isShortcutHelpKey`；`ui/src/shared/ShortcutsSheet.tsx` 为自顶滑下 dialog（焦点进入面板、Tab 循环、Esc 或再按 `?` 关闭、遮罩关闭、捕获阶段监听避免穿透）；主窗口和设置窗口在非输入控件中按 `?` 打开；侧栏底部「快捷键」入口同效。移入回收站成功的提示条新增「撤销」（任务经 `taskRestore`、笔记经 `noteRestore` 恢复并刷新列表 / 快照）。
3. **快速录入轻量日期解析**：`ui/src/tasks/quickDate.ts` 纯函数 `parseQuickDate(text, today)` / `effectiveQuickDate(parsed, explicitDate, cleared)`：识别今天 / 明天 / 后天、周X / 星期X / 礼拜X（含 本 / 这 / 下 / 下下 前缀）、M 月 D 日 / YYYY 年 M 月 D 日；日期词要求位于开头或空白之后且以结尾 / 空白 / 标点结束，避免「明天会更好」误判；M 月 D 日已过则顺延明年；非法日期不解析。仅任务页新建行启用；`QuickAddRow` 用镜像层对日期词做内联高亮（输入文字透明、caret 使用文字色），日期胶囊显示自动结果（`data-auto`）；清除胶囊（×）把 `dateCleared=true`（不使用解析日期且日期词留在标题里），点日历选择显式日期则覆盖解析结果并让日期词从标题移除（`submitQuickAdd` 用解析后标题与 `explicitDate ?? parsed.date`）；今日 / 计划页固定日期行为不变。

### 16.6 测试与验收落点

| 层 | 内容 |
| --- | --- |
| Rust 单测（src-tauri 6 项） | `tools`：22 工具名唯一 / schema object / 参数解析校验；`mcp`：回环 URL 解析、Token 长度与随机性；`agent`：端点拼接规则、预览与截断预算 |
| Rust 既有测试 | core 53、markdown 14、storage 47 + 1 忽略（release 性能探针）全部保持通过（共 120 通过 + 1 忽略） |
| 前端单测（S9 新增 8 项；当前工作树共 54 项） | 既有 44 项 + `quickDate.test.mjs` 5 项（相对日 / 工作日 / 跨年 / 非法日期 / 胶囊覆盖清除）+ `keymap.test.mjs` 2 项（分组完整性、`?` 修饰键判定）+ contract 1 项（AgentSettings / AgentDisplayMessage / AgentConfirmation / AgentUiState 字段集合镜像）；另当前工作树含品牌会话新增 `brand.test.mjs` 2 项 |
| 结构守卫 | 通过：unsafe、纯 crate 不依赖 Tauri、`ui/src` 零网络 / 无 URL 字面量、capabilities、依赖声明、字体 |
| 真机 E2E（`S9-agent-enhancements.md`） | 独立 `CHRONOTE_DATA_DIR`、CDP 自动化 70 项断言通过（68 项主路径 + 2 项 console / 页面异常检查；0 console.error、0 页面异常）；含 mock OpenAI / Anthropic HTTP 服务、MCP HTTP 原始协议、stdio 桥子进程、确认卡片允许 / 拒绝、重启持久化与 MCP 自动恢复、停用端口关闭 |
| 未验 | 真实 OpenAI / Anthropic 端点的在线调用（无可用 Key）；第三方 MCP 客户端（如桌面 Agent 客户端）内的实际接入；GitHub Actions 首次云端运行；S9 改动后的 release 构建 / 性能复测 |

验收结论与未验项详见 `docs/reports/S9-agent-enhancements.md`。


## 17. S10 扩展：在线升级（2026-12-20，所有者要求）

> 来源：所有者要求「增加在线升级功能，实现自动检测升级和自动完成升级」。产品文档 `docs/product-design-v0.1.md` 仍未修改；本节、`docs/release-update.md` 与 `docs/reports/S10-online-update.md` 记录该扩展。默认行为变化：应用默认开启自动更新，启动后访问 GitHub Releases 公开端点 `latest.json`（只读取公开清单与安装包，不上传本地数据）；可在 设置 → 更新 关闭自动检查，仍可手动检查。`ui/src` 零网络约束保持不变（升级检查、下载、校验、安装全部在 Rust 后端）。
> **2026-12-26 修订（所有者要求，ui-design S21）**：设置窗口的「更新」分区并入「关于」，随后所有者二次定稿收敛为极简入口——关于页只保留版本号与行内「检查更新」链接（检查结果以一行小字反馈，失败时带「打开发布页面」）；**自动检查固定开启，设置里的自动更新开关删除，`updates_set_auto` 命令随之删除**（`meta.updates_auto` 键与「缺省开」的读取口径保留，只是不再有界面写入）；`open_settings` 的 view 不再接受 `"updates"`；命令面板「打开设置：更新」删除，「更新 / 升级」搜到「打开设置：关于」。其余命令（`updates_get_status` / `updates_check` / `updates_open_releases_page`）与主窗口进度提示不变。

### 17.1 选型与依赖

- 使用官方 `tauri-plugin-updater = "=2.10.1"`（`default-features = false, features = ["native-tls", "zip"]`，复用既有 reqwest 0.13 + native-tls/schannel，避免 rustls/ring 额外编译；已缓存的 2.10.1 兼容 rustc 1.93）。新增 `url = "2"`、`tokio = { version = "1", features = ["time"] }`（仅自动检查循环定时）到根 `[workspace.dependencies]`，成员 crate `workspace = true`。
- `src-tauri/tauri.conf.json`：`bundle.createUpdaterArtifacts = true`；`plugins.updater` 配置 `pubkey`（项目更新公钥，minisign）、`endpoints = ["https://github.com/lomehong/Chronote/releases/latest/download/latest.json"]`、`windows.installMode = "passive"`。不开启 `dangerousInsecureTransportProtocol`；release 构建拒绝非 HTTPS 端点；仅调试构建允许 `http://127.0.0.1` 覆盖端点用于测试。
- 不引入进程插件：Tauri 2 `AppHandle::restart()` 为内置能力；Windows 上 `install()` 启动 NSIS 安装器后由插件 `std::process::exit(0)` 退出（安装器参数 `/P /R /UPDATE /ARGS …`，`/R` 自动重启新版本），非 Windows 或测试桩返回后调用 `app.restart()`。
- 插件在 `setup` 中注册（`app.handle().plugin(tauri_plugin_updater::Builder::new().build())?`），随后 `updater::init(app.handle())`；未新增 capabilities（前端不直接调用 updater 插件命令）。

### 17.2 状态机与命令（`src-tauri/src/updater.rs`）

- `AppState` 新增 `update: Mutex<UpdateStatus>` 与 `update_running: AtomicBool`（同一时间只允许一个检查 / 安装流程；手动触发遇忙返回 `update_busy`，自动触发直接跳过）。
- `UpdateStatus`（序列化给前端）：`current_version`、`auto_update`、`state`（`idle | checking | up_to_date | available | downloading | installing | error`）、`available_version`、`notes`、`downloaded_bytes`、`total_bytes`、`progress`（0..1，可空）、`message`、`last_checked_at`、`last_error`、`manual`（本次是否手动触发）。每次变化写入状态并 `emit("update-status", status)`。
- 命令：`updates_get_status()`、`updates_set_auto(auto_update: bool)`（写 `meta.updates_auto` = `"1"`/`"0"`，默认开）、`updates_check()`（手动触发完整流程，错误以 `IpcError` 返回，状态同步记录）。`open_settings` 允许视图新增 `"updates"`。
- `updater::init(app)`：读取 `meta.updates_auto`（缺省开启）与 `meta.updates_last_check_at`；若处于恢复向导（`recovery` 为 Some）自动循环跳过检查；否则启动异步任务：延迟 4 秒（调试可用 `CHRONOTE_UPDATE_INITIAL_DELAY_MS` 覆盖，上限 60s）后执行首次 `run_cycle(app, false)`，之后每 6 小时（调试可用 `CHRONOTE_UPDATE_INTERVAL_MS` 覆盖）循环一次。关闭自动更新后循环仍睡眠但跳过检查。
- `run_cycle(app, manual)` 流程：
  1. `checking`：`app.updater_builder().timeout(300s).build()?.check().await`；记录 `meta.updates_last_check_at` 与 `last_checked_at`。
  2. 无更新（远端 semver 不高于当前）：`up_to_date`，消息「当前已是最新版本」，清空错误 / 进度。
  3. 有更新：`available`（版本、说明）→ `downloading`：`update.download(on_chunk, on_finish)` 下载并**由插件校验 minisign 签名**；进度回调按 120ms 或百分比变化节流发布（`progress` = downloaded / content-length，总大小未知时为空）。下载 / 校验失败 → `error`（「下载或校验更新失败：…」）。
  4. 下载完成：`installing`（准备安装）；调用共享 `commands::flush_main_window(app)`（由原 `flush_main` 命令提取）请求主窗口完成未保存编辑：无脏数据立即允许；有未保存任务详情 / 笔记时主窗口弹既有保存 / 取消三选。用户取消或保存失败返回 `false` → 返回 `IpcError { code: "update_cancelled", message: "更新未安装：主窗口还有未保存的修改未被处理" }` 并把状态置 `error`，**不调用 `install`、不退出应用、不丢草稿**。
  5. 允许安装：`installing`（「正在安装更新 vX，应用即将重启…」）→ `update.install(bytes)`（Windows：启动 passive NSIS 安装器并退出；非 Windows / 测试桩返回后 `app.restart()`）。
- 错误处理：`run_cycle` 对错误统一发布 `error` 状态（清空 `progress`，写 `last_error` / `message`）；`manual = true` 时同时返回 `Err` 供设置窗口提示；自动检查错误仅记录状态（不弹主窗口 toast）。`last_error` 在主窗口只在 `manual = true` 或主动检查出错时显示。
- 调试专用覆盖（仅 `#[cfg(debug_assertions)]` 读取环境变量，发布构建中该代码不存在）：`CHRONOTE_UPDATE_ENDPOINT`、`CHRONOTE_UPDATE_PUBKEY`、`CHRONOTE_UPDATE_INITIAL_DELAY_MS`、`CHRONOTE_UPDATE_INTERVAL_MS`。

### 17.3 前端

- `ui/src/shared/contract.ts`：新增 `UpdateStatus`；`ui/src/shared/ipc.ts`：`updatesGetStatus` / `updatesSetAuto` / `updatesCheck`。
- `ui/src/settings/updates.ts`：纯函数 `isUpdateBusy`、`updateProgressPct`、`fmtBytes`、`updateStatusText`（单测覆盖）。
- 设置窗口新增第六节「更新」（`ui/src/settings/SettingsApp.tsx`、`ui/src/styles/updates.css`、`ui/src/styles/tokens.css`、`shell.css`、`icons.tsx`）：
  - 侧栏 `data-value="updates"`，绿色图标块（`--tile-update-hi: #6ee787; --tile-update: #34c759; --tile-update-ink: #1f9d45`，新字形 `g-update` 双箭头循环）；位于「助手」与「关于」之间。
  - 卡片「当前版本」：版本、来源说明、自动更新复选框（`.cb`，`data-action="update-auto"`，持久化并提示）；卡片「更新状态」：状态行（`data-field="update-status"` + `data-state`）、下载 / 安装进度条（`role="progressbar"`）、版本说明、最近检查时间、错误详情、`data-action="check-updates"`「检查更新」按钮（检查 / 下载 / 安装期间禁用并显示对应文案）。订阅 `update-status` 事件实时更新。
- 主窗口 `UpdateToast`（`ui/src/shared/UpdateToast.tsx`、`App.tsx`）：右下角浮层，展示 `available / downloading / installing` 状态（spinner、版本、百分比、已下载 / 总大小、进度条）；`error` 仅当 `manual = true` 时显示（可关闭）；自动检查失败不打扰主窗口。启动时读取 `updates_get_status` 并订阅 `update-status`。

### 17.4 签名、发布流水线与文档

- 更新密钥对生成于 `%USERPROFILE%\.tauri\chronote.key`（私钥，无密码，不入库）与 `.pub`（公钥内容写入 `tauri.conf.json`）。仓库所有者需把私钥内容加入 GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`（密码 secret 可空）；密钥丢失 / 泄露处置与轮换步骤见 `docs/release-update.md`。
- `.github/workflows/release.yml`：tag `v*`（或 workflow_dispatch 输入 tag）→ 校验三处版本一致（`scripts/verify-release-version.mjs`）→ 前端 check / build、Rust fmt / clippy / test / structure guards → `npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches`（`CARGO_BUILD_JOBS=2`，签名 secrets）→ 用 `scripts/make-latest-json.mjs` 从 `.sig` 生成 `latest.json`（`windows-x86_64`，`url` 指向该 tag 的 release 资产）→ `softprops/action-gh-release@v2` 发布正式 GitHub Release（安装包、`.sig`、`latest.json`）。`--ignore-version-mismatches` 因 @tauri-apps JS 包与 Rust tauri/dialog 受 rustc 1.93 约束存在小版本差。
- 本地发布构建已验证：`CARGO_BUILD_JOBS=2 … npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches` 生成 `Chronote_0.1.0_x64-setup.exe`（7.10 MiB）与 `.exe.sig`；`scripts/make-latest-json.mjs` 用真实 `.sig` 生成合法清单。
- 文档：`docs/release-update.md`（密钥、发布步骤、行为、排查）、README 更新、`docs/ui-design-v0.3.md` S10 节、`docs/reports/S10-online-update.md`。

### 17.5 测试与未验

- Rust：`updater::tests` 2 项（默认状态、调试延迟边界）；总计 122 通过 + 1 忽略。
- 前端：`updates.test.mjs` 4 项（字节格式化、进度夹取、忙碌状态、各阶段文案）+ contract 新增 `UpdateStatus` 字段集合 1 项；总计 59 项通过。
- 真机 E2E：22 / 22 断言通过（本地 mock 更新源 + 用项目私钥签名的假安装器 exe + `CHRONOTE_DATA_DIR` 隔离）：自动检查 → 进度提示（截图）→ 下载 → 签名通过 → 保存协调 → passive `/P /R /UPDATE` 启动安装器 → 应用退出、安装器写入参数；错误签名被拒绝、应用继续运行、自动错误不弹主窗口、设置显示错误；手动检查最新版、自动更新开关关闭重启持久化；有未保存任务详情时安装前弹保存三选，取消后不安装、不丢草稿。
- 未验：真实 GitHub Release 的端到端在线升级（尚未发布任何 Release；需所有者配置 secret 并打新版本 tag）；真实 NSIS 安装器覆盖安装并重启新版本（本地仅验证批量产物与参数，不把安装器实际安装到测试机）；GitHub Actions Release workflow 云端首次运行；6 小时周期循环的长期运行；非 Windows 平台（产品仅 Windows 10 / 11 x64）。

### 17.6 网络代理、超时与重试（2026-12-20 修复）

- **背景**：v0.1.0～v0.2.0 的应用内更新器不读取 Windows 系统代理——`reqwest 0.13` 起该能力是可选 feature `system-proxy`，根 `Cargo.toml` 未启用，更新器直连 GitHub，慢速网络下安装包下载失败（现象、根因与验证记录见 `docs/reports/S10-online-update.md` §8）。
- **代理策略**：外联 HTTP（更新器、助手连通性测试）走 reqwest 默认代理策略，跟随系统代理（Windows 注册表 `Internet Settings`，含 `ProxyOverride` 绕过列表）与环境变量。根 `Cargo.toml` 的 reqwest 显式启用 `system-proxy`；`scripts/structure-guards.sh` 第 7 条用 `cargo tree -e features` 断言应用壳自己的依赖图里该 feature 生效（`cargo test --workspace` 会跨 crate 合并 feature，单看测试发现不了漏开）。访问 `127.0.0.1` 的回环客户端（应用壳 → 助手 `/say`；助手 → 网关 `/tools` `/tool` `/event`）一律显式 `.no_proxy()`，由同一守卫静态检查。
- **超时**：`UpdaterBuilder::timeout(30 分钟)` 只作总时长兜底；经 `configure_client` 设 `connect_timeout(20 秒)` 与 `read_timeout(60 秒)`（连续无数据即判卡死）。慢速但持续推进的下载不再被 300 秒硬上限掐断。
- **重试**：`download_with_retry` 对网络层错误（`Error::Reqwest` / `Error::Network`）最多尝试 3 次（间隔 2 / 4 秒，每次从头下载），状态文案「下载中断，正在重试（n/3）…」；签名 / 解析类错误不重试。
- **错误文案**：`error_chain` 展开 `source()` 链（`顶层 ← 原因 ← 根因`，去重）；`describe_update_error` 对网络类错误附「请检查网络或系统代理后重试…」，对签名类错误附「安装包未通过内置公钥的签名校验，已拒绝安装…」。
- **测试**：`updater::tests` 3 项（错误链、网络错误可重试并带提示、签名错误不重试并带说明）。系统代理路径没有自动化回归：环境变量代理无论是否开启 feature 都会被读取，无法区分缺陷；注册表设置不能在测试里修改。由结构守卫（feature 断言）与应用内实测覆盖。

## 18. S11 扩展：rig-harness 助手运行时（2026-12-20）

> 背景：所有者希望引入 harness 框架增强内置 Agent，并指明参考 `atoll` 项目的 `rig-harness` 用法。`rig-harness` 是 Bevy/ECS 终端编码 Agent 运行时，不能直接嵌进 Tauri 事件循环；参照 `atoll-mind` 的成熟做法，采用**独立 headless 助手进程 + 本机回环 HTTP 桥**。`docs/product-design-v0.1.md` 未修改；实现记录见 `docs/agent-integration.md`、验收见 `docs/reports/S11-harness-runtime.md`。

### 18.1 选型与约束

- 新增 workspace 成员 `crates/chronote-agent`（bin `chronote-agent.exe`），不依赖 Tauri、不直接访问 SQLite；工具执行仍全部回到应用壳。
- 依赖在根 `Cargo.toml` 的 `[workspace.dependencies]` 精确锁版（与 `atoll` 一致）：`rig-ecs = "=0.47.1"`、`rig-harness = "=0.47.1"`、`rig-basics = { version = "=0.47.1", default-features = false }`、`rig-memory = "=0.47.1"`（`features = ["fs"]`）、`rig-core = { version = "=0.47.1", default-features = false }`、`bevy_app = "=0.20.1"`、`bevy_ecs = "=0.20.1"`；另加 `tiny_http = "0.12"`。升级 Rig / Bevy = 显式动作：改根清单 + 跑全量测试。
- 工具链升级到 **Rust 1.98.1**（`rust-toolchain.toml` 与 CI / Release workflow 同步；`rig-harness 0.47.1` 要求 ≥ 1.97.1）。新工具链 clippy 的 `question_mark` 提示在 `src-tauri/src/mcp.rs` 顺手修正。
- 全仓仍无 `unsafe`、非测试无 `unwrap` / `expect`；`ui/src` 零网络；capabilities 未新增权限（回环端口只在 Rust 侧）。

### 18.2 进程边界与协议

```text
ui AgentPage ──IPC──▶ src-tauri agent.rs / agent_process.rs
                         │ 按需 spawn chronote-agent.exe（配置 env：数据目录 / 模型 / 网关地址与 Token）
                         │ 本机工具网关：GET /tools、POST /tool、POST /event、GET /health（127.0.0.1 随机端口 + Bearer Token）
                         ▼
                 chronote-agent.exe（HeadlessPlugins + RigHarnessPlugins）
                   ├─ 回环接口：POST /say（阻塞等待本回合结果）、GET /health
                   ├─ rig-ecs：根助手实体 chronote-assistant、回合/工具调用/重试、会话日志
                   ├─ rig-basics：CompactionPlugin（上下文压缩）、EffectLogPlugin（效果日志）
                   ├─ rig-memory：DirStore 落盘 <dataDir>/agent/sessions
                   └─ 动态远端工具：GET /tools 拉清单；调用经 POST /tool 回应用壳
```

- 握手：助手进程绑定端口后先向 stdout 打印一行 `{"port":<port>,"token":"<64 位 hex>"}`；应用壳 20 秒超时读取并校验 Token；之后 stdout 输出排空到 `<dataDir>/agent/agent.log`，stderr 直接追加同一日志。
- 进程看护：应用壳 `CHRONOTE_AGENT_PARENT_PIPE=1` 时助手进程后台线程读 stdin；父进程退出关闭管道 → 助手进程 `exit(0)`，不留孤儿。应用主窗口销毁时 `agent_process::stop` 先 kill + wait 子进程；助手按需启动（未配置模型时不启动）。
- 配置变化：`agent_settings_set` 停掉旧进程；提供方 / Base URL / 模型变化时同时清理 `<dataDir>/agent/sessions/` 与 `meta.agent_session`；只换 API Key 保留会话。清空对话停进程、删 `<dataDir>/agent/sessions/`（仅会话，保留日志与助手浏览器配置）、清 `meta.agent_session`。S13 起 `agent_tools_set` 切换工具开关也会停进程以按新清单重新注册工具（保留会话）。
- 安全：工具网关与助手回环接口都只监听 `127.0.0.1` 随机端口，每次启动生成新的 64 位十六进制 Token，所有请求校验 `Authorization: Bearer`；模型 API Key 只经子进程环境变量传入，不落日志。

### 18.3 助手进程（`crates/chronote-agent`）

| 模块 | 职责 |
| --- | --- |
| `main.rs` | 读配置 → 绑回环端口并打印握手 → `App::new()` + `Front`（terminal/headless）+ `RigHome(<dataDir>/agent/rig)` + `HeadlessPlugins + RigHarnessPlugins` + `ChronoteAgentPlugin`；移除 `ExitWhenUnread`、spawn `KeepRunning`、`rig_harness::run(app)` |
| `config.rs` | 环境变量解析与校验（网关必须 loopback、Token ≥16、Base URL http/https）；`build_models`：Anthropic 用 `ConnectOptions`（自定义模型补 `max_output_tokens = 4096`）；OpenAI 兼容用自定义 `Provide` 闭包强制 `OpenAIConfig::with_route(Route::Chat)` + 用户 Base URL（保持 `/chat/completions`，不默认切 Responses API），自定义模型插入 `ModelSpec::new(provider_id, model).with_tools(true)` |
| `remote_tools.rs` | `GET /tools` 拉清单并校验对象 schema；每个工具用 `DynamicTool::new(...).with_annotations(read_only)` + `WorldToolsExt::spawn_tool` 注册；工具回调经 `rig_harness::prelude::blocking` 同步调用应用壳 `POST /tool`（600 秒超时覆盖高危确认等待）；工具结果摘要 `tool_preview` |
| `runtime.rs` | `ChronoteAgentPlugin`：共享 HTTP 队列与 `Wake` 唤醒；在 `SessionPlugin::finish` 恢复会话前（Plugin::build）原地注入 `Models` 与 `SessionStore(DirStore)`，确保恢复后的助手可重新连上模型；`CompactionPlugin` + `EffectLogPlugin`；`Startup`：注册工具、确保 `AgentId("chronote-assistant")` 存在（恢复或 `spawn_root`）、插入 `SystemPrompt` / `ToolAccess::all()` 并 `connect_agent`；`Update`（`AgentLoop` 前）：排空 `/say` 队列触发 `Deliver(Incoming, Steer, literal)`、刷新日期；`Update`（`AgentLoop` 后）：把 `StreamDelta::Text` 推成 `delta` 事件、`ToolRequest` 新增推 `调用工具：<名>` 活动；`PostUpdate`：收集工具 `Outcome` 结果摘要、扫描会话新增 assistant 文本、以 `Added<Settled>` + `TurnOutcome` 收尾并回传展示条目 |
| `bridge.rs` | `tiny_http` 回环服务（`/say` 最大 8,000 字、600 秒等待、`/health`）；`HttpShared` 队列 + `Wake`；`EventSink` 后台线程把 `activity` / `delta` POST 回应用壳 `/event` |
| `prompt.rs` | 系统提示：角色、当天本地日期、先查再改、修改前确认对象、修改后验证、相对日期换算、并行只读、拒绝不重试、含糊先澄清、简洁纯文本；日期跨天由 `refresh_prompt_date` 更新 |

- 会话恢复：预插入 `SessionStore(Arc<DirStore>)` 后 rig-harness `SessionPlugin::finish` 走 `open_session`，恢复 `chronote-assistant` 的 `Conversation`；`setup_agent` 按 `AgentId` 找实体并重注提示 / 工具授权 / 模型连接。工具定义与提示词不依赖会话保存值。
- 回合收尾：`finalize_turn` 将 `TurnOutcome::Answered`（补漏最终文本）、`Failed(why)`（错误条目）、`Stopped` 转成展示条目 `{role,text,tool_name?}` 经 `/say` 返回；应用壳再追加到 `meta.agent_session`，沿用现有 `AgentUiState` 契约。

### 18.4 应用壳（Tauri）

- `agent_process.rs`：工具网关（`tiny_http`，127.0.0.1 随机端口；`GET /tools` 序列化 `visible_tool_defs(&state)` + `is_read_only`（S13 起按联网 / 浏览器开关过滤）；`POST /tool` 调用 `execute_tool(app, name, args, "assistant")`；`POST /event` 把 `activity` 映射为既有 `agent-activity`，并广播 `agent-stream`）；子进程托管（`ensure_started` 复用存活进程、20 秒握手超时、失败清理；Windows `CREATE_NO_WINDOW` 无控制台窗口；stdout 排空）；`send_message`（POST `/say`，600 秒超时）；`stop` / `clear_sessions` / `restart_on_settings_changed`。
- `agent.rs`：删除旧的 8 轮工具循环与模型调用循环（`agent_test_connection` 仍直接发最小探针）；`agent_send_message` 校验后调 `agent_process::send_message`，把返回条目与用户消息追加到 `meta.agent_session` 并返回状态；配置 / 清空命令负责停进程与会话清理。`State` 增加 `agent: Mutex<AgentRuntime>`；`lib.rs` setup 调 `agent_process::init`，主窗口销毁时 `stop`。
- 前端 `AgentPage.tsx`：监听 `agent-stream` 的 `delta` 累计临时回复气泡 `[data-role="assistant-stream"]`；收到 `调用工具：…` 活动时清空增量缓冲；回合结束 / 出错在 `finally` 清空；其余消息 / 工具轨迹 / 确认卡片 / 契约不变。
- 打包：`src-tauri/build.rs` 在缺少 `src-tauri/binaries/chronote-agent.exe` 时尝试从 target 的 release/debug 拷贝（仅 warning，不阻断普通编译）；`src-tauri/tauri.bundle.conf.json` 把 `binaries/chronote-agent.exe` 作为资源装到安装目录根；`tauri.conf.json` 主配置不动。`.gitignore` 忽略 `src-tauri/binaries/`。

### 18.5 构建、CI 与发布

- `rust-toolchain.toml` 固定 `channel = "1.98.1"` + clippy / rustfmt；CI 与 Release workflow 的 `dtolnay/rust-toolchain` 同步 1.98.1。
- CI：clippy / test 覆盖整个 workspace（含 `chronote-agent` 8 项单测）；构建步骤先 `cargo build -p chronote-agent --jobs 2` 再 `cargo build -p chronote --features custom-protocol --jobs 2`。
- Release workflow：签名 NSIS 构建前先 `cargo build --release -p chronote-agent --jobs 2`，用 `cargo metadata` 取 target 目录把 `chronote-agent.exe` 拷到 `src-tauri/binaries/`，再 `npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches --config src-tauri/tauri.bundle.conf.json`；安装包包含 `chronote.exe` + `chronote-agent.exe`。
- 本地调试：`cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2`（或分别构建；两个 exe 同目录）；只构建 `chronote` 时助手进程缺失会在发送消息时返回明确错误并提示构建 `chronote-agent`。

### 18.6 测试与未验

- Rust 单测：`chronote-agent` 8 项（提示词、配置 / 回环校验 / 模型引用 / 模型连接、工具摘要、流式文本拼接 / 截断）；`chronote` 8 项（含 `AgentEntry` 解析）；全 workspace **130 通过 + 1 忽略**。
- 前端单测：**60 项**通过（含并发设置窗口测试 1 项；S11 未新增前端单测，流式由真机 E2E 覆盖）。
- 真机 E2E（debug exe + 临时 `CHRONOTE_DATA_DIR` + mock OpenAI SSE 模型端点；WebView2 CDP）：**21 / 21 断言通过**——设置保存、进入助手页、`create_task` 流式回复（临时流式气泡出现）、工具轨迹、SQLite 中任务与计划日期、22 工具清单、`trash_task` 主窗口确认卡片 → 允许、回收站软删、展示记录与 rig `DirStore` 落盘、重启应用后展示与模型上下文均恢复、经界面「清空对话」清空展示并停进程 / 删会话目录。另独立验证 Anthropic mock SSE（`/v1/messages`、`x-api-key`、`anthropic-version`、tool_use 输入流）通过。
- 未验：真实厂商模型端点（OpenAI / Anthropic）在线调用、上下文压缩在长对话真机上的触发、效果日志内容抽查、真实 NSIS 安装包安装后助手进程随包运行；见 `docs/reports/S11-harness-runtime.md`。

## 19. S12 扩展：笔记历史版本（2026-12-20，所有者要求）

> 所有者希望增加「笔记的版本管理相关的功能」。S12 不改变原有需求文档，为笔记增加自动历史版本（保存前旧内容）、查看 / 预览 / 恢复与备份支持；追加在 S11 之后，与现有页面与数据不变量兼容。

### 19.1 数据模型与迁移（schema v2）

- 新增表（`crates/chronote-storage/src/schema.rs`）：

```sql
CREATE TABLE note_revisions (
  id         TEXT PRIMARY KEY,                 -- UUID v7
  note_id    TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  title      TEXT NOT NULL DEFAULT '',
  body       TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL                     -- 这一版当时写入的时间（UTC RFC 3339 毫秒 Z）
);
CREATE INDEX note_revisions_by_note ON note_revisions(note_id, created_at DESC, id DESC);
```

- `SCHEMA_VERSION` 由 `"1"` 升为 `"2"`。`Db::open` 遇到 `"1"` 时在单个 `BEGIN IMMEDIATE` 事务里建 `note_revisions` 表与索引并把 `meta.schema_version` 改为 `"2"`（不丢原数据）；遇到未知版本（如 `"3"`）仍拒绝打开且不改写。
- 当前笔记内容只存在 `notes` 表（不重复保存）；历史版本保存的是**某次保存之前的**标题与正文。上限 `NOTE_REVISIONS_MAX = 50`（`chronote-core/src/limits.rs`）。
- 领域类型（`chronote-core/src/note.rs`）：`NoteRevision { id, note_id, title, body, created_at }`、`NoteRevisionSummary { id, note_id, title, created_at, excerpt, chars }`；摘要在存储层由正文折叠空白、最多 40 标量（超长加 `…`）与 Unicode 标量数生成。

### 19.2 写入时机、恢复与清理语义

- `Db::update_note`：编辑确有变化（`changed`）且旧内容不是「标题与正文去掉首尾空白后都为空」时，先在**同一事务**内把旧内容以 `created_at = 旧 updated_at` 记入 `note_revisions`，再更新 `notes` 并裁剪到该笔记最新 50 条（`ORDER BY created_at DESC, id DESC`）。内容未变的自动保存空转不产生版本、不写事务；新建空白笔记的首次写入不记空白版本。
- `Db::restore_note_revision(note_id, revision_id, now)`：先在事务内把**当前**笔记内容记入历史（同样跳过空白），再把笔记更新为该版本内容（`updated_at = now`）；若当前内容已与目标版本完全相同，则为空转（`changed = false`，不新增历史、不改 `updated_at`）。因此恢复可撤销、可反复恢复。
- 查询语义：`list_note_revisions`（时间倒序摘要）、`get_note_revision` 仅对未在回收站的笔记开放；回收站内或不存在返回 `NotFound`。`trash_note` 不改历史；`purge_note` 由外键 `ON DELETE CASCADE` 清理该笔记的历史版本。
- 界面预览复用 `chronote-markdown` 受限渲染（`note_preview` 命令），不引入新的 Markdown 路径。

### 19.3 接口与工具

- IPC 命令（`src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`）：
  - `note_revisions(note_id) -> Vec<NoteRevisionSummary>`；
  - `note_revision_get(note_id, revision_id) -> NoteRevision`；
  - `note_revision_restore(note_id, revision_id) -> Note`（经 `run_snapshot_write` 单事务并重建快照、广播 `workspace-changed`）。
- 契约：`fixtures/contract/note_revision.json`、`fixtures/contract/note_revision_summary.json` 由 `chronote-core/tests/contract.rs` 生成；`ui/src/shared/contract.ts` 与 `ui/tests/unit/contract.test.mjs` 镜像并校验。
- 共享工具层新增 3 个（S12 起共 25 个）：`list_note_revisions`（只读）、`get_note_revision`（只读）、`restore_note_revision`（直接写入，低风险可逆）。说明见 `docs/agent-integration.md` §3。
- 备份格式升级到 **version 2**（`crates/chronote-storage/src/backup.rs`）：
  - `BackupCounts` 增加 `note_revisions`（`#[serde(default)]`，读取 v1 备份时补 0）；`BackupData` 末尾增加 `note_revisions`（`#[serde(default, skip_serializing_if = "Vec::is_empty")]`）。空列表不写入 JSON，因此**不含历史版本的 v1 备份校验和与旧格式兼容**；v1 备份若无该字段可正常恢复，若 v1 文件携带非空 `note_revisions` 则拒绝（「旧版本备份的数据里不应包含历史版本」）。
  - 规范化排序 `(note_id, created_at, id)`；检查形状（id 非空、标题 / 正文长度与首尾空白、时间戳格式、`note_id` 必须指向备份里的笔记）、重复 id、悬空引用；`load_backup` 接受版本 `1..=2`，其它版本拒绝。
  - 恢复事务顺序：清空 `task_note_links` → `note_revisions` → `notes` → `tasks`，写入 `tasks` → `notes` → `note_revisions` → `task_note_links`（满足外键）。
- UI（见 `docs/ui-design-v0.3.md` S12 节）：笔记工具栏「历史版本」按钮（`i-history`）；`SheetModel.wide` 宽弹层 `sheet--wide`（`min(760px, 100% - 40px)`）；`NoteHistoryBody` 左列表（时间倒序，默认选最新）+ 右预览；「恢复此版本」前先 `flushNote()` 保存未保存草稿（失败则中止）；恢复成功后递增 `noteVerRef`、同步编辑器 / 摘要 / 列表并提示「恢复前的内容已自动保存为历史版本，可随时再次恢复」；空态说明最多保留 50 个版本。备份 / 恢复确认框数量列表增加「历史版本 N 个」。

### 19.4 测试与验证

- `chronote-storage`：新增 `revisions_test.rs` 5 项（保存留旧版 / 空转与空白不记、恢复可逆且幂等、跨笔记与回收站 / 永久删除级联、50 条上限裁剪、v1→v2 迁移与未知 v3 拒绝）；`backup_test.rs` 增加 3 项（备份包含并恢复历史版本、v1 空备份可恢复且带历史版本的 v1 被拒、非法 / 悬空 / 重复历史版本被拒），并更新 `BackupCounts` 与版本断言；`snapshot_test` / `locking_test` schema 版本断言改为 `"2"`。`chronote-storage` 共 **55 通过 + 1 忽略**。
- `chronote-core` contract 夹具 2 项；`src-tauri` 工具定义数从 22 更新到 25（S13 后 33）。
- 全 workspace：**149 通过 + 1 忽略**；前端 `npm --prefix ui run check` **62 项通过**；`cargo fmt --check`、`cargo clippy -D warnings`、`bash scripts/structure-guards.sh`、`npm --prefix ui run build` 通过。
- 真机 E2E（见 `docs/reports/S12-note-revisions.md`）：历史版本入口 / 列表顺序 / 预览切换 / 恢复 / 提示 / 新历史 / 备份计数 / 备份恢复链路在 debug exe + WebView2 CDP 中通过（包含在 S12/S13 Mock 走查 51 / 51 断言内）。
- 未验：S12 在 release 安装包中的复测、超长正文（100,000 标量）× 50 版的容量 / 性能、历史版本弹层在窄窗口（820×560）下的实际布局走查。

## 20. S13 扩展：联网搜索、网页读取与本机浏览器（2026-12-20，所有者要求）

> 所有者希望「增加联网搜索，或者直接操作本机浏览器的能力」（背景：内置助手曾回复没有联网 / 搜索能力）。S13 在共享工具层新增 8 个工具，并在 设置 → 助手 增加可关闭的「联网与浏览器」开关；所有网络与浏览器控制都在 Rust 侧，`ui/src` 仍保持零网络。

### 20.1 工具、设置开关与可见性

- 新增模块 `src-tauri/src/web.rs`（约 1,000 行）：`web_search`、`web_fetch` 与 `browser_*` 的运行态与实现；`AppState` 新增 `web: Mutex<WebRuntime>`；主窗口销毁时 `web::shutdown` 关闭助手专用浏览器。
- 工具（S13 起共 **33** 个）：
  - 只读（11）：原有 7 + `list_note_revisions` / `get_note_revision` + `web_search` / `web_fetch`；
  - 直接写入（12）：原有 11 + `restore_note_revision`；
  - 本机浏览器（6，`is_read_only = false`，直接执行、无需确认）：`browser_navigate`、`browser_snapshot`、`browser_click`、`browser_type`、`browser_scroll`、`browser_close`；
  - 高风险（4）：`trash_task` / `trash_note` / `purge_task` / `purge_note`（确认卡片不变）。
- 开关（`meta` 表，默认开）：`agent_web_enabled`、`agent_browser_enabled`（`"1"` / `"0"`；缺省视为 `"1"`）。命令 `agent_tools_set(web_enabled, browser_enabled)` 写入后：若关闭浏览器则 `web::close_browser` 立即结束专用实例；`agent_process::restart_on_settings_changed(false)` 停掉旧助手进程（会话保留），下次发送消息时重新拉取工具清单；广播 `agent-settings-changed`。
- `AgentSettingsView` 增加 `web_enabled`、`browser_enabled`、`browser_available`（检测到的本机浏览器名，未找到为 `null`）；TS 镜像 `AgentSettings` 与契约测试同步。
- 可见性：`tools::visible_tool_defs(state)` 按开关过滤 `tool_defs()`，助手工具网关 `GET /tools` 与 MCP `tools/list` 都使用它；`tools::execute_tool` 在分发前再次检查开关，已关闭的联网 / 浏览器工具返回明确错误（即使客户端绕过清单直接调用）。
- 系统提示（`crates/chronote-agent/src/prompt.rs`）新增规则 10 / 11：需要最新信息或外部资料时用 `web_search` / `web_fetch` 并附来源、不把摘要当全文、不编造结果、工具不在清单时如实说明；需要网页交互时按 `browser_navigate → browser_snapshot → browser_click/type/scroll → browser_close` 操作，并知晓浏览器是独立实例、看不到用户日常浏览器。

### 20.2 `web_search`

- 端点：`https://www.bing.com/search?q=<query>&setlang=zh-cn&mkt=zh-CN&count=<n>`；免密钥；请求使用 `reqwest::blocking::Client` 默认代理策略（跟随系统 / 环境代理，**不** `.no_proxy()`），UA 为桌面浏览器 UA，超时连接 10 秒 / 总 25 秒。调试构建（`#[cfg(debug_assertions)]`）可由 `CHRONOTE_WEB_SEARCH_ENDPOINT` 指向本地 mock；发布构建固定必应。
- 解析：以 `<li ... class="... b_algo ...">` 切块，取 `<h2><a href="...">标题</a>` 与第一段 `<p>` 摘要；HTML 实体解码（命名 + 十进制 / 十六进制数字实体）；`bing.com/ck/a?u=a1<base64url>` 跳转链接按 URL-safe Base64（无填充）解码出真实 http/https 地址；仅保留 http/https、去重、最多 `count`（1–10，默认 5）。`query` 去首尾空白、最多 300 字符。
- 返回：`{ query, source: "Bing", count, results: [{ title, url, snippet }], note }`；无结果时 `note` 提示换关键词或页面结构变化。标题 / 摘要分别截断到 160 / 400 字符。

### 20.3 `web_fetch`（SSRF 守卫与正文提取）

- 守卫 `validate_public_target`：只允许 `http` / `https`；拒绝带用户名 / 密码的 URL；只允许默认端口或 80 / 443（统一写为 80 / 443 显式端口）；`localhost` / `*.localhost` / `*.local` / `*.internal` 直接拒绝；对域名调用 `ToSocketAddrs` 解析并要求**每一个**地址都是公网地址（拒绝 IPv4 私网、回环、链路本地、组播、未指定、广播、文档、`0.0.0.0/8`、CGNAT `100.64/10`、`192.0.0.0/24`、`198.18/15` 以及 IPv6 回环 / 未指定 / 组播 / ULA / 链路本地 / 文档 / IPv4-mapped 私网）。校验返回第一个地址，构造 `reqwest` 客户端时用 `.resolve(host, addr)` 固定连接目标（DNS pin）。
- 请求与重定向：`redirect::Policy::none()`，手动处理 3xx：最多 5 次跳转，每次用 `current.join(location)` 并重新 `validate_public_target` + 重新 pin；超限或非法目标直接报错；非 2xx 返回 `网页返回 HTTP <code>`。响应读取最多 `2 MB + 1` 字节，超出截断并标记 `truncated = true`。Content-Type 仅接受空 / `text/html` / `application/xhtml+xml` / `text/plain`，其它类型拒绝。
- 编码与提取：优先 Content-Type `charset=`，否则扫描前 4 KB 的 `charset=` 元信息，经 `encoding_rs` 解码，无法识别回退 UTF-8 有损。HTML 去 `script/style/noscript/svg/template` 与注释，块级标签转换行，其余标签去掉且不插入空格（避免 CJK 内联标签被拆开），实体解码，逐行折叠空白；提取 `<title>`；纯文本直接规整。正文按 `max_chars`（500–20000，默认 8000）截断并给出 `chars`（总字符数）与 `truncated`。无正文时 `note` 建议改用 `browser_*`。
- 返回：`{ url（最终地址）, title, text, chars, truncated, note? }`。

### 20.4 本机浏览器（`browser_*`，CDP over loopback）

- 发现浏览器：调试环境变量 `CHRONOTE_BROWSER_PATH`（文件存在即用）→ `ProgramFiles(x86)\Microsoft\Edge\Application\msedge.exe` → `ProgramFiles\Microsoft\Edge...` → `ProgramFiles\Google\Chrome\Application\chrome.exe` → `LOCALAPPDATA` 下同样路径；返回引擎名（`Microsoft Edge` / `Google Chrome`）。未找到时设置页显示不可用、工具返回「未找到本机 Microsoft Edge 或 Google Chrome」。
- 启动：绑定 `127.0.0.1:0` 取空闲端口；配置目录 `<dataDir>/agent/browser-profile`（专用，不复用用户日常配置）；参数 `--remote-debugging-port=<port> --user-data-dir=<profile> --no-first-run --no-default-browser-check --disable-extensions --disable-sync --disable-default-apps --disable-background-networking --disable-component-update --disable-popup-blocking --remote-allow-origins=* --window-size=1280,900 about:blank`；Windows `CREATE_NO_WINDOW`（不弹控制台；浏览器窗口照常可见）。调试构建 `CHRONOTE_BROWSER_HEADLESS=1` 追加 `--headless=new --disable-gpu`。等待 `GET http://127.0.0.1:<port>/json/version` 成功（25 秒超时；子进程提前退出报错并清理）。
- 回环客户端（`/json/version`、`/json/list`、`/json/new`）显式 `.no_proxy()`；CDP WebSocket 使用 `tungstenite::connect`（无 TLS，仅本机回环），读写超时 12 秒，JSON 指令递增 id 并忽略事件帧；全部页面动作经 `Runtime.evaluate`（`returnByValue`、`awaitPromise`）执行内联 JS。
- 页面目标：优先使用 `session.target_id`，否则第一个 `type=page`；没有页面时 `PUT /json/new?about:blank`。点击 / 提交若发现新页面目标则切换 `target_id`（`new_tab: true`），后续快照 / 操作作用于新标签页。
- 工具行为：
  - `browser_navigate(url)`：只接受 http/https 且带主机名；`Page.enable` + `Page.navigate`；等待文档 `readyState=complete` 且地址变化（同地址刷新最多多等约 0.6 秒，总 25 秒）；返回 `url/title/text_excerpt`（1500 字内）与 `note`。
  - `browser_snapshot`：`SNAPSHOT_JS` 清理旧 `data-chronote-idx`，收集可见（宽高 > 0、非 hidden/display:none、opacity ≠ 0、未 disabled）的 `a[href], button, input, textarea, select, [role=button], [role=link], [contenteditable=true]`，最多 120 个，编号从 1 开始并写入属性；每行格式 `[n] 类型 "名称" [-> 链接]`；附 `title/url/text`（5000 字内）。
  - `browser_click(index)`：按 `data-chronote-idx` 查找并 `scrollIntoView({block:"center"})`、聚焦、`click()`；不存在时报错提示重新快照；等待 700 ms 并识别新标签页，否则等 `readyState=complete`（8 秒）后返回 `clicked/element/url/title`。
  - `browser_type(index, text, submit)`：仅 input / textarea / contenteditable；使用原生 value setter + `input` / `change` 事件（React 等受控组件可感知）；`text` 最多 2000 字；`submit=true` 时 input 走 `form.requestSubmit()`、其它派发 Enter 键盘事件；等待并识别新标签页或等待 12 秒加载。
  - `browser_scroll(direction, pages)`：`up/down`，`pages` 1–5（默认 1），按 `window.innerHeight * 0.85 * pages` 滚动，返回 `scroll_y/scroll_height`。
  - `browser_close`：`taskkill /PID <pid> /T /F` + `kill` + `wait`，返回 `{closed, note}`；无实例时 `closed=false`。
- 并发与回收：`AppState.web` 互斥锁串行化浏览器操作；`WebRuntime::drop` 与主窗口销毁 `web::shutdown` 回收子进程；关闭浏览器开关 / 退出应用都会关闭专用浏览器。
- 已验证修正：`remove_agent_sessions` 现在只删除 `<dataDir>/agent/sessions/`（不再删整个 `agent/`），并在 Windows 句柄晚释放时最多重试 8 × 100 ms；避免误删助手浏览器配置目录与日志，并修复清空对话偶发失败的锁文件问题。

### 20.5 安全边界、依赖与测试

- 依赖（根 `[workspace.dependencies]` 唯一声明）：`regex = "1"`、`encoding_rs = "0.8"`、`tungstenite = "0.29"`、`base64 = "0.22"`；`src-tauri` 以 `{ workspace = true }` 引用。外联 `web_search` / `web_fetch` 使用 reqwest 默认系统代理；回环客户端全部 `.no_proxy()`。
- `ui/src` 仍零网络；浏览器 DOM / 页面内容只在 Rust 侧经 CDP 读取；API Key 不经联网工具传递；网络工具随助手配置触发，默认开、可分别关闭；关闭后网关 / MCP 清单与执行层双重生效。
- 单元测试：`src-tauri/src/web.rs` 7 项（HTML→文本 / 标题 / 实体、数字 / 未知实体、必应结果解析 / ck 链接解码 / 去重 / limit、本机与私网地址守卫、浏览器 URL 校验、结果链接规范化）；`tools::tests` 工具数更新为 33 并校验全部名称；`chronote-agent` prompt 测试包含 `web_search` / `browser_navigate`。全 workspace **149 通过 + 1 忽略**；前端 **62 项**；fmt / clippy / 结构守卫 / UI 构建通过。
- 真机 E2E（见 `docs/reports/S13-web-browser.md`）：Mock 走查 **51 / 51**（含设置卡片与开关、MCP 33→31→25→33、web_search / web_fetch 守卫与正文、完整浏览器表单填写 / 提交 / 滚动 / 点击、mock 模型流式工具调用与关闭后隐藏工具）；真实必应 + 公网网页 **4 / 4**；可见窗口模式 **5 / 5**（Edge 窗口标题匹配页面标题）。未验：真实模型端点与实时必应联调、复杂单页应用 / 登录 / CAPTCHA / 文件下载上传、release 安装包 S13 复测、窄窗口设置页走查（Chrome 路径与 target=_blank 新标签页切换已于 2026-12-21 补验，见 §20.6 与 S13 报告 §6）。

### 20.6 验证补记：Chrome 路径与新标签页切换（2026-12-21）

- 用 debug 0.2.2 双 exe、临时数据目录、`CHRONOTE_BROWSER_PATH` 指向本机 Google Chrome 159.0.8154.60，补验此前未覆盖的两条路径：
  - **Chrome CDP 兼容**：`browser_navigate` / `browser_snapshot` / `browser_close` 在 Chrome 上正常工作，可见窗口标题为 `新标签页测试首页 - Google Chrome` / `结果页 - Google Chrome`；设置视图 `browser_available` 显示「本机浏览器」（环境变量指定路径的显示名）。
  - **新标签页自动切换**：点击 `target="_blank"` 链接返回 `new_tab=true`，后续 `browser_snapshot` 已作用于新标签页（标题「第二页」、地址 `/page2`）；`browser_type(submit=true)` 提交 `target="_blank"` 表单同样返回 `new_tab=true` 并切换到「结果页」，正文含提交的关键词。
- 结果：**13 / 13 断言通过**，0 未捕获异常 / `console.error`；详见 `docs/reports/S13-web-browser.md` §6。release 安装版（Actions 构建）未单独复测 Chrome 路径（同一份 `web.rs` 代码）。

## 21. 性能优化 P0～P6（2026-12-21，所有者批准）

方案见 `docs/performance-optimization-plan.md`（含 §15 评审修订）；实施记录、数据与未验项见 `docs/reports/perf-optimization-2026-12-21.md`。本节只记落地后的设计约束。

### 21.1 存储层：派生缓存与一致性

- `Db` 增加两个进程内派生缓存（`RefCell`，随 `Db` 生命周期，不落盘）：`note_excerpts`（`note_id → 摘录`）与 `revision_summaries`（`revision_id → 摘要`，1,000 条 LRU）。它们只是 `chronote-core` 投影函数结果的缓存：写路径（`create_note` / `update_note` / `restore_note_revision`）在事务提交后同步更新，`purge_note` 移除，`backup_restore` / `seed_perf_data` 清空；读路径只为缓存缺失的行查询正文。
- 一致性：摘录 / 摘要随快照一起被读取，所以 `view_notes`、`list_notes`（Agent）持有 DB 锁直到快照读取完成；写路径仍是「DB 锁 → `BEGIN IMMEDIATE` → 提交 → 重建 / 替换快照」。缓存损坏的最坏结果是摘录短暂过期，下一次保存或恢复即自愈。
- 空转检测：任务写方法新增 `TaskSaveOutcome { task, changed }`（`update_task_outcome` / `set_task_status_outcome` / `set_task_date_outcome` / `trash_task_outcome` / `restore_task_outcome`；旧方法委托并保持兼容）。应用壳与工具网关只在 `changed` 时重建快照并广播 `workspace-changed`；`link_task_note` 以 `LinkOutcome::Linked` 判断 dirty。

### 21.2 查询：搜索请求整形

- UI 搜索经 `NoteSearchScheduler`（150 ms 尾沿防抖、单在途、`runNow`、可取消）；`App.applyNotesQuery` 立即递增序号使旧响应失效；IME 组合期间不发起查询。语义不变：仍是全量 `LIKE` 搜索。
- `note_search` / `note_preview` 命令为 `async + spawn_blocking`，SQL 与 Markdown 渲染不占主线程。
- `search_notes_limited(query, limit)`：同一读事务返回准确 `total` 与至多 L 条片段，供 Agent `list_notes` 使用；UI 全量搜索不用它。

### 21.3 前端：编辑、列表与流式

- 笔记正文 `textarea` 用 CSS `field-sizing: content` 原生自适应高度（每次输入一次布局）；不支持时回退到 rAF 内量 `scrollHeight`。字符数 `useMemo`。
- 笔记列表虚拟化：超过 120 行时只挂载视口 ± 10 行（行高 66 px，上下占位撑起滚动高度），`aria-posinset` / `aria-setsize` 保持完整列表语义；方向键越过已挂载窗口时先扩展窗口再聚焦。查询变化回到顶部，行数变化不重置滚动位置。默认列表按 `id + 展示字段` 复用未变的行对象（`notes/listRows.ts`）。
- 助手流式：`chronote-agent` 的 `EventSink` 把文字增量按 30 ms / 8 KiB 合并，活动 / 工具事件作为屏障先冲刷；`AgentPage` 把增量写入 ref、每帧最多提交一次 React 状态。**未实现**（证据门控，未观测到对应问题）：`turn_id` / `segment_id` / 递增 `seq` 的迟到片段校验、有界事件缓冲与降级 UI 标记、网关 `/event` 有限处理通道。
- **字体约束（最重要）**：`Noto Sans SC` 必须保持**单个字体文件**（`ui/public/fonts/NotoSansSC-common.woff2`，由 `scripts/gen-fonts-noto.py` 子集化），`@font-face` 不带 `unicode-range`。按字频切成多个 unicode-range 子集会让自然中文每隔几个字切换字体，Blink 行布局代价 ≈ 行数 × 字体运行段数，几万字的长段落 / 预览呈超线性变慢（9 万字预览一次布局 ~750 ms；单文件 ~10–60 ms）。改字体版本走 `node scripts/gen-fonts.mjs --regen-noto`。

### 21.4 备份与恢复的锁边界

- `Db::capture_backup()` 在 DB 锁内读取一致数据并返回 `BackupCapture`；`BackupCapture::write()` 在锁外序列化、计算 SHA-256、原子写文件。`commands::backup_create` 据此把文件 I/O 移出 DB 锁，再用短锁写 `last_backup_at`。
- `AppState.backup_epoch`：`backup_restore` 在开始与成功后递增；仍在进行的旧备份结束后若 epoch 已变化，不覆盖 `last_backup_at`。恢复前备份文件写入仍在锁内（低频维护操作，未再拆）。
- 备份格式（v1 / v2）、校验和与事务替换语义不变。

### 21.5 性能预算复核（release，本机）

| 指标 | 预算 | 结果 |
| --- | --- | --- |
| 快照重建 | ≤20 ms | 11.73 ms |
| 笔记搜索 SQL | ≤100 ms | 77.91 ms |
| 输入到绘制（10 万字） | ≤50 ms | 41–48 ms |
| 搜索（含防抖） | ≤300 ms | 265 ms |
| 历史版本列表暖打开 | ≤100 ms | 9–11 ms |
| 历史版本完整预览绘制（9 万字） | 记录值（计划冷打开拟议 ≤200 ms） | 85–124 ms |
| 页面切换 | ≤300 ms | 59 ms（中位 15 ms） |

未触发因此未实施：增量快照、FTS5、历史摘要持久化、CodeMirror / 结构化编辑器、P4-B generation / 刷新协调。FTS5 在更大笔记数量下的距离见 §25.5 的搜索数据量探针。
## 22. 助手联网能力的会话一致性、笔记默认预览（2026-12-22，所有者要求）

### 22.1 现象与根因

- 现象：已安装的 v0.2.3 上，助手在一段 12/20 开始的对话里再次被要求「从网上搜索」，回答「我现在确实没有联网能力……没有 web_search、web_fetch 或浏览器」（对话开始时版本尚无 S13）。
- 取证（只读真实数据目录的日志，不改任何文件）：`agent/agent.log` 显示本次进程「已注册 33 个工具」；`agent/sessions/files/effects.jsonl` 里 12/22 07:06 那次模型请求的 `tools` 确含 `web_search`、`web_fetch` 与 6 个 `browser_*`（完整历史，8,691 输入 token）；`logs/chronote-assistant.jsonl` 里该回复的 reasoning 是「The user repeats the request. I still have no web search tool in my tool list」。
- 结论：应用侧下发无误；模型没有核对本次请求的工具清单，而是沿用了旧对话里「我没有联网能力」的自我描述。原提示词第 10 条以「如果联网工具不在工具列表里，如实说明当前未开启」收尾，恰好给了模型一个现成的拒绝模板。

### 22.2 修复（`chronote-agent`）

1. **能力感知的系统提示词**（`prompt::build_system_prompt(today, Capabilities)`）：开头声明「你能做什么以本次请求附带的工具清单为准，不以对话历史里你自己说过的话为准。当前可用：…」；`Capabilities { web, browser }` 由本次注册的工具名推断。联网可用时第 10 条写明「不要在工具清单里有 web_search 时说自己没有联网能力——即使在更早的对话里曾经说过，那也已经过时」；只有未开启时才说明未开启并提示到 设置 → 助手 打开。浏览器规则同理。
2. **工具清单变化提示**（`prompt::capability_notice`）：进程启动时把注册的工具名与 `<dataDir>/agent/tools-seen.txt`（会话「已见过」的清单，一行一个工具名）比较。恢复出的旧会话有消息且清单不同（应用升级、开关变化、或记录不存在）时，在下一条用户消息之前以 plugin 作者、`DeliveryMode::Inform` 投递一条提示；模型看到 `[Output of plugin chronote, not the user's words] 你的可用工具刚刚增加：web_search……现已过时……`。rig 的适配器会把它与紧随的用户消息合并成同一条 user 消息的两个文本块，顺序不变。没有旧会话或清单未变时直接写入记录；读取清单失败（0 个工具）时既不写记录也不提示。清空对话由应用壳一并删除该记录（`remove_agent_sessions`）。
3. **否认联网的兜底纠正**：回合结束且联网工具可用、本回合未调用 `web_*`、最终回答开头 200 字命中否认句式（`prompt::denies_web_access`：没有联网 / 无法搜索 / cannot search the web ……）时，把这一回合的模型回答搁置，投递 `WEB_CORRECTION`（Steer）再跑一回合；每条用户消息最多纠正一次。纠正成功后最终展示记录只含工具轨迹与更正后的回答（错误回答被丢弃）；纠正回合失败则把搁置的回答放回去。助手页收到「重新回答：」活动事件时清掉已流式显示的错误草稿。

约束：否认检测覆盖中英文常见句式，是启发式；用户让模型在开头转述这句话会误判，后果只是多重跑一回合。

### 22.3 验证

见 `docs/reports/S13-web-browser.md` §7：`chronote-agent` 单测 9 → 14 项；mock 模型 e2e 21 / 21；真实必应 3 / 3。未验：所有者所用真实模型在提示与纠正后的实际表现。

### 22.4 笔记默认进预览

- `App.loadNote(id, focus)`：`focus !== null`（任务详情「新建笔记」后聚焦正文）或正文为空 → 编辑；否则预览并立即 `requestPreview`。覆盖列表点选、任务详情关联笔记、回顾页笔记三个入口；新建笔记（列表栏 / 空状态）仍直接进编辑。
- `restoreNoteRevision` 保持 `noteRef.current.mode`，预览模式下重新渲染恢复后的正文。
- 空正文手动切到预览时显示 `.note-preview-empty` 提示。界面规则见 ui-design v0.3 §7.4 / S15。

### 22.5 助手回合里的实时对话（2026-12-22，所有者反馈）

- **现象**：给助手发消息后，一开始看不到自己发的那条；工具调用时有时无；最后所有内容一次性出现。所有者判断「交互肯定有问题」，要求系统分析。
- **分析**：事件管线本身不慢（mock 流式模型实测：模型吐字到界面 60–70 ms，工具行在模型流结束后 8 ms）。问题全在界面模型：`AgentPage` 只在 `agent_send_message` 返回（整轮结束）后才用后端状态重绘对话，回合里只显示「一段流式草稿 + 一行活动文字」——用户消息不在其中；v0.2.4 又让工具调用开始时清空草稿（当时以为它不属于最终回答），于是已流出的文字随每次工具调用消失。
- **修复**（`ui/src/agent/liveTranscript.ts` + `AgentPage.tsx`）：回合里维护一份实时条目，按事件顺序入列——发送立刻加入用户消息；文字增量接到当前这一段助手文字上；`调用工具：X` 先落下已到达的文字、再记一行工具（执行中），之后的文字另起一段，之前的文字留着；`重新回答：`（否认联网的纠正重试）撤掉本回合已流出的助手文字、工具行保留，与后端的最终结果一致；回合结束整体换成后端返回的正式消息（失败时后端没记下这条消息，草稿已放回输入框）。文字增量仍按每帧最多提交一次（P5）。
- 纯逻辑（`reduceLive` / `toolCallName` / `isRetryActivity`）有 4 项单测；真机走查 8 / 8，见 `docs/reports/S9-agent-enhancements.md` 末尾的追加记录。界面规则见 ui-design v0.3 S17。
## 23. 系统托盘与菜单（2026-12-22，所有者要求）

> 所有者原话：「还需要增加系统托盘及菜单功能」。托盘与菜单全部在应用壳 Rust 侧实现（`tauri` 的 `tray-icon` feature），前端只承接两件事：关闭按钮的语义（收进托盘还是退出）与菜单动作落地。不新增任何网络 / 文件能力，`ui/src` 仍零网络，应用壳权限清单只多一条 `core:window:allow-hide`。产品文档 `docs/product-design-v0.1.md` 未修改。
>
> 两个默认值所有者未作答（询问后未回复），按推荐值实现，均可再改：① 点主窗口关闭按钮**默认收进托盘**而不是退出（5.4 的「关闭窗口」语义随之改变；设置 → 常规 可关掉，关掉后与之前完全相同）；② 菜单固定为 显示主窗口 / 新建任务… / 前往（今日 · 任务 · 计划 · 笔记 · 回顾 · 助手）/ 设置… / 退出时简。
>
> **菜单不是原生弹出菜单**（2026-12-22 修订）：v0.2.4 用的是 tray-icon / muda 的原生 `TrackPopupMenu`，上线当天就在所有者机器上把应用卡死（见 23.7）；现在右键打开的是应用自己的一个无边框小窗口（`src-tauri/src/tray_menu.rs` + `ui/src/tray/TrayMenuApp.tsx`）。

### 23.1 组成

- 根 `Cargo.toml`：`tauri = { version = "2", features = ["tray-icon"] }`。`tray-icon`（0.25.1）与菜单库 `muda` 本就在 `tauri` 的依赖图里，`Cargo.lock` 无变化。新增 `src-tauri/src/tray.rs`（图标、事件、动作分发）与 `src-tauri/src/tray_menu.rs`（菜单窗口）。
- `tray::setup(app)` 在 `.setup` 末尾调用：图标取 `app.default_window_icon()`（即 `src-tauri/icons/` 的应用图标；拿不到就跳过托盘并记日志，不影响主流程），提示文字「时简 Chronote」；句柄放进 `app.manage(TrayState { tray: Mutex<Option<TrayIcon>> })`，同时登记 `tray_menu::MenuState`。创建失败同样只记日志。**托盘不挂任何原生菜单**（没有 `.menu(...)`），`show_menu_on_left_click(false)`：左右键都只产生事件。
- 菜单项 id：`show`、`quick-add`、`goto:<page>`（`page` 与前端 `PageId` 同名）、`settings`、`quit`；`tray::is_menu_id` 是唯一的合法性判断，菜单窗口经 IPC 报告的 id 先过这一关。

### 23.2 行为

| 触发 | 处理 | 结果 |
| --- | --- | --- |
| 左键单击 / 双击托盘图标 | 收起菜单（如果开着）→ `tray::show_main` | 主窗口 `unminimize` → `show` → `set_focus` |
| 右键单击托盘图标 | `tray::open_menu` → `tray_menu::open(锚点)` | 打开（或重新定位并置前）菜单窗口，见下文「菜单窗口」 |
| 显示主窗口 | `show_main` | 同上 |
| 新建任务… | `show_main` + 广播 `tray-action { action: "quick-add" }` | 前端切到今日并聚焦快速录入（经离开保护） |
| 前往 › 某页 | `show_main` + 广播 `{ action: "goto", page }` | 前端 `switchPage(page)`（经离开保护） |
| 设置… | 直接调用命令 `open_settings(None, None)` | 设置窗口打开或带到前台 |
| 退出时简 | `request_quit`：主窗口还在 → `show_main` + 广播 `{ action: "quit" }` | 前端 `settleBeforeClose(destroyWindow)`：详情未提交 → 三选，笔记 → 先落盘、失败再三选；确认后销毁主窗口 → `Destroyed` → `tray::exit_app` |
| 主窗口关闭按钮 | 前端拦截 `CloseRequested`（同步 `preventDefault`）→ `settleBeforeClose(收进托盘 ? hide : destroy)` | 开：处理完未保存内容后 `window.hide()`，应用留在后台；关：销毁窗口 → 退出（与 S13 及之前相同） |

- `tray::exit_app` 是唯一的退出收尾：`tray::remove`（显式 drop 托盘句柄）→ `web::shutdown` → `agent_process::stop` → `app.exit(0)`。「退出」永远不在 Rust 侧直接结束进程：只要主窗口还在，就交给前端走与关闭窗口相同的未保存内容处理，写路径与确认只有一套（5.4、7.6）。
- `hide()` 失败（不应发生）时退回到销毁窗口：此时未保存内容已经处理完，等价于「开关关闭」的路径，不让关闭按钮失效。
- `tray-action` 只发给主窗口（`emit_to("main")`）；载荷进入应用状态前先经 `ui/src/app/trayActions.ts` 的 `parseTrayAction` 校验（未知动作、非法页面、非对象一律丢弃，多余字段不透传）。恢复向导期间前端忽略 `quick-add` / `goto`。
- 主窗口隐藏期间应用照常运行：助手进程、本地 MCP 服务、在线升级循环都在。跨窗口保存握手（备份 / 恢复 / 升级安装前的 `flush_main`）需要用户决定时经 `focus_main_window` 把主窗口叫回前台，该命令本就包含 `show`，隐藏状态同样适用。

**菜单窗口**（`tray_menu.rs`，标签 `tray-menu`）：

- 普通的 `WebviewWindow`（同一个 `index.html`，按窗口标签渲染 `TrayMenuApp`）：无边框、置顶、不进任务栏、不可缩放、216 逻辑像素宽；高度由页面按内容报告（`tray_menu_resize`，120–520 之间）。圆角与投影由系统绘制。
- **按需创建**：首次右键才建窗口（实测约 200–330 ms，含页面加载），页面调用 `tray_menu_ready` 后才显示，不露空白；之后常驻隐藏，再开约 50 ms。创建放在 `tauri::async_runtime::spawn` 里：在主线程的事件回调或同步命令里等待建窗口会等自己，整个应用卡死（首次实现就踩过）。
- **位置**：锚点是右键时的光标位置（tray-icon 给的物理坐标；拿不到时退回图标矩形左上角），菜单的可见面板左边贴锚点、底边在锚点上方 8 px，放不下时收进所在显示器；Windows 的无边框窗口仍有一圈看不见的边框，按「客户区相对外框的偏移」补偿。
- **关闭**：选中一项（`tray_menu_select`，先收起窗口再 `tray::dispatch_menu_action`）；Esc（`tray_menu_close`）；失焦——但只有本次打开期间拿到过焦点才这样做，从后台应用弹出时 Windows 可能不给焦点；没有焦点时收不到失焦事件，由页面在「指针移出菜单」450 ms 后或「一直没拿到焦点、指针也从未进入」6 s 后请求关闭。
- **界面**：复用应用内菜单的 `.menu` / `.menu-item`（13/28、强调色高亮），跟随应用主题；「前往」是可展开分组（悬停 / 点击 / → 展开，子项缩进一级，展开后不自动收起，避免抖动）；↑ ↓ Home End 移动，← 收起，Enter / 空格选中。纯逻辑在 `ui/src/tray/trayMenuRows.ts`。

### 23.3 设置「关闭主窗口时收进托盘」

- `meta.tray_close_to_tray`：`"1"` / `"0"`；**没有键或任何其它值都按开**（`commands::close_to_tray_from_meta`），旧库升级后保持默认行为。不需要 schema 变更（`meta` 是键值表）；`meta` 与主题等本机设置一样不进备份文件，备份格式与版本不变。
- `settings_get` 多返回 `close_to_tray: bool`；新命令 `tray_close_set(enabled) -> bool` 单事务写入并广播 `tray-close-changed`（载荷为布尔）。主窗口启动时读取一次存进 ref，设置窗口改动后以事件为准（事件先于读取结果到达时不被旧值覆盖）。
- 设置窗口新增「常规」分区放这一个开关（界面见 ui-design v0.3 S16）；`open_settings` 的 `view` 允许 `general`。

### 23.4 生命周期与边界

- **退出必须显式移除托盘**：`app.exit` / `app.restart` 结束进程时不保证运行析构，而图标只在 `tray_icon::TrayIcon` 最后一个句柄 drop 时才 `Shell_NotifyIconW(NIM_DELETE)`（tray-icon 0.25.1 `Drop for TrayIcon`）。因此 `exit_app` 先 `tray::remove`；在线升级 `app.restart()` 之前也调用 `tray::remove`，否则新实例启动后任务栏会多一个幽灵图标。
- 单实例（5.6）：应用收在托盘时再次启动，既有回调显示并聚焦主窗口，即「从托盘唤回」。
- 恢复向导期间（数据无法打开）：关闭按钮与托盘「退出」都直接退出，不留在后台；右键托盘与「设置…」在 Rust 侧按 `AppState.recovery` 拦下（只叫出向导，不创建菜单窗口），向导仍只有「恢复备份 / 退出」两个动作。
- Windows 11 把新图标默认放进「^」隐藏图标区：本机实测 `Shell_NotifyIconGetRect` 对它返回的是「^」按钮的矩形。用户可在 系统 设置 → 个性化 → 任务栏 → 其它系统托盘图标 设为常显，或从弹出区拖到任务栏；应用不代改这个系统设置。
- 会话注销 / 关机不做特殊处理（与之前一致）。
- 不做：最小化到托盘、开机自启、托盘通知 / 气泡、随状态变化的托盘图标、托盘上的未保存提醒。

### 23.5 接口清单

- 命令：`tray_close_set`；`settings_get` 增加 `close_to_tray`；`open_settings` 允许 `general`；菜单窗口用 `tray_menu_ready` / `tray_menu_select(id)` / `tray_menu_close` / `tray_menu_resize(height)`。
- 事件：`tray-action`（`TrayAction`：`quick-add` / `goto` + `page` / `quit`，只发给主窗口）、`tray-close-changed`（布尔）、`tray-menu-open`（只发给菜单窗口，界面复位）。合约镜像在 `ui/src/shared/contract.ts`，`ipc.trayCloseSet` / `ipc.trayMenu*`。
- 能力清单：`main.json` 新增 `core:window:allow-hide`（前端只在收进托盘时调用 `hide`）；菜单窗口另有一份 `tray-menu.json`（窗口 `tray-menu`，只有 `core:event:allow-listen` / `allow-unlisten`：收打开事件与主题同步）。显示 / 聚焦 / 定位都由 Rust 侧完成，不需要窗口控制权限，也没有任何托盘 / 菜单的 JS 权限。
- 调试钩子（仅 debug 构建）：`debug_tray_info`（是否创建、菜单 id、图标矩形）、`debug_tray_open_menu`（走与真实右键相同的入口）、`debug_tray_menu_action(id)`（不经过菜单窗口）、`debug_tray_click`、`debug_main_window_state`、`debug_tray_menu_state`；发布构建不含。

### 23.6 测试与未验

- 自动化：`commands::tray_settings_tests` 1 项（缺省 / `"1"` / `"0"` / 未知值）；前端 `trayActions.test.mjs` 3 项、`trayMenu.test.mjs` 2 项（条目结构、键盘移动）；合约测试同步 `SettingsInfo` 字段。
- 真机走查：v0.2.4 原生菜单方案 **29 / 29**（见 `docs/reports/system-tray-2026-12-22.md` §4，但只模拟了「菜单项被选中」，从没真正弹出菜单）；改为菜单窗口后 **23 / 23**（同报告 §8）。
- 未验：开发者本人的真实鼠标右键（自动化点击与所有者的鼠标操作互相干扰，未能完成）；图标在任务栏 / 隐藏区里的实际外观；release 安装包复测。

### 23.7 v0.2.4 回归：托盘菜单把应用卡死（2026-12-22，所有者反馈）

- **现象**：v0.2.4 发布当天所有者右键「^」隐藏区里的托盘图标，菜单弹出后点不动、点别处也关不掉；之后左键托盘不显示窗口，任务栏点了也没反应，只能结束进程。只读探测卡住时的实例（没发任何输入）：主线程没死（窗口都响应 `SendMessageTimeout(WM_NULL)`），但有一个真实存在、仍显示着的 Win32 弹出菜单窗口（类 `#32768`），主窗口处于最小化。
- **根因**：tray-icon 在 Windows 上于托盘窗口的消息处理里同步调用 `TrackPopupMenu`（muda 的 `HMENU`，`TPM_BOTTOMALIGN | TPM_LEFTALIGN`，靠 `SetForegroundWindow` 让菜单能在点击别处时关闭）。这是一个**阻塞式的模态消息循环，跑在应用的主线程（Tauri 主事件循环所在线程）上**：菜单打开期间主循环的循环体不再运行——托盘事件与菜单事件都经 `proxy.send_event` 排队，要等循环体才分发（tauri `app.rs` 里 `MenuEvent::send` / `TrayIconEvent::send` 只是把事件投进事件循环），IPC 响应、窗口恢复同样排在后面。在 Windows 11 新版上，图标收在「^」隐藏区时这个菜单会进入「显示着但收不到输入、点别处也关不掉」的状态（同类问题在 Steam 等应用上也有公开报告），于是主线程永远回不到循环体，整个应用卡死。
- **为什么没测出来**：走查只经 `debug_tray_menu_action` 模拟「菜单项被选中」，它直接调用处理函数，从未真正弹出菜单；真实鼠标右键被列为未验。
- **修复**：不再使用原生菜单，改为应用自己的菜单窗口（23.2「菜单窗口」）。自己的窗口没有模态循环：菜单开着时主循环照常运行（走查里菜单打开期间主窗口命令 3 ms 返回）；菜单怎么异常都只是一个小窗口没关，不会再卡住应用。
- **规则**（已写入 AGENTS.md）：不要给托盘挂 tray-icon / muda 的原生菜单，也不要在任何入口调用 `Menu::popup`（同样是 `TrackPopupMenu`）；不要在主线程的事件回调或同步命令里等待创建窗口；托盘相关改动必须经真实菜单窗口的走查（CDP 连到 `tray-menu` 窗口）并尽量做一次真实鼠标右键。

## 24. 清账与稳（2026-12-24，所有者批准）

> 2026-12-24 的团队头脑风暴（六个角色分头调研，一位评审逐条核实）得出同一个结论：v0.1.0→v0.2.5 三天发完七个版本，真实模型端点、安装版自动升级全链路、托盘真实鼠标右键都还没验过，下一步应当「先让真实使用发生，再决定加什么」。所有者：「那就把前两批先做了」。本节是第一批（清账与稳），第二批（地基）见 §25。两批都在现行范围内：修已核实的缺陷、补诊断与安全网、把核心循环里的两处小断点接上，不新增越出交付边界的能力，不触碰 AGENTS.md §6 的禁项；`docs/product-design-v0.1.md` 未修改。所有者没有单独作答的取值按推荐值实现，写在各小节里，均可再改。

### 24.1 在线升级：退出收尾、插件升级与失败降级

- **缺陷（对照插件源码核实）**：23.4 写的「在线升级 `app.restart()` 之前也调用 `tray::remove`」在 Windows 上不成立。tauri-plugin-updater 2.10.1 的 `install()` 在 Windows 上是：跑 `on_before_exit` 钩子（若注册）→ `ShellExecuteW` 启动安装器 → `std::process::exit(0)`（插件 `updater.rs:837-865`）。进程在 `install()` 返回之前就结束了，`updater.rs` 里其后的 `tray::remove` 与 `app.restart()` 不可达；应用又没有设置钩子（`build_updater` 里没有调用 `on_before_exit`）。后果：每次自动更新都可能留下幽灵托盘图标，助手专用浏览器与助手进程也不会被收尾。真机表现未验（应用内升级全链路本身就在未验清单里）。
- **修复**：构建更新器时（`build_updater`）设置 `on_before_exit`（它是 `app.updater_builder()` 返回的 `UpdaterBuilder` 上的方法，不是插件 `Builder` 上的），钩子里做与 `exit_app` 相同的前三步：`tray::remove` → `web::shutdown` → `agent_process::stop`（不调用 `app.exit`，退出由插件负责）。停助手进程是必须的：`chronote-agent.exe` 是安装器要覆盖的文件之一，进程还在时安装器写不进去。钩子运行在后台线程上，而 tray-icon 的析构要销毁自己建的隐藏窗口（Windows 不允许跨线程 `DestroyWindow`），所以收尾经 `run_on_main_thread` 派回主线程并等待（最多 3 秒；派发失败或超时就在当前线程做）。
- **插件升级**：`tauri-plugin-updater` 从 `=2.10.1` 升到 `=2.14.1`（根 `Cargo.toml`；只从 Rust 侧使用，前端没有对应的 JS 包，能力清单无变化）。与 Windows 直接相关的上游变更：2.11.0 起 `ShellExecuteW` 启动安装器失败时 `install()` 返回错误，而不是丢弃返回值并无条件退出（2.10.1 里安装器没起来 = 应用直接关闭、没有更新、没有提示）；2.14.0 起报告启动失败的原因（例如在 UAC 提示里选了「否」）；2.13.3 把 `minisign-verify` 升到 0.3（拒绝非规范 Ed25519 `S` 值）。2.14.1 要求 `tauri ^2.12`（本仓锁定 2.12.7）。`Cargo.lock` 的实际变化很小：只换了 `tauri-plugin-updater`、`zip`（4 → 9）、`minisign-verify`（0.2.5 → 0.3.2）、`dirs`、`infer` 等几个包的版本，新增 `constant_time_eq` / `typed-path` / `zeroize_derive`，移除 `arbitrary` / `cfb` / `derive_arbitrary`，**没有引入重复版本的 crate**（此前担心的 base64 / windows-sys 并存没有发生）。升级按红线 10 走全量门。
- **安装失败后恢复托盘**：2.11.0 起 `install()` 可能在钩子已经跑过之后返回错误（应用继续运行），此时托盘图标已被移除——新增 `tray::restore`：图标不在了就按 `setup` 相同的参数重建，否则「关闭收进托盘」的用户会找不到入口。助手进程与浏览器不需要恢复（下一条消息 / 下一次浏览器工具调用会按需重启）。
- **失败降级指引**：设置 → 更新 在出错时多一段说明与一个「打开发布页面」按钮（新命令 `updates_open_releases_page`，发布页地址是 Rust 侧常量，`ui/src` 仍然不出现 URL 字面量）；安装失败的错误文案说明应用仍可继续使用、可重试或手动下载。回滚步骤写进 `docs/release-update.md`。

### 24.2 助手日志轮转

- 现状：`<数据目录>/agent/agent.log` 以追加方式打开并作为助手进程的 stderr，另有线程把握手之后的 stdout 排空写进去，没有任何大小上限。
- 做法：每次拉起助手进程前检查大小，超过 2 MiB 就把现有文件改名为 `agent.log.1`（覆盖更旧的一份）再新建。只在两次进程启动之间轮转（进程运行期间句柄被子进程占着，动不了文件），保留 1 份历史。

### 24.3 助手浏览器：启动时清扫遗留实例

- 问题：助手专用浏览器（`<数据目录>/agent/browser-profile`）只在优雅路径上关闭（`web::shutdown`）。主进程被强杀或崩溃后它继续运行并占着配置目录；下次再启动浏览器时，Chromium 发现同一个配置目录已有实例，会把请求转交给它然后自己退出，`wait_cdp_ready` 等不到新进程的调试端口，浏览器工具一直失败，直到有人手动关掉那个窗口。
- 全仓禁止 `unsafe`（红线 1），Job Object 一类的 Win32 调用用不了；改为**下次启动时清扫**：
  - 成功启动浏览器后写 `<数据目录>/agent/browser-session.json`（`pid`、`port`）；正常关闭时删除。
  - 应用启动后在后台线程执行 `web::sweep_orphan`：记录文件存在时，用 `netstat -ano -p tcp` 确认 `127.0.0.1:<port>` 仍在监听且属主就是记录的 pid（端口被别的程序复用、或 pid 已被别的进程复用时直接作罢），再用 `tasklist` 确认该 pid 的映像是 msedge.exe / chrome.exe，然后经 CDP 发 `Browser.close` 优雅关闭；5 秒内没退就 `taskkill /PID <pid> /T /F`。无论结果如何都删除记录文件。
  - 身份判定靠「记录的 pid 仍占着记录的端口」而不是单看 pid 或端口，避免误杀用户自己的浏览器。

### 24.4 回顾页可以就地「安排到今天」

- 待继续计划行原有「改期」「取消安排」，想推到今天必须跳到别的页面。现在行内多一个「安排到今天」（`data-action="schedule-today"`，计划日期已是今天时禁用），走与任务菜单里同名动作相同的写路径（`doSetDate` → `task_set_date`），提示「已安排到今天（M 月 D 日）」。行离开待继续列表后的焦点落点与「改期」一致（`applyFocusSpec` 的 `reviewAction`）。不生成总结或笔记（产品 8.1 不变），不做批量迁移。

### 24.5 首用提示与 Markdown 边界提示

- 首次打开是诚实的空白（红线 9：不自动建示例数据），但两个差异点没有任何提示。今日页空状态多一行：在任务页新建行写「周五 交报告」会自动识别日期；笔记页空状态（还没有笔记时）多一行：支持标题、列表、引用、代码块、链接，图片只显示替代文字，表格按纯文本显示。都是静态文案，不写库。
- 预览的静默降级现在出声：`chronote-markdown` 新增 `render_reported`，用开启表格扩展的同一套解析器再扫一遍原文，报告「表格」「图片」「原始 HTML」三类被降级的内容；`note_preview` 改为返回 `NotePreview { html, notices }`，`notices` 是可直接显示的中文说明。笔记预览区在正文上方显示一行说明（仅在有降级内容时）。渲染结果（`html`）与之前逐字节相同。

### 24.6 发布检查单

- v0.2.4 的教训（23.7）：走查只模拟了「菜单项被选中」，真实鼠标右键被列为未验却照常发版。新增 `docs/release-checklist.md`：打 tag 之前所有者必须逐项确认的清单，重点是自动化驱动不了的壳层交互——托盘真实右键（图标在隐藏区与常显区各一次）、左键唤回主窗口、关闭按钮收进托盘、窗口边框缩放、原生打开 / 保存对话框、已安装版本的覆盖安装与自动重启。规则同步写进 AGENTS.md：清单里任何一项没有真人确认过，就不发版。

### 24.7 接口清单

- 命令：新增 `updates_open_releases_page`（无参数，打开发布页）；`note_preview` 的返回由 `String` 改为 `NotePreview { html, notices }`。合约镜像：`ui/src/shared/contract.ts` 增加 `NotePreview`，`ipc.notePreview` 同步；没有新增事件与权限。
- 调试钩子：无新增。

### 24.8 测试与未验

- **自动化**：`cargo clippy -p chronote-markdown -p chronote --all-targets --jobs 2 -- -D warnings` 通过。应用壳 Rust 单测 18 → **28**（新增：托盘菜单动作解析 3、安装失败文案与发布页地址 2、助手日志轮转 1、遗留实例清扫 4）；`chronote-markdown` 14 → **20**（新增 `tests/report.rs` 6 项，逐项断言 `render_reported().html == render()`）；前端 78 项单测、tsc、eslint 通过。全量门结果见 `docs/reports/cleanup-foundation-2026-12-24.md`。
- **实现中踩到的坑**（已写进代码注释）：把 `tauri::image::Image<'static>` 作为函数参数时，在持有非 `'static` 借用的函数里调用它，Rust 1.98 的借用检查会误报 E0521「借用逃逸」；写成 `Image<'_>`（与 tauri 自己的 `.icon(…)` 相同）即可。托盘图标只能在主线程创建与销毁，所以 `tray::run_on_main` 把收尾派回主线程。
- **真机走查**（隔离标识符 `com.chronote.app.e2e` 的 debug 构建 + 临时数据目录 + WebView2 CDP；脚本在 `.zcode/`，不入库）：
  - **在线升级退出收尾 20 / 20**：本地 mock 更新源 + 假安装器（`rustc` 直接编译，把启动时看到的参数和当时仍在运行的进程清单写进标记文件）+ 临时生成的签名密钥（不碰正式私钥）。第一幕给无法解压的更新包：`install()` 返回 `update_install_failed`，应用继续运行，托盘图标与助手进程原样，安装器没有被启动。第二幕给合法更新包：应用以退出码 0 自行结束，假安装器以 `/P /UPDATE /R /ARGS` 启动；它启动的那一刻走查实例自己的助手进程已经不在，而所有者正在运行的助手进程原样在；应用日志记录「在线升级退出收尾完成（主线程）」。
  - **助手浏览器遗留实例清扫 14 / 14**：真实启动带调试端口的 Edge 无头实例并伪造会话记录。① 记录的 pid 仍占着记录的端口 → 启动后约 0.8 秒经 CDP `Browser.close` 关闭、记录删除；② 端口没人监听 → 不碰任何进程、记录删除；③ 属主与记录不符 → 那个实例原样运行、记录删除。走查期间所有者的实例没有受影响。
  - **托盘菜单窗口回归 23 / 23**（v0.2.5 的走查脚本原样重跑；`tray.rs` 改动后菜单创建、定位、键盘、关闭、收进托盘、退出都正常）。
  - **界面走查 14 / 14**：见 ui-design v0.3 S18.5。
- **未验**（需要所有者在已安装版本上做，见 `docs/release-checklist.md`）：
  - **已安装的旧版本 → 本版本的真实在线升级**（真实 NSIS 安装器、真实签名、覆盖安装、`/R` 自动重启）。退出收尾用假安装器验过，真安装器没有。
  - **退出钩子跑过之后安装器启动失败 → 托盘图标恢复**：需要 `ShellExecuteW` 真的失败（例如在系统权限提示里选「否」）；第一幕验到的是「失败发生在钩子之前」的那条路径。
  - 升级之后任务栏没有幽灵托盘图标（要在真机上看一眼）。
  - 真实鼠标右键托盘、关闭收进托盘、窗口边框、原生对话框。
  - 遗留实例清扫是在「伪造的会话记录 + 真实的浏览器实例」上验的，没有真的去强杀一个开着助手浏览器的应用实例。
  - **2026-12-25 更新**：所有者用调试构建的副本亲手试过托盘右键与「退出」、左键恢复主窗口、关闭收进托盘与原生对话框，答复没有问题；v0.2.6 已发布（验收记录 §10）。仍待观察的是：已安装的旧版本 → 新版本的真实在线升级，以及升级之后没有幽灵托盘图标——发布时已安装版没有在运行，下次启动时更新。

## 25. 地基（2026-12-24，所有者批准的第二批）

> 24 的第二批：在真实使用开始之前，把「出了问题能查」和「出了问题能恢复」补上，并给之后的效率入口打好底。同样全部在现行范围内；`docs/product-design-v0.1.md` 未修改。所有者没有单独作答的取值按推荐值实现：日志自写、不引入新依赖；本地快照默认开、保留 7 份、设置里可关；日志里**不写任何任务 / 笔记内容**（比「标题可入日志」的推荐值更保守），API Key 与令牌一律不落盘。

### 25.1 应用日志与 panic 钩子（`src-tauri/src/logging.rs`）

- 现状：应用壳本体没有任何文件日志与 panic 钩子（只有助手进程写 `agent/agent.log`），28 处 `eprintln!` 只进标准错误——发布版看不到。
- **日志文件**：`<数据目录>/logs/app.log`，一行一条 `UTC 时间 [级别] 消息`；超过 1 MiB 时改名为 `app.log.1`（只留一份）。数据目录确定之后才生效，之前的日志只进标准错误。写文件失败不影响任何功能。
- **内容边界**：只记事件与错误（启动、托盘、更新、助手进程、浏览器、快照、备份），不记任务 / 笔记的标题与正文；API Key 与各类令牌不进日志（红线 10）。
- **调试构建镜像到标准错误**：真机走查靠标准错误里的日志定位，发布构建只写文件。
- **panic 钩子**：`std::panic::set_hook`，把 panic 信息与位置写进日志之后再交给默认钩子。崩溃之后至少留下一条记录。
- **页面错误回传**：主窗口与设置窗口把未捕获的 `error` / `unhandledrejection` 经命令 `client_log` 交给 Rust 写进同一份日志（界面自身零网络不变，仍只是 IPC）。
- 把应用壳里的 `eprintln!("[chronote] …")` 统一换成 `logging::warn` / `logging::error` / `logging::info`。

### 25.2 每日本地快照（`src-tauri/src/auto_backup.rs`）

- 现状：备份只有设置里的「完整备份…」与恢复前自动备份，都靠人或靠恢复动作触发。
- **做法**：每个本地日期第一次「应当快照」的时刻，用与完整备份相同的捕获与写出（`capture_backup()` → `write()`：格式 v2、校验和、先写临时文件再改名）在 `<数据目录>/backups/` 下生成 `chronote-auto-YYYYMMDD-HHMMSS.json`，然后只保留最新 7 份、删掉更早的。不改 `last_backup_at`（手工备份的时间是另一回事），不动备份格式。
- **文件名与排序**：`chronote-auto-<本地时间 YYYYMMDD-HHMMSS>.json`；同一秒内已经有过快照时接着已有的最大序号往下排（`.2.json`、`.3.json`…），既不覆盖已有的，也不复用被清理掉的低序号（否则新快照在名字上排在最旧，紧接着的清理会把它自己删掉——走查时连点「立即创建」才暴露出来）。「新的在前」按名字里的时间戳与序号排（`order_key`），不看文件时间，也不按整串字典序（`.2.json` 在字典序上排在 `.json` 前面）。
- **何时检查**：启动后在后台线程做一次；之后搭更新循环的便车（每 6 小时醒一次）再检查——应用常驻托盘好几天也能按日快照。恢复向导期间跳过。
- **开关**：`meta.auto_backup_enabled`，只有显式存了 `"0"` 才关（旧库升级后默认开，技术方案 §23.3 的同一口径）；`meta.auto_backup_last_day` 记最近一次快照的本地日期。关掉之后不再创建新快照，已有的不删。
- 快照是普通的备份文件：恢复向导与设置里的「从备份恢复…」都能直接选它。
- **命名**：界面上叫「本地快照」，代码里用 `auto_backup`——这个仓库里的「快照（snapshot）」指内存里的工作区快照，避免混淆。
- 命令：`auto_backup_status_get`（是否开启、最近快照日期、目录、现有快照文件名、最近一次错误）、`auto_backup_enabled_set(enabled)`（打开时顺手检查今天该不该做一份）、`auto_backup_run_now`（立即创建一份并返回状态；**不看开关与日期**）。

### 25.3 诊断信息导出（`src-tauri/src/diagnostics.rs`）

- 命令 `diagnostics_export(path)`：把诊断信息写成一个 JSON 文件（路径由设置窗口经保存对话框选定）。**只写用户指定的位置，不上传任何东西**。
- 内容：应用版本、是否调试构建、操作系统、库结构版本；数据目录与数据库各文件大小；各类对象数量；`PRAGMA quick_check` 结果；最近备份与快照状态；更新状态；助手设置（提供方、Base URL、模型，**不含 API Key**）；日志尾部（应用日志与助手日志各最后 200 行）；WebView2 崩溃转储目录里有没有文件（只列文件名与大小，不含内容）；以 `CHRONOTE_` 开头的环境变量**名**（不含值）。
- **脱敏**：导出前把 API Key 的值、`Bearer` 令牌、32 位以上的十六进制串一律替换成 `***`。
- `chronote-storage` 增加只读的 `Db::quick_check_text()`（返回 `PRAGMA quick_check` 的原文），供诊断使用。

### 25.4 快捷键骨架（`ui/src/shared/keymap.ts`）

- 现状：全应用唯一的修饰键快捷键是 `?`，键盘效率全靠 Tab 序。
- 清单与匹配都是纯函数（`matchShortcut`），`?` 速查面板从同一份清单取文案：

| 按键 | 动作 | 说明 |
| --- | --- | --- |
| Ctrl+N | 新建任务 | 今日 / 任务 / 计划页聚焦快速录入行；其它页先切到今日 |
| Ctrl+1 … Ctrl+6 | 切换页面 | 今日、任务、计划、笔记、回顾、助手 |
| Ctrl+E | 编辑 / 预览切换 | 仅在笔记页且已打开笔记时 |
| Ctrl+F | 聚焦搜索 | 任务页标题搜索或笔记搜索框；其它页先切到任务页 |
| Ctrl+K | 打开命令面板 | 2026-12-25 新增（§26.1）：跨命令、任务、笔记的统一入口；面板开着时再按一次关闭 |

- 修饰键 `Ctrl` 与 `Meta` 同义；输入法组字中（`isComposing`）不响应；按下的键一律 `preventDefault`，不给 WebView2 自带的快捷行为留机会。
- **速查面板里的显示**：组合键是一枚按键帽（`Ctrl+N`）。这张表里同一项的多个键表示「或」（「今天 / 明天」），不能把组合键拆成「Ctrl」「N」两项——原有的「Shift / Tab」一并改成「Shift+Tab」。
- **落地**（`App.runShortcut`）：切页 / 展开新建行的分支走 `focusSoon`（目标要等渲染提交才出现）；**停留在当前页的分支必须直接聚焦**——`focusSoon` 的队列只在渲染提交之后被消费，不改状态就不会有渲染（走查时「已经在今日页按 Ctrl+N 没反应」「任务页 / 笔记页按 Ctrl+F 没反应」都是这个原因）。Ctrl+F 按 id 定位当前页的搜索框：五个页面始终挂在 DOM 里（非活动页只是隐藏），按文档顺序找 `.search input` 会先碰到被隐藏的那个。
- 命令面板（产品文档 §4.2 候选项，当时未批准）将来只是这张表里多一行。——2026-12-25 已落地，确实只是多了一行（§26.1）。

### 25.5 守卫与探针

- **IPC 命令名守卫**（`scripts/structure-guards.sh` 第 8 条）：界面里 `invoke` 的每个命令都必须注册在 `lib.rs` 的 `generate_handler!` 里，`debug_*` 只能出现在调试清单；发布清单里的每个命令都必须有人调用（防止注册了却前端漏接）。合约镜像靠人肉同步（`contract.ts`）的风险由此少一半。守卫第一次运行就查出自 S0 起注册、却从未被界面调用的 `app_data_info`（`AppDataInfo`）——已连同命令一起移除；数据位置由 `settings_get` 一并返回。
- **搜索数据量探针**（`chronote-storage` 的 `perf_probe_note_search_scaling`，手动运行）：10,000 任务 + 1,000 / 3,000 / 5,000 篇约 5,000 字符的笔记，测两条路径 × 两种查询的 p95，给 FTS5 的证据门控一个明确的「离触发多远」：

  | 笔记数 | 界面 `search_notes`，全命中「性能」 | 界面 `search_notes`，命不中 | 助手 `search_notes_limited(q, 50)`，全命中 | 助手，命不中 |
  | --- | --- | --- | --- | --- |
  | 1,000 | 65.78 ms | 25.18 ms | 9.88 ms | 62.99 ms |
  | 3,000 | 267.29 ms | 106.51 ms | 27.35 ms | 199.46 ms |
  | 5,000 | 431.95 ms | 168.92 ms | 41.24 ms | 343.22 ms |

  FTS5 那道门是「搜索 SQL p95 ≤ 100 ms」（perf 报告 §6），守的是界面搜索：1,000 篇时 65.78 ms 与当年的 77.91 ms 基线一致，余量约 35 ms；耗时随笔记数近似线性（全命中约 90 ms / 千篇），**外推全命中查询在约 1,300～1,500 篇之间、命不中的查询在约 2,800～4,000 篇之间碰到预算**（perf 报告 §9）。助手走的限量搜索在全命中时很便宜（只为 50 条构造片段），但命不中时要扫两遍（先数总数再取片段），反而比界面搜索慢。探针第一版量错了函数（只量了限量搜索，而且查询词只命中标题、正文根本没被扫描），上表是改正后的结果。
- **模块内单测**：工具网关鉴权（无 Token / 错 Token / 不带 Bearer 前缀 / 正确 Token，用真实的 HTTP 请求）、`IpcError` 的序列化形状（`field` / `rule` 为空时不出现）、panic 钩子真的把 panic 的位置与文字写进日志、快照开关的读取口径 / 文件排序 / 同一秒内的序号 / 只留 7 份、日志一条只占一行、诊断信息的脱敏。没有建 `src-tauri/tests/`：lib crate 对外只有 `run` 与 `run_mcp_bridge`，可测逻辑都是模块私有函数，集成测试文件没有可调用的入口。

### 25.6 解包冒烟

- `scripts/unpacked-smoke.mjs`：解开 NSIS 安装包（`7z x`；或直接给一个含两个 exe 的目录），用临时数据目录与回环调试端口启动，经 CDP 确认主窗口就绪、数据能打开且可写（建一个任务并在今日视图里读到）、应用版本与安装包文件名一致、助手进程能拉起（模型地址不可达没关系，找不到 `chronote-agent.exe` 才算失败），再经托盘「退出」正常结束；退出码非 0 即失败。发布检查单第 4 节的「解包版冒烟」用它来跑。
- 发布流水线在构建安装包之后调用它。**先设为不阻塞发布**（`continue-on-error`）：这一步没法在本机验证（所有者的已安装版在运行时，解包版会被单实例机制挡掉），要等第一次真实的发布运行证明它在 CI 机器上能跑通，再改成硬门。
- **实际结果（2026-12-25，v0.2.6 的发布运行）：没有跑通。** 日志是 `SUMMARY 3 / 4`、退出码 1——解开安装包、两个 exe 同目录、`chronote.exe` 不是零字节这 3 项通过，失败在「等待 WebView2 调试端口与页面目标」。原因是 GitHub 托管的 Windows runner（镜像 `windows-2025-vs2026`）没有预装 WebView2 运行时：应用进程起来了（临时数据目录的应用日志里有「应用日志已启用」「本地快照已创建」），但 WebView2 起不来。因为设了 `continue-on-error`，这一步在运行摘要里显示为成功。**`continue-on-error` 保留**；下一步是先在 runner 上安装 WebView2 运行时，跑通之后再改成硬门——这是对发布流水线的改动，待所有者决定。

### 25.7 App.tsx 拆分（第一步，不动行为）

- 现状：`ui/src/app/App.tsx` 3,161 行，五个页面的状态与编排都在一个组件里。
- **这一轮实际只做了一件事**：全局按键处理（含 25.4 的快捷键）移到 `ui/src/app/globalKeys.ts`（150 行）——`App` 每次按键时把「当前是什么局面、能做什么动作」交出去（`GlobalKeyDeps`），`handleGlobalKey` 只决定这一下按键该由谁处理，自己不持有状态。命令面板等新的键盘入口将来也加在这里。
- **没有做的**：纯函数（`summaryOf`、`rowAnchorFor`、`buildLinkRows`）与窗口关闭 / 托盘退出的处理**这一轮没有移出去**（设计时的计划里有，实现时把精力让给了快捷键落地与走查）；`App.tsx` 现在 3,172 行——按键分发移出的 150 行被快捷键的落地代码基本抵消。它们仍是下一步，但需要配合专门的回归。
- **不拆**笔记会话那一块（约 680 行，十几处状态深度耦合）：在没有专门的界面回归之前硬拆，风险大于收益；建议在命令面板动工之前单独做一轮，并配合完整的 CDP 回归。——2026-12-25 修订：命令面板做成了自包含组件（§26.1），`App.tsx` 只增加接线，没有动这一块；「动工前先拆」的建议作废，拆分留到下次动笔记会话那一块时再做。

### 25.8 本轮明确没有做的

- **周视图停靠详情改独立层**：纯界面结构调整，焦点返回路径需要重新走查全部键盘断言，收益偏低；留待有效率入口改动时一并处理。
- **托盘菜单窗口启动时预建**：要用「每个用户常驻一个隐藏的 WebView2 实例」换「首次右键快约 0.3 秒」，且只在第一次生效。

### 25.9 测试与未验

- **自动化门**（2026-12-24，最终代码）：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo clippy -p chronote --release --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`（**188 通过 / 3 忽略**）、`bash scripts/structure-guards.sh`（8 条）、`npm --prefix ui run check`（81 项单测、tsc、eslint）、`npm --prefix ui run build` 全部通过。
- **自动化数量变化**（相对 v0.2.5）：应用壳 Rust 单测 18 → **41**（§24 新增 10 项：托盘菜单动作解析 3、安装失败文案与发布页地址 2、助手日志轮转 1、遗留实例清扫 4；本节新增 13 项：工具网关鉴权 1、应用日志 3、本地快照 4、诊断信息 3、`IpcError` 序列化 2）；`chronote-markdown` 14 → **20**；`chronote-storage` 58 项不变，手动性能探针 2 → **3** 个忽略项（新增搜索数据量探针）；前端单测 78 → **81**（键位 2 → 5）。工作区合计 159 → 188。`chronote-markdown` 另有一个手动探针 `perf_probe_render_reported_overhead`（预览为给出降级说明多解析一遍 Markdown 的代价：约 1,000 / 9,000 / 100,000 字多 0.01 / 0.11 / 1.35 ms），忽略项合计 4 个。
- **真机走查**（隔离标识符 `com.chronote.app.e2e` 的 debug 构建 + 临时数据目录 + WebView2 CDP；脚本 `.zcode/batch2-e2e.mjs`，不入库）：**48 / 48**，三轮启动，全部以托盘「退出」正常结束：
  - 第一轮（全新数据目录）：启动后自动创建当天的第一份本地快照（默认开），状态、位置、文件名格式正确，能通过备份检查；应用日志记了「应用日志已启用」与「本地快照已创建」；建 2 个任务 1 篇笔记后「立即创建」的快照包含它们；连点两次各得一份（同一秒内序号顺延）；超过 7 份只留最新 7 份；关掉开关后已有快照不删、「立即创建」仍可用；页面抛出的未捕获错误与未处理的 Promise 拒绝写进应用日志（`[页面]` 前缀）；修饰键快捷键经 CDP 真实按键事件逐个验证——今日页 / 任务页的 Ctrl+N 聚焦快速录入（任务页先展开新建行），笔记页的 Ctrl+N 先切到今日页，Ctrl+E 切换编辑 / 预览而 Ctrl+Shift+E 不触发，任务页 / 笔记页 / 今日页的 Ctrl+F 都聚焦对应的搜索框（今日页先切到任务页），Ctrl+1～6 切页，`?` 速查面板列出全部修饰键快捷键且排在最前、开着时修饰键快捷键不生效、Esc 关闭；设置 · 数据管理的「本地快照」卡片显示开关、最近日期与份数，「立即创建快照」有提示且份数仍是 7，点开关重新打开并与后端一致；「导出诊断信息…」提示保存位置与大小，导出的 JSON 含版本 / 调试构建 / 更新器插件版本、`quick_check = ok`、schema v2、对象数量、快照状态、助手配置（`api_key_set = true`，**文件里没有 API Key 原文**）、应用日志与助手日志尾部、环境变量名、崩溃转储目录，且没有任务 / 笔记的标题与正文；应用日志写到 1 MiB 自动轮转到 `app.log.1`。
  - 第二轮（同一数据目录；应用退出后经 sqlite 把临时库改成「开关关着、最近一次是昨天」）：启动时不创建；重新打开开关时顺手补做今天的那一份。
  - 第三轮（今天已经做过）：再次启动不重复创建。
- **走查抓到并修掉的问题**（都补了单测或注释）：① 停留在当前页时快捷键不聚焦，包括最常用的「今日页按 Ctrl+N」（§25.4）；② Ctrl+F 按文档顺序找到被隐藏页面的搜索框（§25.4）；③ 快照「新的在前」按整串字典序排反了（§25.2）；④ 同一秒内建满 7 份后再创建，新快照复用被清理掉的低序号、随即被自己那轮清理删掉（§25.2）；⑤ 速查面板把组合键显示成「Ctrl / N」（§25.4）。
- **未验**（需要真人或在发布件上做，见 `docs/release-checklist.md`）：
  - **WebView2 自带的 Ctrl+F 查找栏**：应用对清单里的组合键一律 `preventDefault`，但真实按键下 WebView2 会不会仍然弹出自己的查找条，自动化驱动不了。这是本轮最需要所有者亲手试的一项。——2026-12-25 所有者用调试构建亲手试过，答复没有问题。
  - 中文输入法组字中的 Ctrl 组合键（`isComposing` 分支只有单测）。——2026-12-25 所有者亲手试过，没有问题。
  - 诊断信息的原生「保存」对话框：走查用调试钩子预设了路径；真实对话框归在发布检查单第 3 节。——2026-12-25 所有者亲手开过。
  - 应用进程里的真实 panic：钩子用单测里的真实 panic 验过写入，没有在应用里制造过崩溃。
  - 解包冒烟脚本（§25.6）：v0.2.6 的发布运行里在 CI 机器上**没有跑通**（runner 缺 WebView2 运行时）。
  - 快照在真实数据规模下的耗时没有单独量：它复用完整备份的写出，perf 报告里 10,000 任务 / 1,000 篇笔记的备份创建是 126–143 ms（锁内只捕获数据），启动时在后台线程里做，不拖慢启动。
  - 从一份本地快照走「从备份恢复…」的完整向导：快照与完整备份是同一条写出路径、能通过备份检查，但没有专门走一遍恢复向导。

## 26. 效率入口（2026-12-25，所有者批准的第三批）

> v0.2.6 之后的第三批：键盘效率只靠 Tab 序和九个修饰键快捷键；捕获一件事要切到主窗口；表格只能看纯文本；任务页搜索只搜标题；笔记无法导出。五件事全部落在现有架构里。所有者 2026-12-25 作答的四个取值：快速捕获做「独立小窗 + 全局热键」；Markdown 导出做「单篇 + 全部笔记」；确认在预览里渲染表格；搜索「两个都要」（命令面板跨对象搜索 + 任务搜索扩到描述）。`docs/product-design-v0.1.md` 未修改——有两处与它不同（§26.4 表格渲染、§26.5 任务搜索字段），是所有者批准的有意差异。**这一批没有提交、没有发布**，做完全量门与走查后汇报。所有者没有单独作答的取值按推荐值实现：缺省热键 `Ctrl+Shift+Space`、捕获窗里有草稿时失焦不收起、不为此拆 `App.tsx`。

### 26.1 命令面板

- **入口**：`Ctrl+K`——`ui/src/shared/keymap.ts` 的 `SHORTCUTS` 多一行，`?` 速查面板与匹配自动跟上；侧栏「快捷键」旁有鼠标入口（`#palette-trigger`）。清单与规则见 ui-design S20.1。
- **组件**（`ui/src/palette/CommandPalette.tsx`）：以速查面板为底的自顶滑下面板。输入框始终持有焦点（选项是不进 Tab 序的按钮）；↑ ↓ Home End 移动高亮（复用托盘菜单的 `trayMenuMove`），Enter 执行，Esc / 点遮罩 / 再按一次 Ctrl+K 关闭并把焦点还给入口；Tab 离开时收起但不抢回焦点；输入法组字中的回车不执行。
- **匹配**（`paletteLogic.ts`，纯函数）：查询按空白拆词，每个词都要出现在名称或关键字里——ASCII 字母不区分大小写，与核心层 `contains_ascii_ci` 同义；名称开头命中 3、名称包含 2、只在关键字里 1，多个词取最弱的；同分保持清单原来的顺序。
- **命令清单**（`ui/src/app/paletteCommands.ts`，纯函数，22 条）：前往六个页面、新建任务、新建笔记、快速捕获、聚焦搜索、外观三项、设置七个分区、立即创建本地快照、打开快捷键速查。清单只把 App 的处理函数配成可搜索的命令，自己不持有状态、不做判定。
- **动态结果**：任务走 `view_tasks({ status: "all", unscheduled: false, search })`，笔记走 `note_search`，各取前 5 条，按「命令 → 任务 → 笔记」分组。口径仍在核心层与存储层，前端不自己匹配；不新增搜索命令，FTS5 仍按证据门控不动（§21）。搜索防抖 150 ms、单在途（复用笔记页的 `NoteSearchScheduler`），搜索序号丢弃过期结果；搜索失败不影响命令。
- **选中之后**：先收起面板再执行，离开保护的询问不会被面板挡住。任务 → `openTaskLayer(id, "#palette-trigger")`（详情关闭后焦点回到侧栏入口）；笔记 → 复用 `openReviewNote` 的顺序（离开保护 → 切页 → 打开）。
- **按键归属**：面板开着时全局分发直接返回（`GlobalKeyDeps.paletteOpen`）。**面板容器上还要 `stopPropagation()`**：输入框处理「再按一次 Ctrl+K 收起」时，React 在同一个按键事件冒泡完之前就同步渲染完（`paletteOpen` 变回 false），事件继续冒泡到 `document` 上的全局分发会被当成「打开面板」——面板关了又立刻打开，走查时表现为 Ctrl+K 关不掉（§26.8）。速查面板早就是这么做的。
- **没有拆 `App.tsx`**：面板是自包含组件，`App.tsx` 只增加接线；§25.7「动工前先拆」的建议作废。

### 26.2 快速捕获与全局热键

- **热键**（`src-tauri/src/capture.rs`）：`tauri-plugin-global-shortcut`（根 `Cargo.toml` 声明 `"2"`，锁定 2.4.1，要求 tauri ≥ 2.12）。只在应用壳 Rust 侧注册与处理：不加 JS 包，`capabilities/` 里没有任何 `global-shortcut:*` 权限，前端不调用插件命令。开关 `meta.capture_enabled`（缺省开，只有显式存了 `"0"` 才关），组合键 `meta.capture_hotkey`（缺省 `Ctrl+Shift+Space`，设置里可改）。
- **文本格式与约束**：热键文本由 global-hotkey 解析——`修饰键 + 主键`、不分大小写、字母数字可用单字符（`K`、`1`），其余用按键名（`Space`、`F4`、`ArrowUp`）。它的解析器**接受没有修饰键的单键**，而单键注册成全局热键会让那个键在所有程序里失效，所以 `capture::parse_hotkey` 自己加了约束：至少一个修饰键，主键不能是修饰键。前端的 `hotkeyLabel.ts`（纯函数）把按键事件写成同一种文本、再把文本拆成键帽，不认得的键不生成。
- **状态**（`HotkeyStatus`，serde 标签 `state`，与 `contract.ts` 的 `CaptureHotkeyStatus` 一致）：`active` 已注册生效；`off` 开关关着；`invalid` 组合键无法解析或不合约束（带中文原因）；`taken` 系统拒绝注册（多半是被别的程序占用，带中文说明）。组合键不做预校验：无效的照样保存，状态里如实显示。
- **注册**（`capture::apply`）：先注销已注册的，再按开关与组合键注册新的。启动（`setup`）、改设置、更新安装失败后恢复（`updater`）都调它。插件把实际的注册 / 注销派发到主线程并等待结果——已经在主线程时直接执行，不会等自己；等待期间不占运行态的锁，主线程上的代码任何时候都不去拿它。
- **开关是权威**：关着时热键不注册、热键事件不响应、`capture_open` 返回 `validation` 错误（说明去 设置 → 常规 打开）——免得设置里关了、命令面板里又能叫出来。
- **按下热键**（`toggle`）：没开着就打开；开着且有焦点就收起；开着但没有焦点（有草稿所以没自动收起，用户点去了别处）就把它叫回前台。窗口还在创建中时再按一次当作取消。
- **窗口**：标签 `capture`，与托盘菜单窗口同一套做法（§23.2）——首次使用才创建，放到 `tauri::async_runtime::spawn` 里（热键事件的回调和主事件循环的其它回调一样，在里面同步建窗口会等自己）；无边框、置顶、不进任务栏、不可缩放、初始隐藏；560 × 84 逻辑像素。位置：鼠标所在显示器的工作区顶部水平居中、上边距 64 逻辑像素，不越出左右边界；读不到显示器时居中。页面经 `capture_ready` 报告就绪后才显示（不露空白）；每次显示前发 `capture-open`，页面据此复位提示、重新取今天并把焦点放回输入框（已有的草稿全选，直接输入即替换）。能力清单 `capabilities/capture.json` 只有事件监听。
- **页面**（`ui/src/capture/CaptureApp.tsx`，`main.tsx` 按窗口标签分流）：一行输入框 + 一行提示（今天的日期与日期词的用法）。回车提交：与任务页快速录入同一套日期解析（`parseQuickDate`：「周五 交报告」自动安排到那天），没写日期就记到今天；成功后提示「已添加到<今天 / 明天 / M 月 D 日>：标题」约 1.1 秒再收起（这段时间里又开始输入就取消自动收起）；校验失败（如只写了日期词）红字说明、窗口留着、输入保留。Esc 与右上角按钮收起；失焦时输入框为空才收起，有草稿就留着。
- **任务提交**走与主窗口相同的 `task_create`。它新增一个由 Tauri 注入的 `window` 参数：不是主窗口调用时提交后广播 `workspace-changed`，主窗口据此刷新列表（主窗口自己创建时照旧不广播，按返回的任务本地更新）。应用壳里只有这一处按调用窗口区分行为。
- **设置 · 常规**「快速捕获」卡片（ui-design S20.3）：开关；热键录制框（点一下再按组合键，Esc 或失焦取消）；热键不是缺省值时出现「恢复默认」；「试一下」；状态一行。
- **生命周期**：退出收尾在 `tray::cleanup` 里一并注销热键（应用退出与在线升级的退出钩子共用）；更新安装失败后应用继续运行，`updater` 在恢复托盘图标的同一处重新注册。恢复向导期间（数据无法打开）不初始化本模块：没有运行态、不注册热键、命令都不做任何事。
- **调试钩子**（仅调试构建）：`debug_capture_hotkey` 走与真实热键相同的 `toggle`；`debug_capture_state` 返回设置、热键状态与窗口状态。

### 26.3 Markdown 导出

- **单篇**（`note_export_markdown(note_id, path)`，`src-tauri/src/export.rs`）：笔记「更多」菜单的「导出为 Markdown…」（排在「移入回收站」之前）→ 原生「保存」对话框（默认文件名 `{标题}.md`）→ 写出。内容：第一行 `# 标题`（空标题省略），空一行，正文（去掉结尾空白），UTF-8 无 BOM、LF、以换行结尾。导出前先完成这篇笔记的自动保存。
- **全部**（`notes_export_all(dir)`）：设置 → 数据管理的「导出为 Markdown」卡片 → 选择文件夹 → 每篇一个文件。文件名 `{创建时间的 UTC 日期}_{标题}.md`：Windows 不允许的字符（`< > : " / \ | ? *`）与控制字符换成 `_`，连续空白折成一个空格，去掉结尾的点与空格，截到 80 个字符（不切断字符），空标题用「未命名笔记」，保留设备名（`CON`、`NUL`、`COM1`…）前面加 `_`。同一批里重名（不区分大小写）、或文件夹里已有同名文件时加 `-2`、`-3`……**一律不覆盖已有文件**。返回 `{ dir, files }`。
- **存储层**（`chronote-storage`）：`Db::notes_export_source()` 一次读出所有未在回收站的笔记（标题、正文、创建时间，按创建时间升序）；`write_text_atomic(path, text)` 是从备份写出里抽出来的「临时文件 + 改名」，备份与导出共用。
- **对话框**：保存 / 打开 / 选文件夹统一经 `ui/src/shared/fileDialogs.ts`；调试构建下 `debug_take_dialog_path` 预设下一次返回值，走查不弹系统窗口（发布构建没有这条命令）。主窗口的能力清单因此加了 `dialog:allow-save`。
- 不含历史版本、关联与回收站里的笔记；不做导入。

### 26.4 表格渲染（与产品文档的有意差异）

- 产品文档写的是「首版不提供表格编辑…」（候选表里列为 P2）。所有者 2026-12-25 确认：**预览里渲染表格**。只读展示，不做表格编辑。
- `chronote-markdown`：解析器开启 `ENABLE_TABLES`；输出 `<table><thead><tr><th scope="col">…<tbody><tr><td>…`；对齐用类名 `md-a-left` / `md-a-center` / `md-a-right`（白名单里不收 `style`，CSP 也不需要为它放宽）。单元格内沿用同一套行内规则：粗体 / 代码 / 链接白名单、图片只留替代文字、行内原始 HTML 丢标签留文字。
- pulldown-cmark 0.13 的两处细节：表头行**没有 `TableRow` 事件**（`TableHead` 直接出单元格），表头的 `<tr>` 要自己补；长行多出的单元格被解析器丢弃，短行补空单元格。
- `render_reported` 改成渲染时顺手收集降级说明的一遍解析（以前为给出说明要多解析一遍，§25.9 里那 1.35 ms 的额外开销随之消失）。`Degradation::Table` 删除；含图片或原始 HTML 的笔记仍然只说明这两类。
- 样式：表头底色、行间细线、没有竖线；**单元格 `min-width: 6em`**，列数多的表格因此比预览区宽，由预览容器（`.note-preview`、历史版本面板的预览）的 `overflow-x: auto` 横向滚动；不给表格 `max-width: 100%`——文字会折行，表格被硬压进容器，列一多每列只剩几十像素（§26.8）。不包一层 `div`，白名单不变。

### 26.5 搜索口径（与产品文档的有意差异）

- **任务搜索扩到描述**：产品文档写的是「搜索只匹配标题」。所有者 2026-12-25 批准：`view_tasks` 的 `search` 改为「标题或描述包含」（`contains_ascii_ci`）。只有这一处口径变了；关联选择器仍是「只按标题筛」，描述仍不进列表行。
- **命令面板跨对象搜索**：不新增搜索口径——任务走 `view_tasks`（随之搜到描述），笔记走 `note_search`（标题或正文）。FTS5 仍按证据门控不动。

### 26.6 应用壳的测试程序与应用清单（踩到的坑）

- 现象：给 `capture.rs` 加了单元测试之后，`cargo test -p chronote` 的测试程序一启动就以 `STATUS_ENTRYPOINT_NOT_FOUND`（0xC0000139）退出，这个 crate 的全部单测都跑不起来。
- 原因有三层：① 测试程序只编译能从测试函数到达的代码，此前它完全没链接窗口代码；② 新测试构造了带 `Option<WebviewWindow>` 字段的结构体，析构胶水把 tao / wry / muda 整套窗口代码拉进了链接（调试构建不做函数级裁剪）；③ 其中 `tauri-runtime-wry` 用到的 `TaskDialogIndirect` 只在公共控件 **v6** 里存在，v6 靠应用清单加载，而 tauri-build 只用 `rustc-link-arg-bins` 把带清单的资源库链给应用本体，测试程序没有清单、加载到的是 5.82。
- 做法：被测的状态写成纯数据（`CaptureInner` 只有设置与注册结果），窗口句柄放在外层的 `Mutex<Option<WebviewWindow>>`。测试程序回到零窗口代码，`build.rs` 不需要改。
- 试过但不行的两条：用通用的 `rustc-link-arg` 给测试补清单——应用本体因为资源库被链两次而报 `CVTRES CVT1100`（重复资源）；只针对测试的 `rustc-link-arg-tests` 只管集成测试目标，管不到库的单元测试。
- 以后在 `src-tauri` 写单测：**不要构造持有窗口句柄（`WebviewWindow` / `Window` / `Webview`）的结构体**。

### 26.7 接口清单

| 类别 | 命令 / 键 | 说明 |
| --- | --- | --- |
| 快速捕获 | `capture_settings_get` | 开关、热键文本与它此刻的状态 |
| 快速捕获 | `capture_settings_set(enabled, hotkey)` | 两个 meta 键各一个事务；随即重新注册；空文本与超过 64 字符的按 `validation` 拒绝 |
| 快速捕获 | `capture_open` / `capture_hide` / `capture_ready` | 显示（开关关着时返回 `validation` 错误）/ 收起 / 页面就绪 |
| 导出 | `note_export_markdown(note_id, path)` / `notes_export_all(dir)` | §26.3 |
| 任务写 | `task_create` | 行为变化：不是主窗口调用时广播 `workspace-changed` |
| meta | `capture_enabled` / `capture_hotkey` | 不进备份 |
| 能力清单 | `capabilities/capture.json` | 窗口 `capture`，只有事件监听；`main.json` 加 `dialog:allow-save` |

### 26.8 走查抓到并修掉的问题

- ① **命令面板里再按一次 Ctrl+K 关不掉**：面板输入框关掉面板后，同一个按键事件冒泡到全局分发又被当成「打开」。面板容器上 `stopPropagation()`（§26.1）。单测测不到（要真实的 React 渲染时序），是走查抓到的。
- ② **宽表格不横向滚动**：`max-width: 100%` 让表格被硬压进容器（14 列挤在 700 px 里）。改成单元格 `min-width: 6em`（§26.4）。
- ③ **开关关着时命令面板仍能打开捕获窗**：`capture_open` 没看开关。改成返回错误、面板如实提示（§26.2）。
- ④ **应用壳单测程序无法启动**（§26.6）。
- ⑤ **第一次按热键时捕获窗先露出没有文字的空壳**：网页字体是 `font-display: block`，加载期间文字不显示，而页面挂载时就报告了就绪。改成等两个界面字体加载完再 `capture_ready`（只有首次创建窗口时需要等）。走查截图是在窗口刚显示那一帧拍的，才看出来。
- 顺带：`ui/tests/unit/*.test.mjs` 里不能出现 TypeScript 语法（Node 的类型擦除只作用于 `.ts` 源文件）。

### 26.9 测试与未验

- **自动化门**（2026-12-25，最终代码）：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo clippy -p chronote --release --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`（**207 通过 / 4 忽略**）、`bash scripts/structure-guards.sh`（8 条）、`npm --prefix ui run check`（101 项单测、tsc、eslint）、`npm --prefix ui run build` 全部通过。
- **数量变化**（相对 v0.2.6）：应用壳 Rust 单测 41 → 54（热键 8、导出 5）；`chronote-markdown` 20 → 24；`chronote-storage` 58 → 60；核心与助手进程不变；工作区合计 188 → 207，忽略项 3 → 4。前端 81 → 101。
- **渲染探针**（`perf_probe_render_reported_overhead`）：`render` 与 `render_reported` 的耗时差从 0.01 / 0.11 / 1.35 ms 降到 −0.00 / 0.00 / −0.02 ms。
- **UI 性能冒烟**（`scripts/perf-ui-smoke.mjs`，本地 release 构建）：连跑两遍全部预算达标（切到笔记页 47–94 ms、打开 10 万字笔记 76–92 ms、10 万字输入到绘制 46–50 ms、搜索含防抖 257–271 ms、历史列表 10–12 ms、完整预览 94–98 ms）。这个脚本自 v0.2.4 起就跑不通（它等的是编辑框里出现正文，而 v0.2.4 起打开笔记默认停在预览），本批顺手修好：「打开」量到正文呈现为止，输入类指标先切到编辑模式并单独记「预览 → 编辑」一项（不设预算）；写完种子后关掉临时库里的快速捕获，测量期间不占全局热键。
- **真机走查**：本批 58 / 58；回归——第一批 14 / 14（表格相关的断言已更新）、托盘菜单 23 / 23、第二批 48 / 48、浏览器清扫 14 / 14、在线升级退出收尾 20 / 20。细节、截图与两处需要替身进程的前提见 `docs/reports/efficiency-2026-12-25.md`。
- **未验**（要真人或在发布件上做）：真实热键按键后的焦点与输入法 / 其它软件的冲突；「被占用」状态的真实触发；真实的窗口失焦；多显示器与不同缩放比例；Windows 10 上的观感；退出收尾里的热键注销；已安装版本上的以上各项。发布检查单第 3 节已加对应的条目。

## 27. 第四批「助手真正可用 + 对话交互完善」（2026-12-26，所有者批准）

原始六件 + 并入八件交互完善项，范围与所有者的批准记录见验收文档开头。产品文档不动（助手本就是所有者批准的扩展）。

### 27.1 rig 0.47.2

五个直接依赖（rig-ecs / rig-harness / rig-basics / rig-memory / rig-core）与其余 9 个传递 rig crate 锁 `=0.47.2`（根 `Cargo.toml` 精确锁版）；bevy 0.20.1 不动。0.48 仍是 rc 不跟。

### 27.2 国产模型预设与本地模型代理

- 设置 → 助手「常用预设」chips（DeepSeek / Kimi / 智谱 GLM / Ollama 本地）。**清单由壳侧下发**（`agent.rs` 的 `agent_presets()`，进 `AgentSettingsView.presets`）：`ui/src` 不得出现 URL 字面量（结构守卫第 4 条），所以预设表不能放前端常量。四个端点已对照官方文档核实。
- **代理核实结论（静态）**：rig-reqwest 0.47.2 自带 `reqwest/system-proxy`——模型客户端一定读 Windows 系统代理；回环绕过跟注册表 `ProxyOverride` 走（hyper-util 把 `127.*` 通配转成 CIDR）。`NO_PROXY` 环境变量只影响 `from_env` 路径，对 system matcher 无效，**不存在子进程 env 修复**。所有者机器的绕过名单含回环，Ollama 不受影响；真机复核在联调门。

### 27.3 上下文窗口与压缩

`meta.agent_context_window`（留空 = 未设置）→ 壳校验（1024–2,000,000，两端同口径：越界按未设置处理，不让手改数据挡启动）→ 子进程 env `CHRONOTE_AGENT_CONTEXT_WINDOW` → `AgentConfig.context_window` → `build_models` 里 `spec.with_context_window(n)`。只在插入自定义 spec 或目录模型缺该字段时生效，不覆盖官方目录值。压缩本体是 harness 的 CompactionPlugin（S11 起挂着），此前没有 context_window 时对自定义模型不会触发——这就是「压缩时机悬空」的根因；真实触发验证在联调门（设小窗口 + 长对话看日志）。

### 27.4 停止回合（本批最重要的 rig 发现）

- 通道：`bridge.rs` `POST /cancel`（幂等置位 `HttpShared.cancel`）→ runtime 的 `check_cancel`（Update、AgentLoop 前）消费标志并触发 rig 的 `StopTurn::new(agent)`。壳侧 `agent_stop` IPC；前端 busy 时发送按钮变「停止」。
- **rig 语义（实测确认）**：流式模型请求进行中收到 StopTurn，rig 把回合实体**直接 despawn**——`TurnOutcome` / `Settled` 都不会写，`(&TurnOutcome, &ForAgent), Added<Settled>` 的收尾查询永远匹配不到（正常 Answered / Failed 路径不受影响）。rig 的官方「回合已移除」信号是 **`StopReached`**（`reach_once_gone` 在 ActiveTurn 移除时发出）。因此：
  - 助手进程加 `StopObserved` 资源 + `On<StopReached>` 观察者置位；`finalize_turn` 在 Settled 查询为空且 `StopObserved` 置位时按 `TurnEnd::Stopped` 收尾（补「本次回复已停止。」错误条目并回传），收尾后清标志。
  - 部分文字与被砍的工具结果由 rig 的 `stop()` 在移除回合**之前**写进对话（`AssistantMessage::aborted` + stopped 结果），`scan_conversation` 照常收集——已流出的文字保留。
- 诊断时的弯路记一笔：`StopReached` / `StopTurn` 的事件字段是私有的，观察者只能「看到了」不能读内容；单助手进程不需要区分。
- **耗时显示**：前端 busy 期间思考行每秒走一格「（Ns）」。

### 27.5 重新生成本回合

`/say` 加 `regenerate` 标志。助手进程在投递前把 rig 会话截到最后一条用户消息之前：`Conversation` **整体替换**（`insert` 新组件，不先 remove）——rig 把「组件插在另一个之上」记为 `Change::Reset`，日志折叠后等于截断后的历史；先 remove 再 insert 会被当成全新会话，旧历史截不掉。壳侧 `agent_regenerate`：展示记录删掉最后一轮（**含用户消息**），跑完把用户消息与新一轮条目补回（run_turn 里 regenerate 与普通发送一样 push 用户条目——调用方删的是含用户消息的整轮）；本回合没跑成时把删掉的条目放回原会话。

### 27.6 呈现与交互

> 2026-12-27 修订：助手页呈现层整体重设计（§28）——`MarkdownBubble.tsx` 改为 `AgentMarkdown.tsx`（节拍渲染，不再是 100ms 防抖），工具行收成过程线，明细按形状排而不只是参数 JSON + 结果文本。以下条目里被 §28 覆盖的细节以 §28 为准；`ToolTrace` 的记录与配对机制不变。

- **Markdown 渲染**：提示词规则 9 改为受限 Markdown（粗体 / 列表 / 行内代码与代码块 / http(s) 链接 / 表格；不插图片与原始 HTML）。前端 `ui/src/agent/MarkdownBubble.tsx` 复用 `note_preview` IPC（同一份 chronote-markdown 白名单），流式期间每次文本变化安排一次渲染（100ms 后、在途跳过）——最多 ~10 次/秒，流停后 ~100ms 收敛；等待期间按纯文本显示避免空白闪烁。读剪贴板在 WebView2 会挂权限——复制按钮只写不读，成功状态用按钮变对勾表达。
- **工具行明细**：完整参数与结果只在壳网关 `POST /tool` 处存在。网关记进 `AppState.agent_tool_log`（`ToolTrace { name, args, result≤8KiB, ok }`，上限 50 条/回合），`send_message` 返回时按顺序拼到工具条目 `detail`（serde default，旧会话 JSON 兼容；随会话持久化 → 历史回合可展开），并广播 `agent-tool-detail` 事件供实时行按下标配对。
- **接近上限**：草稿 > 7000 字显示计数（前端字数，后端 8000 拒绝不变）；`AgentUiState.display_truncated` 来自 `trim_display`（裁剪过即 true），会话 JSON 里持久化。
- **对话导出**：`agent_export_conversation(path)` 序列化当前会话展示记录为 Markdown，`write_text_atomic` 原子写；覆盖与否由保存对话框决定。
- **多会话**：
  - 存储：`meta.agent_sessions` = `{active, sessions:[{id,title,created_at,updated_at,display,display_truncated}]}`；旧键 `agent_session` 首次读到时迁移为一个会话并清空旧键。标题 = 本会话第一条用户消息前 20 字。
  - rig 侧：**每个会话一个子目录** `<dataDir>/agent/sessions/<id>/`（`CHRONOTE_AGENT_SESSION_ID`，非文件名安全字符按 `default`）。进程记住绑定的会话，`ensure_started` 发现不一致自动重启；切回原会话时进程可直接复用。
  - **设置变化不再自动清会话**（第四批定稿）：`restart_on_settings_changed` 去掉清会话分支——换模型 / Base URL / 提供方都保留，工具清单漂移由能力变化提示（§22.2）兜底；清空对话只清当前会话（展示记录 + rig 子目录）。
  - 新命令：`agent_session_new` / `agent_session_switch` / `agent_session_delete`（删除当前会话指针移到第一个剩余会话并停进程；工具清单记录 tools-seen.txt 保持全局）。

### 27.7 工作区概览与场景入口

- `workspace_overview`（第 34 个工具，只读）：口径在 `chronote-core::views::overview::workspace_overview(snapshot, clock)`（单次扫描，性能约束 §21）；返回今日待办 / 待续 / 已完成数、未来三天安排数、无日期任务数、最近七天完成数、笔记总数与最近 5 篇、回收站条数。提示词规则 1 更新。
- 场景入口（今日简报 / 周回顾草稿）纯前端：点击填预制提示词（不自动发送）；产出不自动落库。

### 27.8 走查与未验

- 走查 26 / 26、回归七项（两项依赖所有者实例的前置不满足，未跑）；细节见 `docs/reports/assistant-usability-2026-12-26.md`。
- **未验**：真实模型端点联调门（所有者亲手，清单在验收记录 §6——不过门不发版）；压缩真实触发；引用笔记任务（所有者批准范围内，实现遗漏，待所有者决定补做或挪批）；已安装版观感。

## 28. 助手页呈现层（2026-12-27，所有者要求）

界面口径见 ui-design S23；验收记录 `docs/reports/agent-page-redesign-2026-12-27.md`。本节只记实现上不显然的部分。

### 28.1 纯逻辑的呈现层

- `ui/src/agent/toolPresent.ts`——把工具调用翻成给人看的东西，全是纯函数：
  - `toolLabel(name, args)`：系统名 → 动作（`web_fetch` → 读取网页、`browser_scroll` 按方向 → 向下滚动页面、`set_task_status` 按参数 → 完成任务 / 重开任务……）。
  - `toolStepView`：一步的三个位置——动作、对象（`「查询词」` / 域名 / 标题）、结果一句话（`outcomeOf`：「3 条结果」「0 个任务」「20 篇笔记（共 40）」「失败：…」）。工具行自己的摘要文字只作兜底。
  - `trailSummary`：过程线收起时的那一行（1 步照写；多步用顿号连接、同类 `×2`；超过三种写「a、b、c 等」）。
  - `toolDetailModel`：明细的**按形状排**——`ResultView` = `search`（标题 / 链接 / 域名 / 摘要）| `list`（一行一项 +「还有 N 条」）| `text`（标题 + 开头 600 字，可展开）| `json`（格式化）。网关截断到 8 KiB 的 JSON 先用正则抢救出 `text` 字段，抢救不到才退回 JSON。参数里的状态 / 方向 / 布尔译成中文，UUID 类的值标成等宽。
  - `ui/src` 零 URL 字面量的守卫（`https?://`）还在：去协议头用 `/^[a-z]+:\/\//i`，判断网页链接用 `isWebUrl`。
- `ui/src/agent/threadModel.ts`——对话区的结构：`buildThread` 把「已落库的消息 + 回合进行中的实时条目」排成渲染块，**连续的工具行收成一条过程线**；实时工具行与本回合的 `ToolTrace` 明细按出现顺序配对（网关广播顺序就是执行顺序）。`regenerateAnchor` 定「重新生成」挂哪（最后一条回答，或上一轮没产出回答时的最后一条错误）；`trailHeadText` 定过程线那一行在进度态 / 摘要态的文字；`errorParts` 把错误拆成说明与原文。
- 两个文件都由 `node --test` 直测（`toolPresent.test.mjs` / `threadModel.test.mjs`），组件（`AgentThread.tsx` / `Trail.tsx` / `AgentMarkdown.tsx`）只负责排，不做判定。

### 28.2 踩到的点

- **渲染后的 HTML 不能带 `pre-wrap`**：`white-space: pre-wrap` 只给等待渲染的纯文本帧（`.agent-md.is-plain`）。渲染结果的元素之间有换行文本节点，`pre-wrap` 会把它们画成空行（列表项之间各空一行就是这么来的）。
- **流式期间按节拍渲染**（`AgentMarkdown`：每 240ms 一次，在途跳过，每次重读最新文本）而不是每次增量排一次防抖——后者在持续流式下会被不断推迟，页面长时间停在原始 Markdown 符号上。
- **回合结束后的迟到事件**：`agent-stream` 的最后一个增量可能在 `agent_send_message` 返回之后才到，之前会在正式消息末尾多出一个字符（走查里见过多出的「?」）。`AgentPage` 用 `turnOpenRef` 门住三个事件监听器：`beginTurn` 打开、`endTurn` **同步**关闭（不能等 React 提交），关着时的事件直接丢弃。
- **过程线的展开态跟回合走**：`Trail` 以 `useState(live)` 起步——回合进行中出现的步骤直接展开，回合结束换成正式消息后收起；不另外存状态。
- **同一时刻只有一处 `data-agent-activity-text`**：`livePhase` 在有工具执行中时返回 `null`，输入区上方的状态行让位，进度写在过程线摘要上——否则页面上有两个加载圈。
- **对话容器始终在**：`AgentThread` 在空状态时也渲染 `role="log"` 的容器（读屏软件要一个一直存在的 live region；走查脚本也是应用启动后就订阅它）。
- **会话顺序在后端定**：`agent::session_summaries` 按 `updated_at` 倒序（并列按 `created_at` 升序），前端照排。
- **失败原因翻成人话**：助手进程 `runtime::friendly_failure` 把 rig 的英文失败原因按关键词归类成一句能照着做的话（连不上 / 凭据被拒 / 限流或额度 / 找不到地址或模型 / 超时 / 超出上下文窗口 / 返回内容异常 / 其它），**第一行中文、换行后附原文开头（≤400 字）**。关键词取自 rig-core `ProviderError` 的 Display 文本（`HttpError:` / `invalid authentication:` / `UrlError:` / `JsonError:` …）与 reqwest 的状态行（`401 Unauthorized` / `404 Not Found`）。前端 `errorParts` 分两段排（原文小号次要文字），对话导出对错误的每一行都加 `>` 引用。
- **浮层菜单项**加了可选 `icon` 与 `meta`（`FloatLayer.MenuItem`）：对话菜单的对勾与「最近用过」时间靠它们，菜单组件仍只有一套。
- **走查脚本的选择器跟着变了**：助手回答在 `.agent-md`（不是气泡），工具行在过程线里（`data-role="tool"` / `"tool-live"`，`data-tool-name` 不变）；**回合结束后过程线收起，步骤不在 DOM 里**，要断言步骤先点 `.agent-trail-head` 展开。

## 29. 从印象笔记导入笔记（2026-12-27，所有者要求）

界面口径见 ui-design S24；验收记录 `docs/reports/evernote-import-2026-12-27.md`。所有者选定的三项取舍：只做 `.enex`；笔记本 / 标签记在正文末尾；保留原来的创建与更新时间。图片与附件**不导入**（产品文档把附件排除在外——这是所有者批准的导入扩展，不是附件系统）。**认的是内容不是扩展名**：印象笔记导出的 `.notes` 是同一种结构；但印象笔记 2022 年起导出的 `.notes` 把正文加密了（`content encoding="base64:aes"`，密钥不公开），这种文件整个拒绝并说明原因（§29.4）。

### 29.1 分层与管线

- **解析与转换（`chronote-markdown`）**：新依赖 `quick-xml = "0.42"`（已在依赖树里：tauri-codegen → plist，不新增包；开 `escape-html` 让它认 HTML 命名实体）。
  - `enex.rs`：`parse_enex(BufRead) -> EnexExport` 用 `read_event_into` **流式**读，`<resource>` 里的 `<data>` / `<recognition>` 只跳过、不进内存；按「父路径 / 元素名」把文字记进当前笔记或资源。根元素不是 `en-export` → `EnexError::NotEnex`；XML 坏掉 → `EnexError::Malformed`；`content` 带 `encoding`：`base64:aes`（印象笔记的加密导出）→ `EnexError::Encrypted`，其它值 → `EnexError::UnsupportedEncoding`，两种都在读到第一个 `content` 的开始标签时就返回、不读后面的密文；标签没闭合是容错的（各家客户端导出未必严格）。`enex_stamp` 把 `YYYYMMDDTHHMMSSZ` 换成时简的 RFC 3339 毫秒写法（模块不引 chrono）。`build_import_note` / `compose_import_note` 组装：标题截到上限，正文 = Markdown + 页脚，超上限截断并加「（正文过长，已截断）」。
  - `enml.rs`：`enml_to_markdown(enml, resources)` 先建一棵很小的 DOM，再「块 → 行内」两段递归输出。`escape_plain_text` 是退成纯文字时的兜底转义；`markdown_link` 处理目标里的空格 / 括号 / 尖括号。
- **存储（`chronote-storage::import`）**：`NoteImport { title, body, created_at, updated_at }`；`Db::preview_import`（试运行）与 `Db::import_notes`（整批一个 `BEGIN IMMEDIATE`，逐条 `insert_note_row`，提交后清摘录缓存）用**同一套去重**：键 = 标题（去首尾空白）+ 创建时间，已存在集合含回收站里的笔记，批内重复也算重复；任何一条校验失败整批回滚。`chronote_core::Note::with_stamps` 让创建 / 更新时间取导入来源的值（`Note::new` 改为调用它）。
- **应用壳（`src-tauri/src/import.rs`）**：命令 `notes_import_enex(paths, dry_run)`——校验路径（去空白、去重、必须存在）→ 阻塞线程池里 `read_files` → 试运行走 `preview_import`，或经 `commands::run_snapshot_write_outcome` 写库后 `tools::emit_workspace_changed`（导入来自设置窗口，主窗口靠它重读快照）。结果 `EnexImportReport { files, total, new_notes, duplicates, attachments_skipped, truncated, plain_text_fallback }`，试运行与正式导入是同一个形状。命令 `goto_page(page)`（commands.rs）走托盘「前往」的 `tray::dispatch_menu_action("goto:<page>")`：主窗口切页并到前台，复用它那边恢复向导与未保存编辑的保护。

### 29.2 ENML → Markdown 规则

只输出本 crate 渲染器支持的语法（白名单见 §8；四至六级标题本就降为三级）：

| ENML | Markdown |
| --- | --- |
| `div` / `p`（只含行内内容） | 段落；空的 `<div><br/></div>` 只当分段 |
| `h1`～`h6` | `#`～`###` |
| `ul` / `ol` / `li`（嵌套、`ol start`） | `-` / `N.`，嵌套缩进 |
| 段首或 `li` 开头的 `en-todo` | 勾选列表项 `- [ ]` / `- [x]`；连续的勾选段落并成一条列表 |
| `pre`；`div style="-en-codeblock:true"` | 围栏代码块（后者内层每个 div 一行） |
| `code` / `kbd` / `samp` / `tt` | 行内代码（反引号个数避让内容） |
| `a href` | http(s) → `[文字](目标)`；`evernote://`、`mailto:` 只留文字 |
| `b` / `strong` / `i` / `em`；`span` / `font` 的粗体 / 斜体样式 | `**` / `*`（相邻的两个强调用不同的标记符，避免连成 `****`） |
| `u` / `s` / `del` / `sup` / `sub` / 颜色字号 | 纯文字 |
| `blockquote` | `> ` |
| 简单 `table` | GFM 表格（第一行当表头，`align` → 对齐）；有合并单元格或块级内容时退成一段一行「a · b · c」 |
| `br` | 行尾 `\` 硬换行 |
| `en-media` | 「（图片未导入：文件名）」「（附件未导入：文件名）」；资源按类型 + 出现顺序对上 `<resource>` |
| `en-crypt` | 「（加密内容未导入）」 |
| `hr`、`img` | 不输出 / 只留替代文字 |

空白按 HTML 规则折叠（`pre` 内除外；不间断空格保留）。**转义按「够用就行」**：正文在时简里就是 Markdown 源码，只转当前上下文里会被当成语法的东西——`\ * _ \` [ ]`、像标签或实体的 `<` `&`、表格单元格里的 `|`、行首的 `# > - + 1.`。`<` 必须转：渲染器会把原始 HTML 整段丢掉，正文里的 `<div>` 字样不能被吞。集成测试里有一条不变量：样例笔记本转出来的每条正文经 `render_reported` 都不产生降级说明。

### 29.3 页脚、上限与错误策略

- 页脚：空一行 + `---` + 斜体「来自印象笔记 · 笔记本：X · 标签：a、b」（笔记本名 = 文件名去扩展名；没有的不写）+ 网页剪藏的「原文链接：[链接](链接)」。
- 上限沿用产品规则（标题 200、正文 100,000 个标量；壳侧把 `limits` 传给纯逻辑层）：标题截断，正文截到上限并加「（正文过长，已截断）」，都计入 `truncated`。
- 时间：导出文件里的时间解析不出来时用导入那一刻；更新早于创建时按创建时间算。
- **文件级问题整次失败、不写任何东西**：路径不存在、不是导出文件、XML 坏掉（比如导出到一半断掉）、正文加密 / 不认的编码、**正文非空却连一个标签都没有**（那就不是 ENML——退成纯文字只会把乱码导进来；壳侧 `read_files` 守着）。**笔记级问题降级**：正文像标记但不是合法 XML（坏字符引用之类）→ `web::html_to_text` 退成纯文字（再过 `escape_plain_text`）并计入 `plain_text_fallback`；既没标题也没正文的空条目直接不计。
- 走查钩子与样例：`debug_set_dialog_path` 只预设一个路径（多文件场景直接调命令验证）；`settings-window.test.mjs` 断言卡片与入口按钮存在。样例在 `fixtures/enex/`（`工作.enex`：三条笔记，含资源、加密块、表格、代码块；`空笔记本.enex`、`不是导出.enex`、`坏文件.enex`、`加密导出.notes`：印象笔记的加密导出，密文是占位串），Rust 集成测试与走查脚本共用。走查脚本设 `CHRONOTE_ENEX_REAL=<路径>` 时再拿一个真实导出文件走一遍试运行（只看结论与耗时，内容不进脚本、不进日志）。

### 29.4 真实导出文件核对（2026-12-27）

所有者从印象笔记导出了一个真实笔记本交给导入器试跑（32 MB，26 条笔记，2012–2021 年）。结论：

- 结构与解析器的假设一致：元素路径只有 `en-export/note/{title, content, created, updated, tag, note-attributes/{author, source, source-url}, resource/{data, mime, width, height, recognition, resource-attributes/{file-name, source-url, timestamp, camera-make}}}`。`resource-attributes` 下也有 `source-url`（资源自己的来源网址）——解析器按完整路径取值，不会把它当成笔记的原文链接。**26 条里只有 3 条有 `<updated>`**：缺更新时间的按创建时间算，29.3 的兜底正好覆盖。
- 但 26 条的正文**全部**是 `content encoding="base64:aes"`：印象笔记 2022 年起只导出加密的 `.notes`（密钥不公开，Obsidian / Bear 等同样读不了）。导入器对这种文件整个拒绝并说明原因。修正之前它会落到「退成纯文字」的兜底、把 26 条密文当正文导进去——**单条降级的兜底只能给「像标记但坏了」的正文用**，这是真实文件试跑补上的约束（样例文件是照格式手做的，没有这个属性）。
- 导入器不做解密。要从印象笔记账号拿到没加密的 `.enex`，已知的路是开源工具 `evernote-backup`（`init-db --backend china` → `sync` → `export <目录>`，按笔记本各出一个 `.enex`，时间与标签都在）；装不装是所有者的决定。验证记录见验收记录 §7。所有者随后选了时简自己做（开发者 Token，§30），这条路留作备选。

## 30. 从印象笔记账号导入（开发者 Token，2026-12-27，所有者要求）

界面口径见 ui-design S25；验收记录 `docs/reports/evernote-account-import-2026-12-27.md`。这是 §29.4「印象笔记 2022 年起只导出加密的 `.notes`」的出路：不走文件，时简用所有者的**开发者 Token**（印象笔记网页版 Developer Tokens 页面生成，约 7 天过期）经官方云接口只读取回笔记，再走 §29 同一条管线。它是 AGENTS「不做账号 / 同步」的**唯一例外**，边界是：只读、一次性、不保存 Token、不做同步。参考实现是开源的 `evernote-backup`（MIT）——协议与调用照它核对，代码从 Thrift 二进制协议起自己写。

### 30.1 协议与调用

- **传输**：EDAM over Thrift。`POST https://app.yinxiang.com/shard/{分片}/notestore`，请求体与响应体都是 Thrift **二进制协议**（头 `accept / content-type: application/x-thrift`，另带 `x-feature-version: 3`）；URL 只在 Rust 里（守卫第 3 条）。客户端是 `reqwest::blocking`，与 `web.rs` 的外联客户端同一写法（跟随系统代理，**不**加 `.no_proxy()`），UA `Chronote/<版本> (developer-token import)`——实测开发者 Token 不需要伪装成官方客户端。
- **`src-tauri/src/thrift.rs`**：二进制协议的最小编解码。写消息头用严格模式（`0x8001_0000 | 类型`、方法名、序号），读兼容严格 / 非严格；结构体按「类型 + 字段号」逐个读，不认识的字段按类型递归跳过（深度上限 64）；所有读取做边界检查（长度非负且不超过剩余字节、元素个数不超过剩余字节），坏数据返回 `ThriftError`，不 panic。`Writer::i64 / list / map` 与 `Reader::boolean` 线上用不到，只在单测里（`#[cfg(test)]`）。
- **`src-tauri/src/edam.rs`**：Token 解析与过期检查（`S=` 分片、`E=` 十六进制毫秒；缺字段或分片不是 `s` + 数字 → 格式不对；过期在发请求之前就判断）；只读客户端 `EdamClient` 与五个调用（参数编号对照官方 SDK 的 argspec 核过）：

| 调用 | 参数（字段号） | 取什么 |
| --- | --- | --- |
| `listNotebooks` | 1 Token | 自己的笔记本：GUID（字段 1）、名字（2） |
| `listTags` | 1 Token | 标签 GUID（1）→ 名字（2） |
| `findNoteCounts` | 1 Token、2 `NoteFilter`（空）、3 `withTrash = false` | 一次拿到各笔记本条数（`NoteCollectionCounts` 字段 1：map<string, i32>） |
| `findNotesMetadata` | 1 Token、2 `NoteFilter{4 notebookGuid}`、3 offset、4 maxNotes = 250、5 `NotesMetadataResultSpec{2, 6, 7}` | 按笔记本分页列笔记的元数据（`NotesMetadataList`：2 总数、3 本页） |
| `getNote` | 1 Token、2 GUID、3 withContent = true、4～6 = false | 一条笔记的正文与资源的类型 / 文件名（`Note`：1 GUID、2 标题、3 正文、6 / 7 / 8 创建 / 更新 / 删除、11 笔记本、12 标签、13 资源、14 属性；`Resource`：4 MIME、11 属性里的 10 文件名；`NoteAttributes`：13 作者、14 来源、15 原文链接） |

  响应的结果结构体：0 成功、1 `EDAMUserException{1 errorCode, 2 parameter}`、2 `EDAMSystemException{1 errorCode, 2 message, 3 rateLimitDuration}`、3 `EDAMNotFoundException`；消息类型是 Exception 时是 `TApplicationException{1 message}`。
- **重试与限流**：传输层问题（连接 / 超时 / 5xx / 429）最多 6 次，0.5 s 起翻倍、封顶 8 s；请求过 `RequestGate` 全局限速（所有线程合计 1.5 秒一次）。**限流按「API Key + 用户」每小时一个窗口、整点重置，次数不公布**——实测这个账号约 490 条/小时（2026-12-28：456 条 + 几次元数据后即被要求等到下一个整点；间隔只影响节奏、不影响配额）。撞上限流：全体暂停到服务端说的时刻再继续（进度面板显示「印象笔记限制了请求频率，约 N 分钟后继续…」，暂停期间每 5 秒刷新倒计时），并把间隔放慢（封顶 3 秒）；暂停上限 70 分钟（按小时的正常等待都在其中），每次暂停计一次、超过 12 次或要求等超过 70 分钟 → 交给编排层体面中止。
- **错误映射**（都是能照着做的中文）：`BAD_DATA_FORMAT / INVALID_AUTH / AUTH_EXPIRED` 且参数是 `authenticationToken` → Token 格式不对 / 无效 / 已过期（都指回「开发者 Token 页面重新生成」）；`PERMISSION_DENIED` → 没有权限；系统异常 → 请求受限或「印象笔记返回错误（码）文案」；传输错误 → 「连不上印象笔记…请检查网络或代理」；响应读不懂 → 「可能是接口变了」。服务端回传的文字进文案前先把 Token 换成 `***`（`edam::scrub`）。

### 30.2 编排（`src-tauri/src/import.rs`）

- 与文件导入共用 `prepare_note`（ENML → Markdown、纯文字兜底、截断、时间兜底）：EDAM 的笔记经 `to_enex_note` 变成 `EnexNote`（标签按 GUID 换成名字、资源只留类型与文件名），页脚用**印象笔记里真实的笔记本名**；毫秒时间戳先写成 `YYYYMMDDTHHMMSSZ` 再走 §29 的换算，两条入口落库的格式完全一致。
- 命令 `evernote_notebooks(token)`：`listNotebooks` + `findNoteCounts`，只列有笔记的笔记本，按条数降序。
- 命令 `notes_import_evernote(token, notebooks)`：
  1. `reading`：所选笔记本的笔记列表（只有元数据）与标签名；
  2. 用 `Db::import_new_flags`（存储层；去重规则只有 `mark_new` 这一处，`preview_import` / `import_notes` 都走它）按「标题 + 创建时间」标出哪些没导入过，**只给这些下载正文**——导过一次之后再导，几秒钟就完；回收站里的（`deleted` 非空）直接不算；
  3. `downloading`：2 个 `spawn_blocking` 线程各建各的客户端并发 `getNote`（速率由闸门统一管），连续分段分活；进度经 `evernote-import-progress` 事件（`emit_to("settings")`，≥150 ms 或完成时才发）报给设置窗口；一个线程出错就置位取消标记，其它线程干完手头这条就停；撞上限流由第一个撞上的线程安排**全体暂停到下一个整点**（≤70 分钟自动等，进度面板倒计时；暂停次数超过 12 次或要求等超过 70 分钟才中止）；
  4. `saving`：写入线程攒够 200 条就提交一批（单事务 + 重建快照 + `workspace-changed`），下载结束后把剩余的写完。限流等得起就一路导完（2562 条约 5 小时、经历约 5 次暂停）；真正中止时已写入的保留，报告带 `interrupted`（原因 + 还剩多少条，再导一次接着导）。
- 结果复用 `EnexImportReport`（`file` / `notebook` 都填笔记本名，`total` 含没下载的重复条目），完成面板与文件导入是同一张。
- **Token 的去向**：只经命令参数进 Rust（解析成 `DeveloperToken`——`Debug` 手写、不打印原文；错误文案里出现 Token 的地方换成 `***`）；前端把它放在不受控的输入框与几张面板的闭包里，不进组件状态、面板一换就没了。不落盘、不进日志（日志只记「几个笔记本、共几条、要下载几条 / 新导入几条、跳过几条」）。界面里不出现带协议头的地址（守卫第 3 条），Token 页面的地址只写主机与路径。

## 31. 笔记本与标签（印象笔记式结构，2026-12-29，所有者要求）

界面口径见 ui-design S26；验收记录 `docs/reports/notebooks-tags-2026-12-29.md`。背景：§29 / §30 导入把笔记本与标签压成了正文末尾的一行页脚（`*来自印象笔记 · 笔记本：X · 标签：a、b*`），所有者要求「结构跟印象笔记中一致——可以创建不同的笔记本，每个笔记本下面可以创建多份笔记，每份笔记可以设置标签，有标签管理」。两项取舍已确认：**存量已导入笔记自动迁移**（升级打开时从页脚还原真实结构并删掉页脚文字）；**删除笔记本时里面的笔记移入默认笔记本**（不丢笔记）。这是首版刻意平铺之后所有者批准的形态变更（AGENTS §6 的例外条款已同步）。

### 31.1 数据模型与迁移（schema v3）

- `SCHEMA_VERSION = "3"`。新表：`notebooks(id, name UNIQUE, created_at)`、`tags(id, name UNIQUE, created_at)`、`note_tags(note_id → notes ON DELETE CASCADE, tag_id → tags ON DELETE CASCADE, PK(note_id, tag_id))`；`notes` 加 `notebook_id TEXT REFERENCES notebooks(id)`（SQLite 不能给现存表加 NOT NULL 列，迁移事务里回填，代码路径保证必填）+ `notes_notebook` / `note_tags_by_tag` 索引。每条笔记**恰好属于一个**笔记本（无层级、不做笔记本组）；标签多对多、纯文本、无颜色。
- 迁移臂 `Some("1") | Some("2")`：单事务里先（v1）补 `note_revisions`，再建三张表 → 建 / 取回默认笔记本并写 `meta.default_notebook_id` → 全部存量笔记回填默认笔记本 → **页脚迁移**（§31.2）→ 升版本号。未知版本照旧拒绝（测试里的「不支持版本」断言从 3 改成 4）。
- **默认笔记本「笔记」**：id 记在 `meta.default_notebook_id`（meta 不进备份），缺失 / 悬空时回退最早的笔记本，一个都没有就重建「笔记」。可重命名、不可删除（删除返回 validation：「默认笔记本不能删除。可以把其他笔记本里的笔记移进来，或先重命名。」）。
- core：`Notebook` / `Tag`（全文，备份用）、`NotebookSummary` / `TagSummary`（快照用，`notes` 是活笔记计数）；名字规则同一处 `limits::validate_structure_name`（去首尾空白、非空、最多 50 个标量，同名唯一由数据库约束）。`Note` / `NoteSummary` / `NoteListRow` 增 `notebook_id: String` 与 `tags: Vec<String>`（标签名，按名排序），`Workspace` 增 `notebooks` / `tags` 两个摘要列表（按名排序）——serde 用 `#[serde(default, skip_serializing_if = …)]` 复用 §19 的兼容技巧：旧备份 / 旧快照没有这些字段 → 缺省空 → 空时不序列化，**v1 / v2 备份与合约夹具的规范化字节不变**（夹具未重生成即通过）。

### 31.2 页脚迁移（`chronote-storage/src/footers.rs`）

v0.2.11 及之前两条导入入口写在正文末尾的页脚格式完全确定（`enex::compose_import_note` 生成）：`正文 + "\n\n---\n" + "*来自印象笔记( · 笔记本：X)?( · 标签：a、b)*" + ("\n原文链接：…")?`，其后可能还有截断标记「\n\n（正文过长，已截断）」。`parse_trailing_footer` **只锚定在正文末尾**且要求整段结构完全吻合——不吻合返回 `None`，绝不动用户手写的正文（重复段 / 未知段 / 缺 `---` 前缀都不认）；名字按导入时的 `escape_plain_text` 反转义（去掉 ASCII 标点前的反斜杠）。迁移（`migrate_note_footers`）逐条扫描：匹配就建 / 取回同名笔记本与标签、回填 `notebook_id`、写 `note_tags`，正文剥掉 `---` 与斜体行——**原文链接行与截断标记保留**（链接是内容来源不是结构，丢了找不回；空行接回成独立段落，渲染成单独的 `<p>`）。只有页脚的空正文清空。没有页脚的笔记不动。同一段代码服务两条路径：schema v2→v3 迁移与「恢复 v1 / v2 备份」（§31.4）。

### 31.3 存储读写

- **移动与打标签不动 `updated_at`**（是元数据不是内容，列表顺序保持稳定；测试守着）。
- `notebooks.rs`：`ensure_default_notebook_tx`（meta → 最早 → 重建）、`ensure_by_name_tx`（导入与页脚迁移用，宽松规范化：trim、截 50、空名回落默认）、`notebook_create / notebook_rename`（同名冲突 → validation「已存在同名笔记本。」）、`notebook_delete`（里面的笔记**含回收站里的**全部 `UPDATE notes SET notebook_id = 默认`，然后删行；返回移入条数）。
- `tags.rs`：`ensure_by_name_tx` / `ensure_exact_tx`、`tag_rename`（标签行只有一份名字，改一次全库生效）、`tag_delete`（`note_tags` 级联摘除，不动笔记）、`note_tags_set(note_id, names)`（整组替换：去重、不存在的就地创建；最终以传入顺序为准）。
- `notes.rs`：`create_note` 进默认笔记本；`create_note_in`（指定笔记本，不存在 `NotFound`）；`note_move`（只改归属）；列表与 `find_note` 带 `notebook_id` / `tags`（标签一条 JOIN 批量取）。`links.rs` 的 `create_note_linked` 加可选 `notebook_id` 参数（None → 默认）。**摘标签不删标签行**：计数归 0 的标签保留（可在标签管理里显式删除，也方便再次贴上）。
- `import.rs`（存储）：`NoteImport` 增 `notebook: String` + `tags: Vec<String>`，导入在同一事务里解析 / 创建笔记本与标签；去重键（标题 + 创建时间）**不变**。
- `backup.rs`：`VERSION = 3`、`MIN_VERSION = 1`；`BackupData` / `BackupCounts` 增 `notebooks` / `tags` / `note_tags`（`default + skip_serializing_if`，旧文件校验和不变）；校验加形状（名字规则、时间戳）与引用检查（id / 名字唯一、`note_tags` 两端存在且不重复、笔记的非空 `notebook_id` 必须指向备份里的笔记本）；旧版本备份的数据里出现这些段 → 拒绝（照 note_revisions 的先例）。**恢复顺序** notebooks → tags → tasks → notes → note_tags → revisions → links，清表按外键反向；v1 / v2 的笔记缺归属 → 恢复时进重建的默认笔记本，`version < 3` 时在事务里跑页脚迁移。备份**包含**默认笔记本本身（整体替换后 id 不变、meta 里的默认指向仍然有效；meta 里记的 id 若不在备份里就落到最早笔记本）。

### 31.4 应用壳

- 两条导入入口不再写页脚：`ImportNote` 改为携带 `notebook` / `tags` 结构字段，网页剪藏的原文链接行保留在正文末尾（空行分段；印象笔记自己的内部链接 `evernote:///…` 不是网址，不写）。页脚相关断言全部改写（markdown crate 单测 / 集成测试 / 壳测试 / 两个走查脚本）。
- 新命令 7 个（全部走 `run_snapshot_write`，不触碰 `updated_at`）：`notebook_create` / `notebook_rename` / `notebook_delete`（返回移入条数）/ `note_move` / `note_tags_set`（返回最终标签名）/ `tag_rename` / `tag_delete`；`note_create` 加可选 `notebookId`（缺省 / 为空 / 不存在 → 默认笔记本；「从任务新建并关联」同样带）。`tools.rs` 不加工具（34 个不变）：`get_note` / `list_notes` 的输出自然带上结构。

### 31.5 界面（S26）

- **笔记页三栏**：`notes-layout` 最左加笔记本 / 标签栏（`--notebooks-w: 190px`，列表头 chevron 可收起；窄窗 < 1100px 用 `matchMedia` 默认收起）：「全部笔记」（总数）→ 笔记本列表（名字 + 活笔记数，行尾 more 浮层：重命名 / 删除）→ 底部「新建笔记本」（就地输入，Enter 提交、Esc 取消，错误就地显示）→ 分隔的「标签」区（名字 + 计数，点按筛选）→ 底部「管理标签」。
- **列表筛选纯客户端**（`ui/src/notes/noteFilter.ts`，`node --test` 直测 7 项）：笔记本 × 标签 ×（已有的）搜索结果取交集；顺序不动（排序口径只在后端）。列表头显示当前范围（`全部笔记` / `工作` / `#核心` / `工作 · #核心`）与范围内条数；选了范围时出现可清除的范围芯片。
- **笔记面板**：标题下加结构条——笔记本芯片（点击开选择器浮层）+ 标签芯片组（× 摘除）+「标签」入口。选择器（`StructurePickerFloat`，笔记本 / 标签共用一种浮层）照关联选择器：搜索过滤 + 候选行带计数与「当前」标记 + 就地新建（搜索词即名字，Enter 有精确匹配选它、否则新建）。标签再点一次 = 摘除。
- **标签管理 sheet**：全部标签（按名排序）+ 计数，每行就地重命名（Enter / Esc）与删除；改名全库生效（标签行只有一份名字）。sheet 体经 `getTags` 实时读快照（动作成功后本地重渲染跟上，不等下次整读）。
- **本地快照补丁也要带计数**：`applyNoteSummary`（新建 / 回收站等单条更新）就地重算 `notebooks` / `tags` 的活笔记计数，侧栏不用等下次整读快照；`reuseNoteRows` 的行复用比较补上 `notebook_id` / `tags`（移动 / 打标签不改 `updated_at`，不比较的话筛选会读到旧行）。
- **不动 `updated_at` 的连带**：列表顺序在移动 / 打标签后不变；范围筛选（含搜索结果）即时生效。

### 31.6 已知边界与不做

任务不参与标签；不做层级笔记本组、标签颜色、批量移动 / 多选打标签；助手不新增笔记本 / 标签管理工具（工具数 34 不变）；`.enex` 与 Token 导入的笔记本 / 标签直接进结构（去重键不变，再导一次只补没导过的）。导出的 Markdown 不带笔记本 / 标签（§26 的口径未动）。恢复 v1 / v2 备份的页脚迁移与 schema 升级共用同一段解析（§31.2），所以「恢复旧备份」也能把页脚还原成结构。

## 32. 回答里的笔记链接与定位（2026-12-30，所有者要求）

界面口径见 ui-design S27；验收记录 `docs/reports/note-links-2026-12-30.md`。背景：v0.3.0 把笔记组织成了笔记本 / 标签结构，但助手回答里提到的笔记仍是普通文字——工具结果（create_note / get_note / list_notes）明明把笔记 id 给了模型，界面却没有用。所有者要求三层能力：①回答里的笔记引用是可点的链接；②点击自动切到笔记页并打开那一篇（挪开挡路的筛选与搜索）；③引用精确到章节或某句原文时，滚动定位并高亮。取舍由所有者选定：**显式链接（教助手语法）+ 前端《标题》精确匹配兜底**；定位做**章节锚 + 文字摘录定位**。这同时是 v0.2.9 批准时「引用笔记任务」的**输出侧**半件（输入侧 @ 引用另批）。

### 32.1 链接语法与渲染白名单

- 语法（也是助手提示词里的约定，规则 10）：`[《标题》](chronote-note://<笔记id>)` 跳到笔记；`…#h=<URL编码的章节标题>` 滚到该章节标题；`…#t=<URL编码的一句原文（连续片段、≤40 字）>` 查找该句并高亮。id 一律来自工具结果；提示词明确「不要为不存在的笔记编造链接」。
- 渲染白名单（`chronote-markdown::is_allowed_url`）新增 `chronote-note://` 分支：scheme 后非空、不含空白 / 控制字符 / 引号 / 尖括号 / 反引号即放行；其余协议照旧降级纯文字，不产生任何降级说明。**红线 §8 的「链接仅 http/https」据此修订为「链接仅 http/https 与 chronote-note://」**——后者只由前端拦截做应用内跳转，零网络行为不变（守卫第 4 条照旧拦 `http://` 字面量，不受影响）。`escape_href` 会把未编码的中文锚自动百分号编码，所以提示词里的「URL 编码」是「最好如此」而不是硬要求。

### 32.2 前端：兜底、点击与跳转

- **纯逻辑** `ui/src/shared/noteLinks.ts`（node --test 直测）：`parseNoteLinkHref`（id + `#h=` / `#t=`；锚先 `decodeURIComponent` 再回退原文；空锚 / 未知锚退化为只跳笔记）、`findTitleRefs`（找《精确标题》的出现区间，含书名号；多重名最长优先；部分匹配不误伤）。
- **标题兜底** `ui/src/agent/noteRefLinks.ts`：渲染完成后在回答容器上 TreeWalker（跳过 `code` / `pre` / `a`）把《精确标题》包成 `<a class="note-ref" data-note-id>`；流式每拍重渲染都会重跑，重复调用安全。
- **点击委托** `AgentMarkdown`：容器 onClick——`data-note-id` 与 `chronote-note://` 走 `onOpenNoteLink`（preventDefault），http(s) 走既有 `openLink`（顺带补上「回答里的外部链接点了没反应」的缺口）。`onOpenNoteLink` 由 AgentPage 包装：App 层 `openNoteLink` 返回**失败文案**（引用不存在 / 在回收站——这两种发生在助手页，App 的通知条不在本页），AgentPage 用自己的通知条显示；跳转本身：`withNoteGuard`（未保存三选）→ 范围里看不到才清范围（`noteInScope`）、有搜索词才清搜索 → `applySwitch("notes")` + `loadNote`（复用 openReviewNote 先例）→ 预览就绪后定位。
- **定位** `ui/src/notes/locateInPreview.ts`：轮询等预览渲染完成（250ms × 20，超时提示），在 `#note-preview` 里——章节按 h1–h3 文字精确匹配（退化「包含」）；文字在文字节点内按「去空白归一化」查找命中并包 `<span class="locate-hit">` 滚动居中（高亮持续到下一次渲染），文字被行内样式拆散时退化为段落级滚动。没找到给提示（「没找到章节「X」」），不假装成功。打开的笔记已在预览模式（S15 默认），编辑态先切预览再定位。

### 32.3 边界

笔记正文里的互链不做；外部 Agent / MCP 不做（链接语法只约束内置助手的回答）；输入侧「@ 引用笔记」（v0.2.9 遗留）另批。助手工具数量不变（34 个）。

## 33. 个人知识库：结构与链接（方向 A + B，2027-01-01，所有者批准）

界面口径见 ui-design S28；验收记录 `docs/reports/knowledge-base-2027-01-01.md`。背景：所有者在 2027-01-01 提出「设计个人知识库」，并让从 GitHub 找灵感——要一个**给人用、也对个人助理型 Agent 友好**的知识库。调研（Obsidian 的反向链接 / 未链接提及 / 嵌套标签 / 保存搜索；Logseq、Anytype 的标签即类型；思源、Trilium；Basic Memory 的「Markdown 正文 + MCP」双接口；Khoj 的本地检索）后定了三层方向：**A 结构与链接**（本批全做）、**B Agent 检索层**（本批做 `get_note_outline` 与提示词联动）、**C 语义层**（向量检索，缓行）。所有者选定的取舍：未链接提及按「标题 + 《书名号》引用」判定；笔记互链**写进正文**（正文是唯一真相，不另设可编辑的链接关系）；本批做方向 A 全做。

这是又一次所有者批准的边界扩展：AGENTS §6 的「不扩展成层级笔记本组 / 工具数 34 不变」与技术方案 §32.3 的「笔记正文里的互链不做」据此修订；数据库结构变更（schema v3 → v4、备份格式 v3 → v4），升级后首次打开自动迁移（先建 `note_links` 空表再整库回填），**回滚方式：恢复升级前的备份**（每日本地快照 / 手动备份都可）。

### 33.1 数据模型与迁移（schema v4）

- **`SCHEMA_VERSION = "4"`**。新表（`NOTE_LINKS_SQL`，同时并进全新库的 `SCHEMA_SQL`）：

  ```sql
  CREATE TABLE note_links (
    id           TEXT PRIMARY KEY,
    from_note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    to_note_id   TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    anchor       TEXT NOT NULL DEFAULT '',      -- `h=…` / `t=…` 原样（不含前导 #）；无锚为空串
    created_at   TEXT NOT NULL,
    UNIQUE (from_note_id, to_note_id, anchor)   -- 同来源同目标同锚只一行
  );
  CREATE INDEX note_links_from ON note_links(from_note_id);
  CREATE INDEX note_links_to   ON note_links(to_note_id);
  ```

- **正文是真相，`note_links` 是派生索引**：正文里 `[文字](chronote-note://<id>[#h=…|#t=…])` 的 Markdown 链接是唯一可编辑的真相；保存 / 新建 / 恢复历史版本 / 导入 / 恢复备份时由 `sync_note_links_tx`（或 `backfill_links_tx`）从正文重新解析并整组替换该来源的行（`DELETE FROM note_links WHERE from_note_id = ?` 再逐条 `INSERT OR IGNORE`）。**目标笔记永久删除时索引行随外键级联消失；指向不存在 / 已删除笔记的链接不建索引行、正文原样保留**（正文里点击时由 `openNoteLink` 提示「引用了不存在的笔记」）。目标在回收站 → 行还在，面板标灰（`broken`）。
- **迁移链重构（三陷阱）**：`migrate()` 原来的 `Some("1") | Some("2")` 臂直接写 `SCHEMA_VERSION`，升到 4 后必须变成真正的链式：`Some(version @ ("1" | "2" | "3"))` 单事务里——`version == "1"` 先建 `note_revisions`（1→2）；`version == "1" || version == "2"` 再建笔记本 / 标签三表、回填默认笔记本、跑页脚迁移（2→3）；**所有分支**最后建 `NOTE_LINKS_SQL` + `backfill_links_tx`（3→4）→ 写版本号 4。测过的坑：① 不能只把 `Some("3")` 追加为新臂而让 v1/v2 臂继续直接盖版本号 4（那样会跳过 3→4）；② 另一处同类陷阱在备份恢复：`restore_backup` 的 `from_v3` 必须写成**字面量** `version >= 3`，不能写成 `>= VERSION`——否则恢复 v3 备份会在 v4 上误跑页脚迁移（把用户正文里像页脚的字吃掉）；回归测试 `schema_v3_database_migrates_to_v4_backfilling_link_index_without_footer_migration` 与 `restoring_v3_backup_backfills_links_without_footer_migration` 守着；③ `ui/src/shared/contract.ts` 的 `BackupCounts` 镜像从 v0.3.0 起就漏了 `notebooks` / `tags` / `note_tags` 三个字段（过期镜像），本批顺手补齐并加 `note_links`。
- 回填：`backfill_links_tx(tx, now)` 先 `DELETE FROM note_links`，再扫全库 `(id, body)` 逐篇 `sync_note_links_tx`；幂等，逐篇建的索引行 `created_at` 取迁移时刻。

### 33.2 存储读写

- `note_links.rs`（存储）：`parse_note_links(body) -> Vec<OutgoingLink { to_note_id, anchor }>` 用 `pulldown-cmark` 事件流（只认 `Event::Start(Tag::Link { dest_url })`，代码块 / 行内代码天然不算；与渲染白名单同一套解析器，不用正则）；scheme 大小写不敏感、id 去空白、空 id 丢弃、同目标同锚去重；锚原样保留（未解码——定位由前端做）。`sync_note_links_tx(tx, note_id, body, now)`；`links_to_tx` / `links_from_tx` / `link_by_id_tx`；`strip_links_to(body, target)` 用 `into_offset_iter` 拿到每个指向目标格的链接的字节区间（从后往前替换成链接文字 `[《甲》](…)` → `《甲》`），不动别的链接。
- `Db` 方法：`note_links_around(note_id) -> (Vec<NoteLink>, Vec<NoteLink>)`（反向、正向）；`note_link_add(note_id, target_id, target_title, now)`（把来源正文里**第一处**该目标的提及改成链接：优先 `《标题》` 整段换成 `[《标题》](chronote-note://<target>)`，其次裸标题；正文已含指向同一目标的链接则不动、返回 `false`；走 `update_note` 路径 → 旧内容记历史版本、`updated_at` 更新、索引同步）；`note_link_remove(link_id, now)`（`strip_links_to` 后走 `update_note`，同样记历史版本）。
- `mentions.rs`（新）：「未链接提及」——`Db::note_mentions(note_id)`：目标须存在且不在回收站（否则空）；先查 `note_links` 得到「已链接到目标」的来源集合；`scan_live_bodies` 用一条 `SELECT id, body FROM notes WHERE deleted_at IS NULL AND id != ?2 AND body LIKE ?1 ESCAPE '\'` 粗筛（`escape_like` 转义 `\ % _`），再在 Rust 里精确判定：`body.find("《标题》")` 优先 → `MentionKind::Bracketed`，否则 `body.find(title)` → `MentionKind::Title`（同一篇两种都有取书名号）；排除自己、排除已链接的来源（**已链接的来源整篇不再算未链接提及**，哪怕它里面还有没链的裸标题）。摘要 `excerpt_around`：命中前后各 28 个标量、空白折叠成一格、超长加首尾 `…`、命中用 `【】` 包住（书名号命中时包住整个 `《…》`——命中长度按实际匹配段算，不是按标题字数）。**缓存**：`Db.mentions_cache: RefCell<HashMap<target_id, Vec<NoteMention>>>`，命中直接返回克隆；任何笔记的标题 / 正文 / 回收站状态 / 删除变化之后 `clear_mentions_cache()` 整体清空（调用点：`create_note` / `create_note_in` / `update_note(changed)` / `restore_note_revision(changed)` / `trash_note` / `restore_note` / `purge_note` / `create_note_linked` / `import_notes` / `restore_backup` / `perf_seed`）。跨来源的提及天然受别的笔记写入影响，所以是整体清空而不是按 key 失效。
- **分层标签（不改表）**：约定标签名里的 `/` 表示层级（`主题/子主题`；`validate_structure_name` 本来就允许 `/`）。`chronote-core::tag` 加纯函数 `tag_ancestors(name)`（由外向内的祖先名）与 `tag_in_scope(tag, scope_name)`（相等，或按 `/` 段是其子孙：选 `AI` 命中 `AI/硬件`，选 `AI/硬` 不命中 `AI/硬件`）。**`tag_rename` 级联**：在同一个事务里取出全部 `(id, name)`——自己改成新名，所有 `旧名/…` 的子孙改成 `新名/…`（后缀保留），新名超过 50 个标量 → validation「重命名后的子标签名超过 50 个字。」，目标名与改名集合之外的已有标签冲突 → validation「已存在同名标签。」，任一步失败整体回滚。笔记上的标签不受影响（`note_tags` 引用 `tag_id`，名字只在 `tags` 表里一份，改名全库自然生效）。`tags.rs` 的 `tag_descendant_count` 在前端版本 `tagTree.ts::tagDescendantCount` 里供界面提示。
- `backup.rs`：`VERSION = 4`。`BackupData` / `BackupCounts` 增 `note_links`（`default + skip_serializing_if = "Vec::is_empty"` → 旧校验和不变）；规范化排序键 `(from_note_id, to_note_id, anchor)`；`check_structure` 校验链接：id 非空且唯一、`created_at` 是 UTC 时间戳、两端笔记都在备份的 `notes` 里、三元组不重复；**`version < 4` 的数据里出现 `note_links` → 拒绝**（invalid「旧版本备份的数据里不应包含笔记链接。」）。读库带出全部行（按 `from,to,anchor` 排序）；恢复时先 `DELETE FROM note_links`（在清 notes 前、外键顺序），notes 插完后：备份带链接段 → 逐行 `INSERT`（保留原 id / created_at / anchor）；备份不带链接段（v3 及更早，或 v4 但空）→ `backfill_links_tx(tx, now)` 从正文重建索引。

### 33.3 应用壳与工具

- **`view_note_links` 变 async**（`run_snapshot_write` 之外的只读路径）：`spawn_blocking` 里先在快照读锁下算任务关联（口径仍在 core `view_note_links`）与「快照里哪些笔记还活着」，**释放快照锁后**再拿 `db.lock()`（与写路径的加锁顺序不交叉，避免死锁）——`note_links_around` 取反向链接（来源在回收站 → `broken: true`），`note_mentions` 取未链接提及，填进 `NoteLinksView.note_links` / `mentions`；笔记不存在或在回收站 → 空视图。core 的 `NoteLinksView` 增两个字段，保持 `#[serde(default, skip_serializing_if = "Vec::is_empty")]`——空时旧夹具与校验和不变（夹具未重生成）。
- **新命令 4 个**（原计划的 `note_mentions` / `note_outline` 不单独开 IPC：提及已随 `view_note_links` 返回、大纲只作为工具 `get_note_outline` 的内部实现 `chronote_markdown::outline`——界面没有别的调用点，结构守卫第 8 条不允许没人调用的命令）：
  - `note_link_add(note_id, target_id)` → 目标须存在且不在回收站（否则 NotFound；标题以库里为准，不信前端传的），走 `run_snapshot_write`，返回是否改了正文（改了才重建快照）。
  - `note_link_remove(link_id)` → 同上，返回是否改了正文。
  - `saved_searches_get() -> String`：读 `meta.saved_searches`（形状不合法 / 缺省 → `"[]"`）。
  - `saved_searches_set(json)`：形状校验（不超过 64 KiB、JSON 数组、至多 100 项、每项带非空字符串 `id` 与 `name`）后整串写入 `meta.saved_searches`；不重建快照。`saved_searches` 是 meta 键（照 `agent_sessions` 先例，不加表）；**恢复备份整体替换库（含 meta）后，前端重读一次 `saved_searches_get`**。
- **工具 +1 → 35**：`get_note_outline(note_id)`（只读）返回 `{ note_id, title, headings: [{ level, text }] }`。`chronote-markdown::outline(body) -> Vec<OutlineHeading>` 从**原始 Markdown** 解析标题（h1–h6 保真——渲染时 h4–h6 会降成 h3，不能用渲染后的 HTML 反推；代码块里的 `#` 不算；行内代码 / 强调只取文字、空白折叠、空标题跳过；软换行当一个空格）。`tools.rs` 四处同步（`tool_defs` / `execute_tool` / `is_read_only` / 计数断言 34→35）＋新测试 `get_note_outline_is_a_read_only_tool`（同时断言 `note_link_add` 不是只读工具名）。**提示词规则 10** 补一句「章节标题先用 get_note_outline 拿到，不要凭记忆写 #h= 链接」（`prompt.rs` 测试断言包含 `get_note_outline`）。

### 33.4 前端

- **正文互链可点**：`App.handlePreviewClick` 先认 `chronote-note://`（`isNoteLinkHref` → `parseNoteLinkHref`）→ `openNoteLink(ref)`（复用 §32 全套：离开保护 → 范围里看不到才清范围（`noteInScope` 现在把日期筛选也算进范围）并清搜索 → 切笔记页打开 → 预览就绪后定位章节 / 文字）；失败文案走笔记页自己的 `setNotice`（此时已经在笔记页）。外链仍走 `openExternalLink`；编辑态不处理。
- **反向链接面板**（`#note-links` 区，接在关联任务胶囊之后、两个关联按钮之前）：两组各占整行（`.note-links-group`，`data-links-group="backlinks" | "mentions"`）——「链接到这篇的笔记 N」：来自 `NoteLinksView.note_links`，芯片标题取 `noteTitles`（App 从快照建的全量 id→标题表，含回收站）；来源在回收站（`broken`）→ 划线淡色；点击芯片 `onOpenBacklink(noteId, anchor)` 跳来源笔记（**锚是来源指向「这篇」的章节 / 原句，在来源那篇里没有意义——只跳笔记本身，不定位**）；× 调 `note_link_remove` 解除。 「提到了这篇但未链接 N」：每行 = 来源标题（点击跳转）+ 摘要（`【】` 高亮命中，超长省略）+「转为链接」按钮（`note_link_add(source, 当前笔记)`）。两组都空时整段不出现。
- **解除 / 转为链接之后**：`withNoteGuard`（先落盘当前编辑）→ IPC → `reloadStructure()`（重读快照 + 刷新笔记列表；快照变了 `view_note_links` 的 effect 自然重取，两组随之更新）→ 提示条说明（「已转为链接」「已解除链接」），旧版本在历史版本里可查。解除时若来源正是当前打开的笔记（自链接）→ 重新 `loadNote` 读回改动后的正文。
- **分层标签**：`ui/src/notes/tagTree.ts`（纯函数，node --test 直测）：`buildTagTree(tags)` 按 `/` 分段建树——只有子标签没有同名父标签时**合成 `id: null` 的分组节点**（只作分组，不可选范围）；`notes` 是直接贴着该标签的活笔记数，`total` 是含子孙的合计；`tagDescendantCount(tags, name)`。侧栏 `NotebookRail` 的标签区改为按树渲染：每行缩进 `depth * 14px`、有子节点的行前加折叠箭头（`data-action="tag-toggle"`、`aria-expanded`，折叠状态在组件内 `Set<key>`，默认全展开）；真实标签行显示末段名 + `total` 计数（父标签行显示「含子孙」合计），合成节点是纯文字行（`title="分组（没有同名标签）"`）。`data-tag-path`（完整路径）、`data-depth`、真实行上的 `data-tag-id` 保留给走查。**选父标签的范围**：`noteFilter.ts` 的 `tagInScope` 改为按 `/` 段的前缀匹配（`noteInScope` 用 `row.tags.some(tagInScope)`）；`scopeLabel` 给有子标签的父标签加「（含子标签）」（`#AI（含子标签）`）。标签管理面板（`TagManager.tsx`）也按树形顺序展开（缩进 + 含子孙计数）；重命名正在编辑父标签时显示「将同时重命名 N 个子标签」（`[data-cascade]`）；底部有「按年份批量删除（N 个）」（只挑名字恰好是 4 位数字的**顶层**标签；两段式确认「确认删除 N 个年份标签？只从笔记上摘掉标签，不删笔记。」→ 逐个 `tag_delete`；**年份标签不自动删**——那是用户的数据）。
- **日期筛选**（纯客户端，按本地日历日期）：`noteFilter.ts` 新增 `NoteDateFilter { field: "updated" | "created", kind: "any" | "thisYear" | "lastYear" | "custom", from, to }`、`NO_DATE_FILTER`、`normalizeDateFilter`、`dateFilterActive`、`dateFilterLabel`（`本年（按更新）` / `2026-01-01 ~ 2026-02-01（按创建）` / `2026-01-01 起` / `截至 …`）、`noteInDateFilter(row, date, today)`（时间戳经 `localDateOf` 转本地日期再比年份 / 区间，两端含；没有时间戳的行不命中；与笔记本 / 标签取交集）。`NoteScope` 增 `date?`；`noteInScope(row, scope, today)` / `filterNotes(rows, scope, today)` 多一个 `today` 参数（缺省 `""`）。弹出面板 `NoteDateFloat`（`FloatLayer` 的新 kind `"noteDate"`，App 管状态）：头部摘要（`dateFilterLabel`）+「按哪个时间」（更新时间 / 创建时间两枚 chip）+「时间范围」（任意时间 / 本年 / 去年 / 自定义区间四枚 chip）+ 自定义时的两个 `<input type="date">`（`#note-date-from` / `#note-date-to`，起晚于止时本地校验报红、不应用）+ 底部「清除筛选」（立即应用 `NO_DATE_FILTER` 并关闭）/「应用」。列表头搜索框左侧加日历按钮（`#notes-date-btn`，生效时高亮），生效时范围芯片行多一枚日期芯片（`[data-date-chip]`，点文字改、点 × 清）。筛选到 0 篇且不是因为搜索词时显示「当前筛选下没有笔记」+「清除筛选」（清笔记本 / 标签 / 日期）。
- **已保存的搜索 / 智能视图**：`ui/src/notes/savedSearches.ts`（纯逻辑，直测）：`SavedSearch { id, name, query, notebookId, tagName, date }`、`parseSavedSearches`（坏 JSON / 非数组 → `[]`；丢弃缺 id / name 的项；字段类型不对收敛为默认——容错，永不抛）、`serializeSavedSearches`、`matchesSavedSearch(saved, current)`（四项全等才算生效——侧栏用它高亮，所以不需要单独「当前选中哪个视图」的状态）、`describeSavedSearch`（`工作 · #AI · 本年（按更新） · 搜“复盘”`）、`newSavedSearchId`。App 启动读一次 `saved_searches_get`；`applySavedSearch(id)` 恢复：笔记本 id 还在才用（否则 null）、按名字找回标签 id（找不到 → 不筛该标签）、`setDateFilter(saved.date)`、`applyNotesQuery(saved.query)`（走正常搜索调度）。保存：`openSaveSearchSheet()`（Sheet：摘要一行 + 名字输入 `#save-search-name` +「保存视图」`data-action="save-search-confirm"`；空名 / 重名给文案就地报错；默认名 = 搜索词或「视图 N」）→ `saveSavedSearches(next)` 写 `saved_searches_set` 并更新 ref + state。管理：`openSavedSearchesManager()`（Sheet：每行名字 + 说明 +「应用」+「删除」；删除后重读 ref 重渲染）。侧栏「全部笔记」下新增「已保存的搜索」区（标题行带 + 按钮 `data-action="save-search"`；行 `data-saved-search` + `.is-active`；空时「没有已保存的视图」；非空时「管理已保存的搜索」）。**命令面板 21 → 23 条**（v0.2.8 后基线是 21）：`save-search`「保存当前搜索为视图…」、`manage-saved-searches`「管理已保存的搜索…」（`paletteCommands.ts` 的 `PaletteHandlers` 加两个回调；`palette.test.mjs` 断言更新到 23 并验「智能视图」能搜到两条）。
- **恢复备份后**：`applyExternalRestore` 清空 `activeNotebookId` / `activeTagId` / `dateFilter` 并重读已保存的搜索（meta 也被备份整体替换）。

### 33.5 界面（S28）

见 ui-design S28：反向链接 / 提及两组在 `#note-links` 里的排布与文案、分层标签树与折叠、日期芯片与面板、已保存的搜索区与两个 sheet、标签管理的级联提示与年份批量删除。

### 33.6 边界与不做

- 分层标签只认名字里的 `/`：不建标签层级表、不做标签组 / 颜色 / 批量改标签；重命名级联只按名字前缀（`旧名/…`）在 `tag_rename` 里完成；不做「删父标签连带删子标签」（删一个标签只摘它自己的行，子标签与笔记不动）。
- 笔记互链**写进正文**、正文是唯一真相；`note_links` 只是派生索引（不提供独立增删关系的 API）；不做「孤链清理器」、不做图谱视图、不做链接的拖拽 / 批量整理。
- 未链接提及只认「裸标题」与《标题》两种精确出现（不做拼音 / 近义 / 部分匹配）；摘要是纯文本片段（不含渲染）。
- 日期筛选纯客户端（列表里已有的 `created_at` / `updated_at`），不改后端列表口径、不加 SQL 筛选参数；已保存的搜索只存 JSON 组合（不做查询语法 / 布尔表达式）。
- 语义层（向量 / embedding 检索）**不做**：FTS5 仍按性能文档的证据门控未启用；本批搜索仍走 §31 之前的 `LIKE` 路径。
- 工具数 35（只新增只读的 `get_note_outline`）；不给助手加笔记链接 / 标签管理的写工具；`note_links` 的索引与反向链接只读给工具（`get_note` 的正文里自带链接语法，大纲工具给标题）。

## 34. 窗口与布局记忆（2027-01-01，所有者要求）

所有者指出「关闭程序重新打开没有记住程序关闭前的状态，比如位置、大小，各个列的大小布局」。实现（`src-tauri/src/window_state.rs`，v0.5.2）：主窗口的位置 / 大小 / 最大化与笔记页的侧栏开合 / 笔记本栏宽度在关闭后记住，重启恢复。数据库结构变更：否（schema v4 / 备份 v4 不变）。

### 34.1 存什么、存哪

- `meta.win_geometry`：`{"x, y, width, height, maximized}`，**物理像素**（与显示器 / `outer_position` 同一口径，恢复时原样 `set_position` / `set_size`；DPI 变了也只差在原显示器上的尺寸，不会跑出屏幕）。meta 不进备份，恢复备份 / 换数据目录后回默认位置。
- `meta.notes_rail_open`（`"1"` / `"0"`）与 `meta.notes_rail_w`（150–420）：笔记页侧栏开合与笔记本栏宽度（§31 引入的 `--notebooks-w`）。
- 全是 best-effort 的体验数据：写失败静默放弃，读不到用默认。

### 34.2 什么时候写

四个触发点，全部落在同一个 `save`（`geometry_of` → JSON → `try_lock` 写 meta）：

1. **移动 / 缩放事件**（`WindowEvent::Moved / Resized`）：防抖 800ms——`OnceLock<Mutex<bool>>` 的 in-flight 标记保证同一时刻最多一个后台线程，任务执行时读**当时的**几何，所以拖动结束后的最终位置一定写入；最小化时 Windows 给屏幕外占位坐标，`geometry_of` 直接返回 `None` 跳过。
2. **关闭请求**（`CloseRequested`）：立即保存一次（此时前端还没来得及隐藏 / 销毁）；数据库锁被笔记自动保存占着时 `try_lock` 失败 → 转投防抖任务。
3. **前端隐藏 / 销毁窗口前**显式调用 `window_geometry_save` 命令——托盘「退出」走销毁路径，`Destroyed` 事件（→ `tray::exit_app`）里窗口已经没了，事件侧保存读不到窗口，必须在销毁前写（前端 `destroyWindow` / `hideToTray` 先 `await ipc.windowGeometrySave()` 再 destroy / hide，保存失败不拦退出）。
4. **在线升级的 `before_exit`**（插件启动安装器 → `std::process::exit`，普通析构走不到）：钩子开头 `save_best_effort`——窗口还在（可能已收进托盘），读得到几何。

### 34.3 什么时候读、怎么防「找不到窗口」

- 主窗口配置改 `visible: false`：setup 里数据库就绪后 `window_state::restore`——读 meta → `parse_geometry`（坏 JSON / 尺寸 <400×300 或 >20000 丢弃）→ **显示器相交校验**（与任一 `available_monitors` 的矩形相交部分横竖都 ≥160 物理像素才算可见；贴边只露一条缝的恢复位置没有意义）→ 原样恢复位置与大小 → 保存过最大化则 `maximize()` → 最后 `show()`。位置无效 / 没存过：不动窗口，配置默认（1200×760 居中）生效；**只影响位置**，其它布局记忆保留。校验逻辑是纯函数（`MonitorRect` 纯数据），单测覆盖主屏 / 负坐标副屏 / 大部分屏幕外 / 完全屏幕外 / 纵向一条缝。
- 恢复时 `available_monitors()` 的 Monitor 只取 `position()` / `size()`（公开访问器），不碰 `PhysicalRect` 内部。

### 34.4 笔记页布局（前端）

- `settings_get` 增 `notes_rail_open: Option<bool>` / `notes_rail_width: Option<u32>`（`None` = 从未设置）；前端启动读一次：开了就开、宽度用上次值，没存过按窗口宽度 / 190 的默认。
- 写入两个入口：侧栏开关（`toggleNotesRail` → `notes_layout_set(rail_open, null)`）；笔记本栏分隔线拖宽松手（`onRailResizeEnd` → `onRailWidthCommit(width)` → `notes_layout_set(null, width)`，NotesPage 本地状态照旧驱动拖动，松手才提交，拖动过程不写库）。
- 新命令 2 个：`notes_layout_set(rail_open?, rail_width?)`（宽度 150–420 校验，只写传入项）、`window_geometry_save()`（§34.2 的触发点 3）。`contract.ts` 的 `SettingsInfo` 补两个字段。

### 34.5 边界

- 设置窗口 / 快速捕获 / 托盘菜单窗口不记忆位置（转瞬窗口）；多显示器改布局后保存的位置失效 → 回默认（§34.3 的校验兜住）。
- 「上次打开的页面 / 选中的笔记」不记忆——所有者点名的是位置、大小、列宽布局；记忆粒度以可见布局为限。
- CDP 的 `Browser.setWindowBounds` 在 WebView2 上只改 WebView 子窗口的布局尺寸、外层 HWND（tao）收不到 Resized 事件——走查里这一相位如实 SKIP；防抖保存的正确性由「销毁路径的保存端到端走查 + 纯函数单测」覆盖，真实鼠标拖动由所有者更新后确认。

## 35. 系统性优化（2027-01-01，所有者要求）

所有者要求「在不改变现有功能的情况下对程序进行系统性优化」。做法是**先量后改、改完再量**：不改口径、不改界面、不改 schema / 备份版本（仍是 v4）、不加命令与工具；只去掉量出来的重复开销。验收记录（含全部实测数字）见 `docs/reports/systematic-optimization-2027-01-01.md`。

### 35.1 怎么量

- **存储层**：`chronote-storage` 的 `perf_probe_notes_list`（release，`--ignored`）种 5000 篇、一半带 2 个标签，量 `load_workspace`、摘录、搜索与提及缓存。
- **界面侧**：仓库外的探针 `F:\cargo-target\walkthroughs\perf-opt.mjs`——debug 构建（e2e 标识符）经真实 IPC 写入 1000 任务 / 2500 篇 / 22 笔记本 / 425 个分层标签（接近所有者的真实规模），release 构建经 WebView2 CDP 量：编辑一篇笔记时**每键的主线程脚本 / 布局耗时**（`Performance.getMetrics` 差分，减去同长度的空闲窗口）、停止输入后**自动保存那一窗**的脚本耗时（含 `view_notes` / `view_note_links` 回包引起的渲染）、今日页 ↔ 笔记页**切换**（wall-clock 与脚本 / 布局拆分）、任务页快速录入逐字输入。`perf-ab.mjs` 让改前 / 改后两个构建在**同一份数据**上交替各跑两轮、取中位数。
- 两个教训：双 rAF 的「输入到绘制」被 60 Hz 帧量化，对 React 开销不敏感（改前改后几乎一样），指标差分才看得出；测量期间跑编译会让数字翻倍。

### 35.2 存储层

- **覆盖索引补一列**：`notes_snapshot_v2 (created_at, id, title, updated_at, deleted_at, notebook_id)`——`load_workspace` 的笔记摘要查询（`ORDER BY created_at, id`）不再回表取归属。`CREATE INDEX IF NOT EXISTS` 不会改已有定义，所以 `ENSURE_INDEXES_SQL`（每次打开都跑）先 `DROP INDEX IF EXISTS notes_snapshot` 再建新名；索引不是逻辑结构，schema 版本不动。
- **标签清单搬所有权**：`load_workspace` / `list_notes` 里按 note_id 分组后的标签 Vec 用 `HashMap::remove` 直接搬进摘要，不再逐条 `clone`。
- **搜索命中批量补标签**：`search_notes` / `search_notes_limited` 以前每条命中各发一次 `tags_of_note`（4000 条命中 = 4000 次查询），现在 `attach_tags_batch` 按 400 个 id 一批 `IN (…)`，再按 note_id 发回去。
- **片段只压平命中附近**：`make_snippet` 以前对每条命中把整篇正文 flatten 一遍再 `Vec<char>`（10 万字的笔记一条命中就分配两份全文）。现在 `find_ascii_ci` 在原文上直接找（ASCII 不区分大小写、非 ASCII 字节精确比较，不建小写副本），`snippet_window` 切出命中前 32 / 后 136 个标量，只压平这一小段；截断标记由窗口边界推出，成品与以前一致（命中前 24 个字符、总长约 72、两端省略号）。
- **`live_notes_refs`**：`view_notes` 与工具 `list_notes` 以前 `live_notes` 克隆全部摘要再排序；现在借快照的引用排序，行在快照读锁内组装完，DB 锁照旧持到快照读取结束（P1「摘录缓存与快照同一代」）。
- **提及缓存按保存方式失效**（`mentions.rs`）：`view_note_links` 随每次快照变化重取，以前每次自动保存都整表清空缓存，紧接着就是一次全库 LIKE 扫描。现在 `update_note` 标题不变时调 `invalidate_mentions_after_body_change`：这篇**自己**的缓存保留（「别人提到它」只取决于它的标题和别人的正文），别的缓存目标只有「清单里原来就有这篇」或「新正文里出现了那个目标的标题」才丢掉（下次读时重扫）；改标题才整表清空。其余写路径不变。

### 35.3 前端

- **稳定回调**（`ui/src/shared/useStableCallback.ts`）：`NotebookRail` 与 `NoteListItem` 都是 memo 组件，比较器连回调一起比；App 在组件体内定义的回调每次渲染都是新函数，memo 等于没有——笔记页 500 多行的侧栏以前每次按键都整体重渲染。`useStableCallback` 让引用永远不变、调用时执行最新闭包，行为与直接定义完全一致。App 里传给这两个组件的 11 个回调（选笔记本 / 选标签 / 笔记本菜单 / 新建 / 重命名 / 标签管理 / 保存的搜索三个入口 / 选笔记）都包了一层。
- **展示行缓存**（`listRows.ts::projectListRows`）：`reuseNoteRows` 让未变的后端行保持引用，但 `NotesPage` 以前每次刷新都把 2500 行 `map` 成新对象，列表项的 memo 还是跳不过。现在以后端行对象为键（WeakMap）缓存展示行，列表刷新后只有真正变化的行换对象。
- **计数增量补丁**（`ui/src/notes/noteSummaryPatch.ts`）：`applyNoteSummary` 以前每次保存都按 标签数 × 笔记数 全量重算笔记本 / 标签的活笔记计数（425 × 2500）并换掉所有行对象，标签树跟着重建。`patchStructureCounts` 只看这一篇「旧摘要 → 新摘要」的差值：归属 / 标签 / 回收状态都没变时返回**同一个数组**；有变化只换受影响的行；本地没有的笔记本 / 标签才退回 `recountStructure`（与后端 `load_workspace` 同口径）。随机 400 步操作与全量重算逐项一致的单测守着。
- **标签行按视口裁剪**（`notes.css` `.tag-rail-row`）：`content-visibility: auto` 让屏幕外的行跳过布局与绘制；占位 `contain-intrinsic-size: auto 21px` 是内容盒高度（行高 33 = 上下内边距 12 + 21），滚动高度与不用时完全一致（走查断言 17993 px 不变、所有行 33 px）。只加在标签行上。

### 35.4 量过但没动的

- **LIKE 搜索的扫描**：`search_notes` 只命中 1 条时改前改后一样（5000 篇约 120 ms），全在 SQLite 对正文的逐字节 LIKE 上；FTS5 仍按 §21 的证据门控未启用。
- **笔记页切换的剩余成本**：切到笔记页的脚本部分（约 15 ms）是侧栏 500 行的 React 挂载与 DOM 创建；把它虚拟化或让页面常驻都会改行为（键盘焦点顺序 / 切页后的状态），不做。
- **任务页快速录入**：每键约 1 ms 主线程脚本，不动。
- **`view_notes` 的载荷**：每次保存后重取 2500 行（约 0.5 MB JSON）仍保留——列表成员与顺序的口径在后端，改成就地补丁会让前端重复口径。

## 36. 系统性优化·第二轮（2027-01-02，Rust 侧；v0.5.4）

所有者要求「用 Rust 优化相关的 skill 对项目再做一轮系统性优化」。方法来自 `rust-router` → `m10-performance`（先量、别猜；算法 > 数据结构 > 分配 > 缓存）。边界与 §35 相同：不改口径、不改界面、不改 schema / 备份版本、不加命令与工具、**不新增任何依赖**（`Cargo.toml` / `Cargo.lock` 无改动）。验收记录（全部实测数字）见 `docs/reports/systematic-optimization-2027-01-02.md`。

### 36.1 先量：第一个假设被推翻

原以为搜索慢在 SQLite 的 LIKE 匹配，计划把正文扫描搬到 Rust（memchr 首字节跳跃）。探针 `perf_probe_scan_matrix` 把 I/O 变量固定住再比后端，结论相反：

- **读页是地板**。5000 篇正文 71 MB 全在溢出页上，「只把正文从 SQLite 取出来、不做任何匹配」就要 120 ms；LIKE 在地板之上只多约 15 ms（≈4.7 GB/s）。Rust 流式扫描反而慢 30%（每篇正文多过一次 FFI 边界）。不搬，也不加 `memchr`。
- **`mmap_size` 是唯一的大杠杆**：默认每次扫描都 `ReadFile` 约 1.8 万个页；mmap 直接映射 OS 页缓存，所有读正文的路径 −45～55%。`cache_size` 调大反而略差，保持缺省。

### 36.2 改了什么

- **连接开 mmap**（`db.rs`，`MMAP_BYTES = 0x7fff0000` 即 SQLite 编译期上限 `SQLITE_MAX_MMAP_SIZE`）：主连接在 `locking_mode = EXCLUSIVE` 之后、第一次读之前设；启动自检 `PRAGMA quick_check` 走的只读探针连接也设（自检读遍每一页，85 MB 库 73–77 → 4 ms）。只影响读：`synchronous = FULL`、WAL、独占锁、自检一个不动。映射的是文件页（可被系统回收），按文件实际大小惰性建立。
- **文件增长后重映射**（`Db::refresh_mmap`）：Windows 的 `winFetch` 只在第一次取页时按**当时**的文件大小映射一次，之后文件变长不会自动扩展——超出的页退回 `ReadFile`；只有把 `mmap_size` 设成**不同的值**才走 FCNTL 的 `winUnmapfile + winMapfile`。已有的库打开时就是全量映射、几乎用不到；新建库 / 首次启动靠它在读路径入口（`load_workspace` / `search_notes` / `search_notes_limited` / `note_mentions` 冷路径 / `list_note_excerpts` / `capture_backup`）比较文件长度、变了就 `0 → MMAP_BYTES` 重映射（一次 `metadata` 几微秒，重映射几十微秒）。
- **限量搜索单遍**（`links.rs::search_notes_limited`）：`count(*) OVER ()` 只投影 id（不把全部命中的正文物化进窗口），按 `updated_at DESC, id DESC LIMIT n` 取这一页的 id，再按 id 取正文造片段。以前 `count(*)` 与分页查询各扫一遍 LIKE——`notes_snapshot_v2` 按 `created_at` 排、服务不了 `updated_at DESC`，分页查询也得全扫。总数仍精确（`search_test.rs::limited_search_matches_legacy_double_scan_sql` 以旧 SQL 为预言机守着）。
- **未链接提及回到流式全扫**（`mentions.rs::scan_live_bodies`，就是模块头注释写的做法）：`SELECT id, body` 流式、借用正文（`db::borrowed_text`）、同一个大小写敏感的 `str::find`。中间一度用 `body LIKE` 粗筛——SQLite 判 LIKE 时同样要把每篇正文装进内存，粗筛不省读，而 ASCII 不区分大小写的 LIKE 还会为大小写不同的标题多取正文。`note_mentions` 用两列查询 `SELECT title, deleted_at` 代替 `get_note`（不为拿标题读整篇）。`note_links_test.rs::note_mentions_match_legacy_like_prefilter` 以旧实现为预言机。
- **摘录一遍拼装**（`notes.rs::list_note_excerpts`）：缓存命中的摘录按 id 顺序直接放进输出、只记缺失的 id 去分块读正文；以前先把整张缓存 clone 进中间表、末尾再逐个 `remove`。整表 `retain` 只在缓存条数与笔记数不一致时做（永久删除走 `remove_note_excerpt`，恢复 / 导入走 `clear_note_excerpt_cache`）。输出顺序与内容不变。
- **导出不 `sync_all`**（`backup.rs::write_text_atomic_nosync`，只有 `export.rs` 用）：导出只是从库里复制一份，不需要每个文件一次 `FlushFileBuffers`（每文件 2.8 → 0.27 ms）；temp + rename 的原子性保留。备份与每日本地快照继续 sync。

### 36.3 实测（改前 → 改后，三轮中位数）

搜索 5000 篇只命中 1 条 115–122 → 66–68 ms（−43%），命中 ≥ 4000 条 139–153 → 80 ms（−44%）；1000 篇 30 → 16 ms。未链接提及冷扫 129–139 → 80–86 ms（−37%）。限量搜索 5000 篇未命中 230–264 → 65–75 ms（−71%）。摘录缓存热 2.5–3.0 → 1.3–1.5 ms（−48%）。冷页缓存下的快照重建 9.6 → 7.5 ms（−22%）；热重建、行映射、核心搜索、Markdown 渲染持平。导出 300 个文件 851–900 → 76–89 ms。备份创建 −12%。`note_save_long` +6%（写路径不受益，映射页被改写要先拷一份；在 15% 规则内）。

### 36.4 量过但没动的

Rust 流式扫描与 memchr 匹配器（§36.1）；`codegen-units = 1`（只对 workspace 三个 lib crate，−3～4%，噪声内）；`cache_size` 调大；提及摘要窗口化（200 条命中 117 → 115 ms）；提及缓存失效的逐目标 `SELECT title` 合成 `IN`（100 个目标时保存 10 万字 5.95 → 6.81 ms，查询只占 0.3 ms）；恢复备份逐行 `prepare` 改预编译（C3 恢复 2.6–3.3 s，语句编译约 80 ms）；`update_note` 的多次正文拷贝（fsync 主导）。核心投影首次有数字（1 万任务 / 5000 篇）：`view_today` 2.7、`view_review` 3.8、`view_plan_day` 0.6、`workspace_overview` 1.3、**`view_tasks(全部)` 6.4–8.8 ms**（9,729 行各 5 个 String 克隆，再加 IPC 序列化与前端解析）——属 P7「轻量 / 增量 IPC」门控，任务页切换预算达标所以不触发，只留证据。

### 36.5 发现但未改（需所有者决定）

- **备份超过 256 MB 能写出、不能检查 / 恢复**：`MAX_BACKUP_BYTES` 只在读取侧生效，`create_backup` 与每日本地快照都不检查。Plan 定义的 C3（1,000 篇 × 50 版）按种子长度是约 750 MB 的备份——探针第一次跑就是这样失败的。所有者当前真实库离这个量级很远，但重度长文用户每天写的本地快照会全是不可恢复的。建议创建侧对「将超过可恢复上限」的备份拒绝或警示（fail-closed）；根因是备份整份读进内存再解析（P7 备份流式化）。
- **启动时每日本地快照争抢 DB 锁**：启动即持锁做全量捕获，首屏的笔记读取要等它；要再往前得把捕获推迟几秒（行为时序变化）。
