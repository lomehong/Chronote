# S12 验收记录：笔记历史版本（2026-12-20）

- 范围：所有者要求「增加笔记的版本管理相关的功能」。为笔记增加自动历史版本（保存前旧内容）、历史版本列表 / 安全预览 / 恢复、存储 schema v2 迁移与备份 v2（兼容 v1 旧备份）。
- 结论：**自动化门全过；真机 E2E（含在 S12/S13 Mock 走查 51 / 51 中）中历史版本相关断言全部通过；未验项已列明。**
- 状态：随 **v0.2.2** 发布（2026-12-21）。

## 1. 实现摘要

| 层 | 位置 | 内容 |
| --- | --- | --- |
| 领域常量 / 类型 | `crates/chronote-core/src/limits.rs`、`note.rs`、`tests/contract.rs` | `NOTE_REVISIONS_MAX = 50`；`NoteRevision` 与 `NoteRevisionSummary`（含 `excerpt` / `chars`）；新增契约夹具 `fixtures/contract/note_revision.json`、`note_revision_summary.json` |
| schema v2 | `crates/chronote-storage/src/schema.rs` | `SCHEMA_VERSION = "2"`；新表 `note_revisions(id, note_id REFERENCES notes ON DELETE CASCADE, title, body, created_at)` + 索引 `(note_id, created_at DESC, id DESC)`；打开 v1 库时单事务自动迁移；未知版本拒绝 |
| 存储语义 | `crates/chronote-storage/src/notes.rs` | `update_note` 内容有变化且旧内容非空白时，同事务把旧内容以旧 `updated_at` 记为历史版本并裁剪至 50 条；`restore_note_revision` 先把当前内容记入历史再写回旧版（当前已相同则 `changed=false` 幂等）；`list_note_revisions` / `get_note_revision` 仅对未在回收站笔记开放；回收站不改历史，`purge_note` 级联删除 |
| 备份 v2 | `crates/chronote-storage/src/backup.rs` | `VERSION = 2`、`MIN_VERSION = 1`；`counts.note_revisions`（v1 读取补 0）；`data.note_revisions`（`skip_serializing_if = "Vec::is_empty"`，空列表不写入）；规范化排序 `(note_id, created_at, id)`；校验形状 / 重复 id / 悬空 note_id；v1 带非空历史版本拒绝；恢复事务按外键顺序写入 tasks → notes → note_revisions → links |
| 应用壳 IPC | `src-tauri/src/commands.rs`、`lib.rs` | 新增 `note_revisions(note_id)`、`note_revision_get(note_id, revision_id)`、`note_revision_restore(note_id, revision_id) -> Note`（`run_snapshot_write`）；debug / release 处理器同步注册 |
| 共享工具层 | `src-tauri/src/tools.rs` | 新增 `list_note_revisions`（只读）、`get_note_revision`（只读）、`restore_note_revision`（直接写入）；工具总数 22 → 25（S13 后 33） |
| 前端契约 / IPC | `ui/src/shared/contract.ts`、`ipc.ts`、`ui/tests/unit/contract.test.mjs` | `NoteRevision`、`NoteRevisionSummary`、`BackupCounts.note_revisions`；`noteRevisions` / `noteRevisionGet` / `noteRevisionRestore` IPC 封装；字段集合与夹具校验 |
| 历史版本 UI | `ui/src/notes/NoteHistory.tsx`、`NotesPage.tsx`、`ui/src/app/App.tsx`、`ui/src/shared/Sheet.tsx`、`ui/src/shared/icons.tsx`、`ui/src/styles/notes.css`、`overlays.css` | 工具栏「历史版本」按钮（`i-history`）；`SheetModel.wide` → `sheet--wide`（760px 上限）；两栏弹层（左列表默认选最新、右受限 Markdown 预览，切换项加载 / 错误态，空态说明 50 版上限）；恢复前 `flushNote()`、恢复后同步编辑器 / 列表 / 版本号并提示；备份 / 恢复确认数量显示「历史版本 N 个」；数据管理卡说明备份含历史版本 |
| 文档 | `docs/technical-design-v0.1.md` §19、`docs/ui-design-v0.3.md` S12 节、`docs/agent-integration.md`、`SECURITY.md`、`README.md`、`AGENTS.md` | 设计、工具、界面、安全边界与状态同步 |

### 语义要点

- **只保存保存前的内容**：当前内容在 `notes`；自动保存空转（`changed = false`）不产生版本、不写事务；新建空白笔记首次写入不记空白版本。历史版本的 `created_at` 是该版当时写入的时间，不是被替换的时间。
- **恢复可撤销**：恢复会把「恢复前的当前内容」也记入历史（同样跳过空白），因此连续恢复可以来回切换；恢复本身更新笔记 `updated_at`（属于实际修改）。
- **上限与回收站**：每篇笔记仅保留最新 50 条历史（按 `created_at DESC, id DESC`）；回收站内笔记的历史列表 / 读取 / 恢复统一返回「不存在」（`NotFound`），恢复笔记后历史仍在；永久删除笔记时外键级联清理历史。
- **备份兼容**：不含历史版本的旧（v1）备份仍可按原校验和读取恢复；含历史版本的新备份为 v2；v1 文件若出现非空 `note_revisions` 被拒绝（「旧版本备份的数据里不应包含历史版本」）。

## 2. 自动化测试

- `chronote-storage`：**55 通过 + 1 忽略**。新增 `src/tests/revisions_test.rs` 5 项：
  1. `update_records_previous_version_and_skips_noop_and_blank`
  2. `restore_revision_is_reversible_and_can_be_repeated_idempotently`
  3. `revisions_are_scoped_to_note_and_missing_or_trashed_returns_not_found`
  4. `revisions_are_pruned_to_the_latest_limit`
  5. `schema_v1_database_migrates_to_v2_without_losing_notes`
- `src/tests/backup_test.rs`：更新 `BackupCounts` 字面量与版本断言；新增 3 项：
  1. `backup_includes_note_revisions_and_restores_them`
  2. `backup_v1_without_revisions_restores_and_v1_with_revisions_is_rejected`
  3. `backup_rejects_bad_or_dangling_note_revisions`
- `snapshot_test` / `locking_test` 的 schema 版本断言改为 `"2"`。
- `chronote-core`：`tests/contract.rs` 17 项（含 `contract_note_revision` / `contract_note_revision_summary`），夹具已生成并比对。
- 全 workspace：**149 通过 + 1 忽略**（src-tauri 17、chronote-agent 8、chronote-core 55、chronote-markdown 14、chronote-storage 55）。
- 前端：`npm --prefix ui run check` **62 项通过**（tsc + eslint + node --test）；`npm --prefix ui run build` 通过。
- 门禁：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`bash scripts/structure-guards.sh` 全部通过。

## 3. 真机 E2E（debug exe + 临时 `CHRONOTE_DATA_DIR` + WebView2 CDP）

环境：Windows 11 x64；debug `chronote.exe`（`--features chronote/custom-protocol`）；`CHRONOTE_DATA_DIR` 指向独立临时目录（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\`）；临时 Node CDP 脚本不入库、结束后已清理。

历史版本相关断言全部通过（记录在 S13 Mock 走查的 51 项之中）：

1. 通过 IPC 新建笔记并连续保存 3 个版本，确认历史列表 2 条（最新在前：第二版 → 第一版）。
2. 点击侧栏「笔记」→ 选中笔记，编辑器载入当前版本（第三版）；工具栏出现 `data-action="note-history"` 按钮。
3. 点击「历史版本」：打开 `.sheet.sheet--wide`；历史列表 2 项，顺序与摘要正确（第二版 / 第一版）；默认预览最新历史版本正文。
4. 点击第二项切换到第一版，右侧预览更新为第一版正文（安全渲染 `md`）。
5. 点击「恢复此版本」：弹层关闭；编辑器正文变为第一版；顶部提示「已恢复历史版本」+「恢复前的内容已自动保存为历史版本，可随时再次恢复。」；历史列表变为 3 条（第三版 → 第二版 → 第一版）。
6. 点击「完整备份…」同链路 `backup_create(path)`：`counts.note_revisions = 2`、`backup_inspect` 计数 `note_revisions = 2`、其余计数正确。
7. 再修改笔记为第四版后 `backup_restore(path, skipPreRestore=true)`：恢复计数 `note_revisions = 2`，笔记正文回到第三版，历史恢复为 2 条；界面回到今日页后重新进入笔记页仍能载入第三版。
8. 主窗口 / 设置窗口均 0 个未捕获异常与 `console.error`。

补充：`remove_agent_sessions` 修正（只删除 `<dataDir>/agent/sessions/` 并短暂重试）是在本轮 E2E 中顺带发现并修复的，详见 `docs/reports/S13-web-browser.md` §3。

## 4. 未验与限制

- **release 安装包 / 已发布 0.2.1 安装版**：未构建安装包，也未在安装版复测 S12；迁移逻辑仅在临时目录构造的 v1 数据库夹具上验证（按约定未触碰真实用户数据目录）。
- **备份 / 恢复对话框路径**：真机 E2E 通过 IPC 直接传文件路径验证备份 / 恢复与计数；文件选择对话框与设置页完整交互未在 S12 复跑（S7 曾覆盖对话框链路）。界面上的恢复数量清单「历史版本 N 个」已做代码核对与 `SettingsApp.tsx` 渲染，但未在此次 E2E 中逐字断言。
- **窄窗口布局**：820×560 下宽面板（`sheet--wide` 与两栏 `.note-history`）未做真机截图走查。
- **性能**：100,000 标量超长笔记 × 50 个历史版本的编辑 / 恢复耗时与数据库体积未单独测量（现有性能基线未覆盖历史版本）。
- **截图**：S12 未采集界面截图（验收记录为文本与自动化断言）。

## 5. 追加：v0.2.2 发布记录与解包版验证（2026-12-21）

本节追加于 §4 之后，不改写上文历史结论。

- v0.2.2 已通过 Release workflow `50690027641` 发布（提交 `585e37f`，tag `v0.2.2`；`Chronote_0.2.2_x64-setup.exe` 15,525,501 字节，SHA-256 `166cc6f96e682e176f23119dac979ad6eeabd4f62c58c0b6786c6660054aefa8`，minisign 验签 `verified = true`）；完整发布资产与流水线记录见 `docs/reports/S13-web-browser.md` §5。
- **安装包解包版真机冒烟（15 / 15 PASS，包含在 S13 报告 §5）**验证了 release 构建下的 S12：
  - 启动版本 `app_version = 0.2.2`、`schema_version = 2`；
  - 创建笔记并保存 3 版 → 历史 2 条 → 工具栏「历史版本」宽弹层 → 切换预览第一版 → 恢复 → 编辑器回到第一版、历史 3 条（第三版 → 第二版 → 第一版）；
  - 主窗口 0 未捕获异常 / `console.error`。
- §4 中「release 安装包未复测」一项已由上述解包版冒烟关闭；仍未验：实际 NSIS 安装向导与覆盖安装重启、真实用户 0.2.1 数据目录的自动迁移（仅在临时目录构造的 v1 库夹具上验证）、窄窗口宽面板布局、10 万字 × 50 版性能、`v0.2.1 → v0.2.2` 在线升级全链路。
