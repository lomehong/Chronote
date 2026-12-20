//! 笔记的存储操作。正文按需加载；列表与快照只取摘要。保存内容未变时不开启事务（2.5、5.3）。
//! 历史版本：每次确有变化的保存都会把「保存前的那一版」记入 `note_revisions`（空白初始内容不记），
//! 每篇笔记保留最近 `NOTE_REVISIONS_MAX` 条；恢复历史版本同样会把恢复前的当前内容记入历史。

use chronote_core::ids::new_id;
use chronote_core::limits::NOTE_REVISIONS_MAX;
use chronote_core::note::{Note, NoteRevision, NoteRevisionSummary, NoteSummary};
use chronote_core::trash;
use chronote_core::views::notes::excerpt_of;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::db::{in_tx, Db};
use crate::error::StorageError;

pub(crate) const NOTE_COLS: &str = "id, title, body, created_at, updated_at, deleted_at";
pub(crate) const NOTE_SUMMARY_COLS: &str = "id, title, created_at, updated_at, deleted_at";
const NOTE_REVISION_COLS: &str = "id, note_id, title, body, created_at";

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

pub(crate) fn note_revision_from_row(row: &Row<'_>) -> rusqlite::Result<NoteRevision> {
    Ok(NoteRevision {
        id: row.get(0)?,
        note_id: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        created_at: row.get(4)?,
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

pub(crate) fn insert_note_revision(
    conn: &Connection,
    revision: &NoteRevision,
) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO note_revisions (id, note_id, title, body, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            revision.id.as_str(),
            revision.note_id.as_str(),
            revision.title.as_str(),
            revision.body.as_str(),
            revision.created_at.as_str(),
        ],
    )?;
    Ok(())
}

/// 把「保存前的那一版」记入历史并淘汰超出上限的旧版本；空白初始内容不记。
fn record_previous_revision(conn: &Connection, previous: &Note) -> Result<(), StorageError> {
    if previous.title.trim().is_empty() && previous.body.trim().is_empty() {
        return Ok(());
    }
    let revision = NoteRevision {
        id: new_id(),
        note_id: previous.id.clone(),
        title: previous.title.clone(),
        body: previous.body.clone(),
        created_at: previous.updated_at.clone(),
    };
    insert_note_revision(conn, &revision)?;
    conn.execute(
        "DELETE FROM note_revisions WHERE note_id = ?1 AND id NOT IN ( \
           SELECT id FROM note_revisions WHERE note_id = ?1 \
           ORDER BY created_at DESC, id DESC LIMIT ?2)",
        params![previous.id.as_str(), NOTE_REVISIONS_MAX as i64],
    )?;
    Ok(())
}

fn summary_of_revision(revision: NoteRevision) -> NoteRevisionSummary {
    let chars = u32::try_from(revision.body.chars().count()).unwrap_or(u32::MAX);
    NoteRevisionSummary {
        id: revision.id,
        note_id: revision.note_id,
        title: revision.title,
        created_at: revision.created_at,
        excerpt: excerpt_of(&revision.body),
        chars,
    }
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
            let previous = current.clone();
            let changed = current.edit(title, body, now)?;
            if changed {
                record_previous_revision(tx, &previous)?;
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

    /// 某篇未在回收站笔记的历史版本摘要（按创建时间倒序，同时间按 id 倒序）；不含正文。
    pub fn list_note_revisions(
        &self,
        note_id: &str,
    ) -> Result<Vec<NoteRevisionSummary>, StorageError> {
        require_live_note(&self.conn, note_id)?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {NOTE_REVISION_COLS} FROM note_revisions \
             WHERE note_id = ?1 ORDER BY created_at DESC, id DESC"
        ))?;
        let mapped = stmt.query_map([note_id], note_revision_from_row)?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(summary_of_revision(row?));
        }
        Ok(out)
    }

    /// 读取某个历史版本全文（笔记须未在回收站）；不存在返回 `NotFound`。
    pub fn get_note_revision(
        &self,
        note_id: &str,
        revision_id: &str,
    ) -> Result<NoteRevision, StorageError> {
        require_live_note(&self.conn, note_id)?;
        find_note_revision(&self.conn, note_id, revision_id)?.ok_or(StorageError::NotFound)
    }

    /// 把笔记恢复到某个历史版本：恢复前的当前内容自动记入历史（可再恢复回来）；内容已相同则不改动。
    pub fn restore_note_revision(
        &mut self,
        note_id: &str,
        revision_id: &str,
        now: &str,
    ) -> Result<NoteSaveOutcome, StorageError> {
        let note = require_live_note(&self.conn, note_id)?;
        let revision =
            find_note_revision(&self.conn, note_id, revision_id)?.ok_or(StorageError::NotFound)?;
        let mut probe = note.clone();
        if !probe.edit(&revision.title, &revision.body, now)? {
            return Ok(NoteSaveOutcome {
                note,
                changed: false,
            });
        }
        in_tx(&mut self.conn, |tx| {
            let current = require_live_note(tx, note_id)?;
            let revision =
                find_note_revision(tx, note_id, revision_id)?.ok_or(StorageError::NotFound)?;
            let previous = current.clone();
            let mut updated = current;
            let changed = updated.edit(&revision.title, &revision.body, now)?;
            if changed {
                record_previous_revision(tx, &previous)?;
                tx.execute(
                    "UPDATE notes SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
                    params![
                        updated.id.as_str(),
                        updated.title.as_str(),
                        updated.body.as_str(),
                        updated.updated_at.as_str(),
                    ],
                )?;
            }
            Ok(NoteSaveOutcome {
                note: updated,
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

    /// 永久删除笔记：只删该行；它的关联与历史版本由外键级联删除，任务保留。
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

fn find_note_revision(
    conn: &Connection,
    note_id: &str,
    revision_id: &str,
) -> Result<Option<NoteRevision>, StorageError> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {NOTE_REVISION_COLS} FROM note_revisions WHERE id = ?1 AND note_id = ?2"
            ),
            params![revision_id, note_id],
            note_revision_from_row,
        )
        .optional()?)
}
