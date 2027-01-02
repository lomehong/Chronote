//! 快照装载（技术方案 4.1）：任务全列、笔记摘要（不含正文，含所属笔记本与标签名）、全部关联、
//! 笔记本与标签（含活笔记计数）。
//!
//! 启动时与每次写事务提交后调用；投影由 `chronote-core` 在快照上现算。

use std::collections::HashMap;

use chronote_core::link::Link;
use chronote_core::notebook::NotebookSummary;
use chronote_core::tag::TagSummary;
use chronote_core::workspace::Workspace;

use crate::db::Db;
use crate::error::StorageError;
use crate::notes::{summary_from_row, NOTE_SUMMARY_COLS};
use crate::tasks::{task_from_row, TASK_COLS};

impl Db {
    pub fn load_workspace(&self) -> Result<Workspace, StorageError> {
        self.refresh_mmap();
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
        // 每条笔记的标签名（按名字排序）
        let mut note_tags: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT nt.note_id, t.name FROM note_tags nt \
                 JOIN tags t ON t.id = nt.tag_id ORDER BY t.name, nt.note_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (note_id, name) = row?;
                note_tags.entry(note_id).or_default().push(name);
            }
        }
        // 标签名清单按 note_id 分组后直接搬进对应笔记（`remove` 拿走所有权，不再逐条 clone）；
        // 没有标签的笔记保持空 Vec。
        for note in &mut notes {
            if let Some(tags) = note_tags.remove(&note.id) {
                note.tags = tags;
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

        // 笔记本与标签：活笔记计数直接从上面取回的摘要里数（未进回收站才算）。
        let mut notebook_counts: HashMap<&str, u32> = HashMap::new();
        let mut tag_counts: HashMap<&str, u32> = HashMap::new();
        for note in &notes {
            if note.is_trashed() {
                continue;
            }
            *notebook_counts
                .entry(note.notebook_id.as_str())
                .or_insert(0) += 1;
            for name in &note.tags {
                *tag_counts.entry(name.as_str()).or_insert(0) += 1;
            }
        }
        let mut notebooks = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT id, name FROM notebooks ORDER BY name, id")?;
            let rows = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let count = notebook_counts.get(id.as_str()).copied().unwrap_or(0);
                Ok(NotebookSummary {
                    id,
                    name,
                    notes: count,
                })
            })?;
            for row in rows {
                notebooks.push(row?);
            }
        }
        let mut tags = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT id, name FROM tags ORDER BY name, id")?;
            let rows = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let count = tag_counts.get(name.as_str()).copied().unwrap_or(0);
                Ok(TagSummary {
                    id,
                    name,
                    notes: count,
                })
            })?;
            for row in rows {
                tags.push(row?);
            }
        }

        Ok(Workspace {
            tasks,
            notes,
            links,
            notebooks,
            tags,
        })
    }
}
