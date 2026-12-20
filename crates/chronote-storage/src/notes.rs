//! 笔记的存储操作。正文按需加载；列表与快照只取摘要。保存内容未变时不开启事务（2.5、5.3）。

use chronote_core::ids::new_id;
use chronote_core::note::{Note, NoteSummary};
use chronote_core::trash;
use chronote_core::views::notes::excerpt_of;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::db::{in_tx, Db};
use crate::error::StorageError;

pub(crate) const NOTE_COLS: &str = "id, title, body, created_at, updated_at, deleted_at";
pub(crate) const NOTE_SUMMARY_COLS: &str = "id, title, created_at, updated_at, deleted_at";

pub(crate) fn note_from_row(row: &Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
        deleted_at: row.get(5)?,
    })
}

pub(crate) fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<NoteSummary> {
    Ok(NoteSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
        deleted_at: row.get(4)?,
    })
}

pub(crate) fn find_note(conn: &Connection, id: &str) -> Result<Option<Note>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {NOTE_COLS} FROM notes WHERE id = ?1"),
            [id],
            note_from_row,
        )
        .optional()?)
}

pub(crate) fn find_note_summary(
    conn: &Connection,
    id: &str,
) -> Result<Option<NoteSummary>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {NOTE_SUMMARY_COLS} FROM notes WHERE id = ?1"),
            [id],
            summary_from_row,
        )
        .optional()?)
}

/// 笔记必须存在且不在回收站（正常编辑只作用于工作区里的对象）。
pub(crate) fn require_live_note(conn: &Connection, id: &str) -> Result<Note, StorageError> {
    let note = find_note(conn, id)?.ok_or(StorageError::NotFound)?;
    if note.is_trashed() {
        return Err(StorageError::NotFound);
    }
    Ok(note)
}

pub(crate) fn insert_note_row(conn: &Connection, note: &Note) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO notes (id, title, body, created_at, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
        params![
            note.id.as_str(),
            note.title.as_str(),
            note.body.as_str(),
            note.created_at.as_str(),
            note.updated_at.as_str(),
        ],
    )?;
    Ok(())
}

/// 保存笔记的结果：`changed = false` 表示自动保存空转（内容未变，未开写事务、未动 `updated_at`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSaveOutcome {
    pub note: Note,
    pub changed: bool,
}

impl Db {
    /// 新建笔记：一行 INSERT。校验失败不创建对象。
    pub fn create_note(
        &mut self,
        title: &str,
        body: &str,
        now: &str,
    ) -> Result<Note, StorageError> {
        let note = Note::new(new_id(), title, body, now)?;
        in_tx(&mut self.conn, |tx| {
            insert_note_row(tx, &note)?;
            Ok(note)
        })
    }

    /// 读取笔记全文（含正文）；不存在返回 `None`。
    pub fn get_note(&self, id: &str) -> Result<Option<Note>, StorageError> {
        find_note(&self.conn, id)
    }

    /// 保存笔记标题与正文（一行 UPDATE，标题与正文同时写入）。
    ///
    /// - 校验失败（如正文超过 100,000 标量）返回 `Validation`，已保存内容不被截断（AC-17）；
    /// - 内容未变（自动保存空转）：不开写事务、不动 `updated_at`，返回 `changed = false`（2.5、U-11）。
    pub fn update_note(
        &mut self,
        id: &str,
        title: &str,
        body: &str,
        now: &str,
    ) -> Result<NoteSaveOutcome, StorageError> {
        let note = require_live_note(&self.conn, id)?;
        let mut probe = note.clone();
        if !probe.edit(title, body, now)? {
            return Ok(NoteSaveOutcome {
                note,
                changed: false,
            });
        }
        in_tx(&mut self.conn, |tx| {
            let mut current = require_live_note(tx, id)?;
            let changed = current.edit(title, body, now)?;
            if changed {
                tx.execute(
                    "UPDATE notes SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
                    params![
                        current.id.as_str(),
                        current.title.as_str(),
                        current.body.as_str(),
                        current.updated_at.as_str(),
                    ],
                )?;
            }
            Ok(NoteSaveOutcome {
                note: current,
                changed,
            })
        })
    }

    /// 全部笔记摘要（含回收站），按更新时间倒序；笔记列表用。
    pub fn list_notes(&self) -> Result<Vec<NoteSummary>, StorageError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {NOTE_SUMMARY_COLS} FROM notes ORDER BY updated_at DESC, id DESC"
        ))?;
        let mapped = stmt.query_map([], summary_from_row)?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    }

    /// 全部笔记的正文摘录（id → 摘录，规则见 core `views::notes::excerpt_of`）。
    /// 正文不入快照：只供笔记列表按核心顺序拼装展示；本身不做过滤与排序（口径在 core）。
    pub fn list_note_excerpts(&self) -> Result<Vec<(String, String)>, StorageError> {
        let mut stmt = self.conn.prepare("SELECT id, body FROM notes")?;
        let mapped = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in mapped {
            let (id, body) = row?;
            out.push((id, excerpt_of(&body)));
        }
        Ok(out)
    }

    /// 移入回收站：只写 `deleted_at`，不动 `updated_at`、不动关系。
    pub fn trash_note(&mut self, id: &str, now: &str) -> Result<NoteSummary, StorageError> {
        let mut summary = find_note_summary(&self.conn, id)?.ok_or(StorageError::NotFound)?;
        if !trash::trash_note(&mut summary, now) {
            return Ok(summary);
        }
        in_tx(&mut self.conn, |tx| {
            tx.execute(
                "UPDATE notes SET deleted_at = ?2 WHERE id = ?1",
                params![summary.id.as_str(), summary.deleted_at.as_deref()],
            )?;
            Ok(())
        })?;
        Ok(summary)
    }

    /// 从回收站恢复：只清 `deleted_at`。
    pub fn restore_note(&mut self, id: &str) -> Result<NoteSummary, StorageError> {
        let mut summary = find_note_summary(&self.conn, id)?.ok_or(StorageError::NotFound)?;
        if !trash::restore_note(&mut summary) {
            return Ok(summary);
        }
        in_tx(&mut self.conn, |tx| {
            tx.execute("UPDATE notes SET deleted_at = NULL WHERE id = ?1", [id])?;
            Ok(())
        })?;
        Ok(summary)
    }

    /// 永久删除笔记：只删该行；它的关联由外键级联删除，任务保留。
    pub fn purge_note(&mut self, id: &str) -> Result<(), StorageError> {
        in_tx(&mut self.conn, |tx| {
            let removed = tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
            if removed == 0 {
                return Err(StorageError::NotFound);
            }
            Ok(())
        })
    }
}
