//! 快照装载（技术方案 4.1）：三条 `SELECT`——任务全列、笔记摘要（不含正文）、全部关联。
//!
//! 启动时与每次写事务提交后调用；投影由 `chronote-core` 在快照上现算。

use chronote_core::link::Link;
use chronote_core::workspace::Workspace;

use crate::db::Db;
use crate::error::StorageError;
use crate::notes::{summary_from_row, NOTE_SUMMARY_COLS};
use crate::tasks::{task_from_row, TASK_COLS};

impl Db {
    pub fn load_workspace(&self) -> Result<Workspace, StorageError> {
        let mut tasks = Vec::new();
        {
            // 不在 SQL 里做临时排序（省一次临时 B 树），取回后在内存按 (created_at, id) 排序。
            let mut stmt = self
                .conn
                .prepare(&format!("SELECT {TASK_COLS} FROM tasks"))?;
            let rows = stmt.query_map([], task_from_row)?;
            for row in rows {
                tasks.push(row?);
            }
        }
        tasks.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });

        let mut notes = Vec::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT {NOTE_SUMMARY_COLS} FROM notes ORDER BY created_at, id"
            ))?;
            let rows = stmt.query_map([], summary_from_row)?;
            for row in rows {
                notes.push(row?);
            }
        }

        let mut links = Vec::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT task_id, note_id, created_at FROM task_note_links ORDER BY task_id, note_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(Link {
                    task_id: row.get(0)?,
                    note_id: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?;
            for row in rows {
                links.push(row?);
            }
        }

        Ok(Workspace {
            tasks,
            notes,
            links,
        })
    }
}
