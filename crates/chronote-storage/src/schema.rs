//! 表结构与迁移（技术方案 2.2）。`meta.schema_version` 记录版本；未知版本拒绝打开而不是猜测。
//!
//! 版本历史：
//! - 1：任务、笔记、关联、meta；
//! - 2：新增 `note_revisions`（笔记历史版本，随笔记级联删除）。旧库打开时在单个事务里自动升级。

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::error::StorageError;

pub const SCHEMA_VERSION: &str = "2";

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

CREATE TABLE notes (
  id         TEXT PRIMARY KEY,
  title      TEXT NOT NULL DEFAULT '',
  body       TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE task_note_links (
  task_id    TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  note_id    TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (task_id, note_id)
);

CREATE TABLE meta (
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
CREATE INDEX tasks_snapshot  ON tasks(created_at, id);
CREATE INDEX notes_snapshot  ON notes(created_at, id, title, updated_at, deleted_at);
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

/// 快照 / 列表查询用的覆盖索引（旧库升级时幂等补建，不改逻辑表结构）。
const ENSURE_INDEXES_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS tasks_snapshot ON tasks(created_at, id);
CREATE INDEX IF NOT EXISTS notes_snapshot ON notes(created_at, id, title, updated_at, deleted_at);
"#;

/// 建表或校验版本。全新库（没有 meta 表）在一个事务里建表并写入版本号；
/// 版本 1 的旧库在单个事务里补建 `note_revisions` 后升到版本 2；其他版本返回错误且不改写任何内容。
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
        Some("1") => {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(NOTE_REVISIONS_SQL)?;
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
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )?;
            tx.commit()?;
            Ok(())
        }
    }
}
