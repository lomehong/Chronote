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
| 搜索 | 关键字 | 去首尾空白；为空则不过滤；否则标题包含该串，ASCII 字母不区分大小写 |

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

| 不在白名单 | 处理 |
| --- | --- |
| 图片 | 不输出 `<img>`，只输出替代文字 |
| 原始 HTML | 整体丢弃，不输出、不转义显示 |
| 表格、脚注、删除线、标题属性等扩展 | 不开启对应解析选项 |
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
| 数据保护 | `backup_create`、`backup_inspect`、`backup_restore`、`app_data_info` | 文件对话框由前端经 `dialog` 插件打开，路径传给后端 |
| 生命周期 | `app_close_confirmed` | 关闭前落盘完成后放行关闭 |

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

未触发因此未实施：增量快照、FTS5、历史摘要持久化、CodeMirror / 结构化编辑器、P4-B generation / 刷新协调。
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
