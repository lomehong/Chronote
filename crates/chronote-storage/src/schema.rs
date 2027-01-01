//! 表结构与迁移（技术方案 2.2、§31、§33）。`meta.schema_version` 记录版本；未知版本拒绝打开而不是猜测。
//!
//! 版本历史：
//! - 1：任务、笔记、关联、meta；
//! - 2：新增 `note_revisions`（笔记历史版本，随笔记级联删除）。旧库打开时在单个事务里自动升级。
//! - 3：新增 `notebooks` / `tags` / `note_tags`（笔记本与标签，§31），`notes` 加 `notebook_id` 列；
//!   迁移时把全部笔记回填进默认笔记本「笔记」，并把 v0.2.11 及之前导入时写在正文末尾的
//!   「笔记本 / 标签」页脚还原成真实结构（[`crate::footers`]）。
//! - 4：新增 `note_links`（笔记 ↔ 笔记链接索引，§33）——正文的 `chronote-note://` Markdown 链接
//!   是真相，这张表是派生索引；迁移时扫全库正文回填。

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::error::StorageError;

pub const SCHEMA_VERSION: &str = "4";

const SCHEMA_SQL: &str = r#"
CREATE TABLE tasks (
  id           TEXT PRIMARY KEY,
  title        TEXT NOT NULL,
  description  TEXT NOT NULL DEFAULT '',
  status       TEXT NOT NULL CHECK (status IN ('todo', 'done')),
  planned_date TEXT,
  completed_at TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  deleted_at   TEXT,
  CHECK ((status = 'done') = (completed_at IS NOT NULL)),
  CHECK (planned_date IS NULL OR length(planned_date) = 10)
);

CREATE TABLE notebooks (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE notes (
  id          TEXT PRIMARY KEY,
  title       TEXT NOT NULL DEFAULT '',
  body        TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL,
  deleted_at  TEXT,
  notebook_id TEXT REFERENCES notebooks(id)
);

CREATE TABLE task_note_links (
  task_id    TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  note_id    TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (task_id, note_id)
);

CREATE TABLE tags (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE note_tags (
  note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  tag_id  TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (note_id, tag_id)
);

CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE note_links (
  id           TEXT PRIMARY KEY,
  from_note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  to_note_id   TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  anchor       TEXT NOT NULL DEFAULT '',
  created_at   TEXT NOT NULL,
  UNIQUE (from_note_id, to_note_id, anchor)
);

CREATE INDEX tasks_planned     ON tasks(planned_date) WHERE deleted_at IS NULL;
CREATE INDEX tasks_status      ON tasks(status, completed_at) WHERE deleted_at IS NULL;
CREATE INDEX tasks_trash       ON tasks(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX notes_updated     ON notes(updated_at) WHERE deleted_at IS NULL;
CREATE INDEX notes_trash       ON notes(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX notes_notebook    ON notes(notebook_id);
CREATE INDEX links_by_task     ON task_note_links(task_id);
CREATE INDEX links_by_note     ON task_note_links(note_id);
CREATE INDEX tasks_snapshot    ON tasks(created_at, id);
CREATE INDEX notes_snapshot_v2 ON notes(created_at, id, title, updated_at, deleted_at, notebook_id);
CREATE INDEX note_tags_by_tag  ON note_tags(tag_id);
CREATE INDEX note_links_from   ON note_links(from_note_id);
CREATE INDEX note_links_to     ON note_links(to_note_id);
"#;

/// 版本 2 新增：笔记历史版本表（`ON DELETE CASCADE`：永久删除笔记时一并清掉历史）。
const NOTE_REVISIONS_SQL: &str = r#"
CREATE TABLE note_revisions (
  id         TEXT PRIMARY KEY,
  note_id    TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  title      TEXT NOT NULL DEFAULT '',
  body       TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);

CREATE INDEX note_revisions_by_note ON note_revisions(note_id, created_at DESC, id DESC);
"#;

/// 版本 3 新增：笔记本与标签（§31）。`notes.notebook_id` 用 ALTER 加列（SQLite 无法给现存表
/// 加 NOT NULL 列）；迁移事务里回填并把旧导入的页脚还原成真实结构。
const NOTEBOOKS_TAGS_SQL: &str = r#"
CREATE TABLE notebooks (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE tags (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE note_tags (
  note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  tag_id  TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (note_id, tag_id)
);

ALTER TABLE notes ADD COLUMN notebook_id TEXT REFERENCES notebooks(id);

CREATE INDEX notes_notebook   ON notes(notebook_id);
CREATE INDEX note_tags_by_tag ON note_tags(tag_id);
"#;

/// 快照 / 列表查询用的覆盖索引（旧库升级时幂等补建，不改逻辑表结构）。
/// 2027-01-01（§35）起笔记摘要的覆盖索引换成 `notes_snapshot_v2`（多覆盖一列 `notebook_id`）：
/// `load_workspace` 的笔记摘要查询（SELECT … ORDER BY created_at, id）不用再回表取归属。
/// 旧的窄索引 `notes_snapshot` 先 DROP（`CREATE INDEX IF NOT EXISTS` 不会改已有定义，所以换名重建）。
const ENSURE_INDEXES_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS tasks_snapshot ON tasks(created_at, id);
DROP INDEX IF EXISTS notes_snapshot;
CREATE INDEX IF NOT EXISTS notes_snapshot_v2 ON notes(created_at, id, title, updated_at, deleted_at, notebook_id);
"#;

/// 版本 4 新增：笔记 ↔ 笔记链接索引（§33）。正文的 `chronote-note://` Markdown 链接是真相，
/// 这张表由 [`crate::note_links::sync_all_tx`] 在保存笔记时同步、迁移时回填；两端都随笔记级联删除。
const NOTE_LINKS_SQL: &str = r#"
CREATE TABLE note_links (
  id           TEXT PRIMARY KEY,
  from_note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  to_note_id   TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  anchor       TEXT NOT NULL DEFAULT '',
  created_at   TEXT NOT NULL,
  UNIQUE (from_note_id, to_note_id, anchor)
);

CREATE INDEX note_links_from ON note_links(from_note_id);
CREATE INDEX note_links_to   ON note_links(to_note_id);
"#;

/// 建表或校验版本。全新库（没有 meta 表）在一个事务里建表并写入版本号；旧库在单个事务里
/// 按链式步骤逐版升级（1→2→3→4），任何一步出错整体回滚、不改写任何内容；其他版本返回错误。
pub fn migrate(conn: &mut Connection) -> Result<(), StorageError> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')",
        [],
        |row| row.get::<_, i64>(0),
    )? != 0;

    let current: Option<String> = if has_meta {
        conn.query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .optional()?
    } else {
        None
    };

    match current.as_deref() {
        Some(v) if v == SCHEMA_VERSION => {
            conn.execute_batch(ENSURE_INDEXES_SQL)?;
            Ok(())
        }
        Some(version @ ("1" | "2" | "3")) => {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = tx.query_row(
                "SELECT strftime('%Y-%m-%dT%H:%M:%S', 'now') || '.000Z'",
                [],
                |row| row.get::<_, String>(0),
            )?;
            // 链式升级：从当前版本起逐版执行，每一步只负责「从上一版到这一版」
            if version == "1" {
                // 1 → 2：笔记历史版本表
                tx.execute_batch(NOTE_REVISIONS_SQL)?;
            }
            if version == "1" || version == "2" {
                // 2 → 3：笔记本与标签 + 回填默认笔记本 + 页脚迁移
                tx.execute_batch(NOTEBOOKS_TAGS_SQL)?;
                let default_id = crate::notebooks::ensure_default_notebook_tx(&tx, &now)?;
                tx.execute(
                    "UPDATE notes SET notebook_id = ?1 WHERE notebook_id IS NULL",
                    [&default_id],
                )?;
                crate::footers::migrate_note_footers(&tx, &default_id, &now)?;
            }
            // 3 → 4：笔记链接索引表 + 回填（v1 / v2 库走到这里时表还没建，所以放在链尾）
            tx.execute_batch(NOTE_LINKS_SQL)?;
            crate::note_links::backfill_links_tx(&tx, &now)?;
            tx.execute(
                "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
                [SCHEMA_VERSION],
            )?;
            tx.commit()?;
            conn.execute_batch(ENSURE_INDEXES_SQL)?;
            Ok(())
        }
        Some(other) => Err(StorageError::Database(format!(
            "不支持的数据库版本：{other}（本应用支持 {SCHEMA_VERSION}）"
        ))),
        None => {
            if has_meta {
                return Err(StorageError::Database(
                    "数据库缺少 schema_version，无法确认版本".to_string(),
                ));
            }
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA_SQL)?;
            tx.execute_batch(NOTE_REVISIONS_SQL)?;
            let now = tx.query_row(
                "SELECT strftime('%Y-%m-%dT%H:%M:%S', 'now') || '.000Z'",
                [],
                |row| row.get::<_, String>(0),
            )?;
            let _ = crate::notebooks::ensure_default_notebook_tx(&tx, &now)?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )?;
            tx.commit()?;
            Ok(())
        }
    }
}
