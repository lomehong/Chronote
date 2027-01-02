//! 笔记的存储操作。正文按需加载；列表与快照只取摘要。保存内容未变时不开启事务（2.5、5.3）。
//! 历史版本：每次确有变化的保存都会把「保存前的那一版」记入 `note_revisions`（空白初始内容不记），
//! 每篇笔记保留最近 `NOTE_REVISIONS_MAX` 条；恢复历史版本同样会把恢复前的当前内容记入历史。

use chronote_core::ids::new_id;
use chronote_core::limits::NOTE_REVISIONS_MAX;
use chronote_core::note::{Note, NoteRevision, NoteRevisionSummary, NoteSummary};
use chronote_core::trash;
use std::collections::{HashMap, HashSet};

use chronote_core::views::notes::excerpt_of;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::db::{in_tx, Db};
use crate::error::StorageError;

pub(crate) const NOTE_COLS: &str =
    "id, title, body, created_at, updated_at, deleted_at, notebook_id";
pub(crate) const NOTE_SUMMARY_COLS: &str =
    "id, title, created_at, updated_at, deleted_at, notebook_id";
const NOTE_REVISION_COLS: &str = "id, note_id, title, body, created_at";

pub(crate) fn note_from_row(row: &Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
        deleted_at: row.get(5)?,
        notebook_id: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
        tags: Vec::new(),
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
        notebook_id: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
        tags: Vec::new(),
    })
}

pub(crate) fn find_note(conn: &Connection, id: &str) -> Result<Option<Note>, StorageError> {
    conn.query_row(
        &format!("SELECT {NOTE_COLS} FROM notes WHERE id = ?1"),
        [id],
        note_from_row,
    )
    .optional()?
    .map(|mut note| -> Result<Note, StorageError> {
        note.tags = Db::tags_of_note(conn, id)?;
        Ok(note)
    })
    .transpose()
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
        "INSERT INTO notes (id, title, body, created_at, updated_at, deleted_at, notebook_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
        params![
            note.id.as_str(),
            note.title.as_str(),
            note.body.as_str(),
            note.created_at.as_str(),
            note.updated_at.as_str(),
            note.notebook_id.as_str(),
        ],
    )?;
    // 正文是链接的真相：建行时同步出链索引（§33）。链接的创建时间取笔记的创建时间——
    // 链接随笔记一起诞生；同批导入 / 恢复时目标笔记可能还没插入，不存在的目标静默跳过，
    // 由调用方在批次结束后 backfill 一次补齐。
    let links = crate::note_links::parse_note_links(&note.body);
    for link in links {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1)",
            [&link.to_note_id],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if !exists {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO note_links (id, from_note_id, to_note_id, anchor, created_at)              VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                new_id(),
                note.id.as_str(),
                link.to_note_id.as_str(),
                link.anchor.as_str(),
                note.created_at.as_str(),
            ],
        )?;
    }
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
fn record_previous_revision(
    conn: &Connection,
    previous: &Note,
) -> Result<Option<NoteRevisionSummary>, StorageError> {
    if previous.title.trim().is_empty() && previous.body.trim().is_empty() {
        return Ok(None);
    }
    let revision = NoteRevision {
        id: new_id(),
        note_id: previous.id.clone(),
        title: previous.title.clone(),
        body: previous.body.clone(),
        created_at: previous.updated_at.clone(),
    };
    let summary = summary_of_revision(revision.clone());
    insert_note_revision(conn, &revision)?;
    conn.execute(
        "DELETE FROM note_revisions WHERE note_id = ?1 AND id NOT IN ( \
           SELECT id FROM note_revisions WHERE note_id = ?1 \
           ORDER BY created_at DESC, id DESC LIMIT ?2)",
        params![previous.id.as_str(), NOTE_REVISIONS_MAX as i64],
    )?;
    Ok(Some(summary))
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

/// 导出 Markdown 用的一篇笔记来源（技术方案 §26.3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteExportSource {
    pub id: String,
    pub title: String,
    pub body: String,
    /// 创建时间（UTC，RFC 3339）；「导出全部」的文件名日期取自它
    pub created_at: String,
}

impl Db {
    /// 新建笔记：一行 INSERT，进默认笔记本（§31）。校验失败不创建对象。
    pub fn create_note(
        &mut self,
        title: &str,
        body: &str,
        now: &str,
    ) -> Result<Note, StorageError> {
        let mut note = Note::new(new_id(), title, body, now)?;
        in_tx(&mut self.conn, |tx| {
            note.notebook_id = crate::notebooks::ensure_default_notebook_tx(tx, now)?;
            insert_note_row(tx, &note)?;
            Ok(())
        })?;
        self.cache_note_excerpt(&note.id, &note.body);
        self.clear_mentions_cache();
        Ok(note)
    }

    /// 新建笔记到指定笔记本：笔记本必须存在，否则 `NotFound`。其余同 [`Db::create_note`]。
    pub fn create_note_in(
        &mut self,
        notebook_id: &str,
        title: &str,
        body: &str,
        now: &str,
    ) -> Result<Note, StorageError> {
        let mut note = Note::new(new_id(), title, body, now)?;
        in_tx(&mut self.conn, |tx| {
            if !crate::notebooks::notebook_exists_tx(tx, notebook_id)? {
                return Err(StorageError::NotFound);
            }
            note.notebook_id = notebook_id.to_string();
            insert_note_row(tx, &note)?;
            Ok(())
        })?;
        self.cache_note_excerpt(&note.id, &note.body);
        self.clear_mentions_cache();
        Ok(note)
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
        let (outcome, revision_summary) = in_tx(&mut self.conn, |tx| {
            let mut current = require_live_note(tx, id)?;
            let previous = current.clone();
            let changed = current.edit(title, body, now)?;
            let mut revision_summary = None;
            if changed {
                revision_summary = record_previous_revision(tx, &previous)?;
                tx.execute(
                    "UPDATE notes SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
                    params![
                        current.id.as_str(),
                        current.title.as_str(),
                        current.body.as_str(),
                        current.updated_at.as_str(),
                    ],
                )?;
                // 正文是链接的真相：保存后同步出链索引（§33）
                crate::note_links::sync_note_links_tx(tx, id, &current.body, now)?;
            }
            Ok((
                NoteSaveOutcome {
                    note: current,
                    changed,
                },
                revision_summary,
            ))
        })?;
        if outcome.changed {
            self.cache_note_excerpt(id, &outcome.note.body);
            // §35：正文保存不再整表清空提及缓存——标题没变时这篇自己的缓存（别人提到它）照旧有效，
            // 其它缓存目标只在可能受影响时失效；改了标题才整表清空（别人提的是旧标题）。
            if note.title == outcome.note.title {
                self.invalidate_mentions_after_body_change(id, &outcome.note.body)?;
            } else {
                self.clear_mentions_cache();
            }
        }
        if let Some(summary) = revision_summary {
            self.cache_revision_summary(summary);
        }
        Ok(outcome)
    }

    /// 某篇未在回收站笔记的历史版本摘要（按创建时间倒序，同时间按 id 倒序）；不含正文。
    pub fn list_note_revisions(
        &self,
        note_id: &str,
    ) -> Result<Vec<NoteRevisionSummary>, StorageError> {
        require_live_note(&self.conn, note_id)?;
        let ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM note_revisions WHERE note_id = ?1 \
                 ORDER BY created_at DESC, id DESC",
            )?;
            let rows = stmt.query_map([note_id], |row| row.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        let mut summaries: HashMap<String, NoteRevisionSummary> = HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        let mut cached_ids: Vec<String> = Vec::new();
        match self.revision_summaries.try_borrow() {
            Ok(cache) => {
                for id in &ids {
                    if let Some(summary) = cache.get(id) {
                        summaries.insert(id.clone(), summary.clone());
                        cached_ids.push(id.clone());
                    } else {
                        missing.push(id.clone());
                    }
                }
            }
            Err(_) => missing.extend(ids.iter().cloned()),
        }
        for id in &cached_ids {
            self.touch_revision_summary(id);
        }
        for chunk in missing.chunks(400) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT id, note_id, title, body, created_at FROM note_revisions \
                 WHERE id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(chunk.iter()))?;
            while let Some(row) = rows.next()? {
                let revision = note_revision_from_row(row)?;
                let id = revision.id.clone();
                let summary = summary_of_revision(revision);
                summaries.insert(id.clone(), summary.clone());
                self.cache_revision_summary(summary);
            }
        }
        let live_ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if let Ok(mut cache) = self.revision_summaries.try_borrow_mut() {
            cache
                .retain(|id, summary| summary.note_id != note_id || live_ids.contains(id.as_str()));
        }
        Ok(ids
            .into_iter()
            .filter_map(|id| summaries.remove(&id))
            .collect())
    }

    /// 历史摘要缓存上限：20 篇 × 50 版。
    const REVISION_SUMMARY_CACHE_MAX: usize = 1_000;

    pub(crate) fn cache_revision_summary(&self, summary: NoteRevisionSummary) {
        let id = summary.id.clone();
        if let Ok(mut cache) = self.revision_summaries.try_borrow_mut() {
            let inserted = cache.insert(id.clone(), summary).is_none();
            if let Ok(mut order) = self.revision_summary_order.try_borrow_mut() {
                if inserted {
                    order.push_back(id);
                } else if let Some(pos) = order.iter().position(|x| x == &id) {
                    if let Some(moved) = order.remove(pos) {
                        order.push_back(moved);
                    }
                }
                while cache.len() > Self::REVISION_SUMMARY_CACHE_MAX {
                    match order.pop_front() {
                        Some(old) => {
                            cache.remove(&old);
                        }
                        None => break,
                    }
                }
            }
        }
    }

    fn touch_revision_summary(&self, id: &str) {
        if let Ok(mut order) = self.revision_summary_order.try_borrow_mut() {
            if let Some(pos) = order.iter().position(|x| x == id) {
                if let Some(moved) = order.remove(pos) {
                    order.push_back(moved);
                }
            }
        }
    }

    pub(crate) fn remove_note_revision_summaries(&self, note_id: &str) {
        if let Ok(mut cache) = self.revision_summaries.try_borrow_mut() {
            cache.retain(|_, summary| summary.note_id != note_id);
            if let Ok(mut order) = self.revision_summary_order.try_borrow_mut() {
                let keys: Vec<String> = cache.keys().cloned().collect();
                *order = keys.into();
            }
        }
    }

    pub(crate) fn clear_revision_summary_cache(&self) {
        if let Ok(mut cache) = self.revision_summaries.try_borrow_mut() {
            cache.clear();
        }
        if let Ok(mut order) = self.revision_summary_order.try_borrow_mut() {
            order.clear();
        }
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
        let (outcome, revision_summary) = in_tx(&mut self.conn, |tx| {
            let current = require_live_note(tx, note_id)?;
            let revision =
                find_note_revision(tx, note_id, revision_id)?.ok_or(StorageError::NotFound)?;
            let previous = current.clone();
            let mut updated = current;
            let changed = updated.edit(&revision.title, &revision.body, now)?;
            let mut revision_summary = None;
            if changed {
                revision_summary = record_previous_revision(tx, &previous)?;
                tx.execute(
                    "UPDATE notes SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
                    params![
                        updated.id.as_str(),
                        updated.title.as_str(),
                        updated.body.as_str(),
                        updated.updated_at.as_str(),
                    ],
                )?;
                // 正文是链接的真相：恢复历史版本后同步出链索引（§33）
                crate::note_links::sync_note_links_tx(tx, note_id, &updated.body, now)?;
            }
            Ok((
                NoteSaveOutcome {
                    note: updated,
                    changed,
                },
                revision_summary,
            ))
        })?;
        if outcome.changed {
            self.cache_note_excerpt(note_id, &outcome.note.body);
            self.clear_mentions_cache();
        }
        if let Some(summary) = revision_summary {
            self.cache_revision_summary(summary);
        }
        Ok(outcome)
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
        drop(stmt);
        // 补标签名（按名字排序）
        let mut stmt = self.conn.prepare(
            "SELECT nt.note_id, t.name FROM note_tags nt \
             JOIN tags t ON t.id = nt.tag_id ORDER BY t.name, nt.note_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut by_note: HashMap<String, Vec<String>> = HashMap::new();
        for row in rows {
            let (note_id, name) = row?;
            by_note.entry(note_id).or_default().push(name);
        }
        for note in &mut out {
            if let Some(tags) = by_note.remove(&note.id) {
                note.tags = tags;
            }
        }
        Ok(out)
    }

    /// 把笔记移到另一个笔记本（§31）：只改归属，不动 `updated_at`（元数据不是内容）。
    /// 目标笔记本必须存在；返回移动后的摘要。
    pub fn note_move(
        &mut self,
        note_id: &str,
        notebook_id: &str,
    ) -> Result<NoteSummary, StorageError> {
        require_live_note(&self.conn, note_id)?;
        in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notebooks WHERE id = ?1)",
                [notebook_id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if !exists {
                return Err(StorageError::NotFound);
            }
            tx.execute(
                "UPDATE notes SET notebook_id = ?2 WHERE id = ?1",
                params![note_id, notebook_id],
            )?;
            find_note_summary(tx, note_id)?.ok_or(StorageError::NotFound)
        })
    }

    /// 导出 Markdown 用的笔记全文（技术方案 §26.3）：未在回收站的笔记，按创建时间升序、同一时间按 id。
    /// 一次读出全部，之后导出不再持有数据库；不含历史版本与关联，也不改动任何行。
    pub fn notes_export_source(&self) -> Result<Vec<NoteExportSource>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body, created_at FROM notes \
             WHERE deleted_at IS NULL ORDER BY created_at, id",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok(NoteExportSource {
                id: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    }

    /// 全部笔记的正文摘录（id → 摘录，规则见 core `views::notes::excerpt_of`）。
    /// 正文不入快照：只供笔记列表按核心顺序拼装展示；本身不做过滤与排序（口径在 core）。
    /// 暖缓存只读取缺失项的正文；永久删除的缓存项在读取时清理。
    ///
    /// §36 起一遍拼装：缓存命中的摘录直接按 id 顺序放进输出，只记缺失的 id 去分块读正文；
    /// 以前先把整张缓存 clone 进一张中间表、末尾再逐个 `remove`（5,000 篇每次调用约 3n 次分配 + 4n 次哈希）。
    /// 整表 `retain` 只在缓存条数与笔记数不一致时做（永久删除走 `remove_note_excerpt`，恢复 / 导入走
    /// `clear_note_excerpt_cache`，残留只可能来自异常路径）。输出顺序与内容不变（`SELECT id FROM notes` 的顺序）。
    pub fn list_note_excerpts(&self) -> Result<Vec<(String, String)>, StorageError> {
        self.refresh_mmap();
        let ids: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT id FROM notes")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        // 按下标与 ids 对齐：Some = 已有摘录（缓存命中，或下面补读的）
        let mut excerpts: Vec<Option<String>> = Vec::with_capacity(ids.len());
        let cache_len_mismatch = match self.note_excerpts.try_borrow() {
            Ok(cache) => {
                let mismatch = cache.len() != ids.len();
                for id in &ids {
                    excerpts.push(cache.get(id).cloned());
                }
                mismatch
            }
            Err(_) => {
                excerpts.resize_with(ids.len(), || None);
                false
            }
        };
        // 缺失的（下标, id），400 个一批读正文
        let missing: Vec<(usize, &str)> = excerpts
            .iter()
            .enumerate()
            .filter_map(|(i, excerpt)| excerpt.is_none().then_some((i, ids[i].as_str())))
            .collect();
        for chunk in missing.chunks(400) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!("SELECT id, body FROM notes WHERE id IN ({placeholders})");
            let mut stmt = self.conn.prepare(&sql)?;
            let id_refs: Vec<&str> = chunk.iter().map(|(_, id)| *id).collect();
            let index: HashMap<&str, usize> = chunk.iter().map(|(i, id)| (*id, *i)).collect();
            let mut rows = stmt.query(rusqlite::params_from_iter(id_refs.iter()))?;
            while let Some(row) = rows.next()? {
                let id: String = row.get(0)?;
                let body: String = row.get(1)?;
                let excerpt = excerpt_of(&body);
                if let Ok(mut cache) = self.note_excerpts.try_borrow_mut() {
                    cache.insert(id.clone(), excerpt.clone());
                }
                if let Some(&i) = index.get(id.as_str()) {
                    excerpts[i] = Some(excerpt);
                }
            }
        }
        if cache_len_mismatch {
            let live_ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
            if let Ok(mut cache) = self.note_excerpts.try_borrow_mut() {
                cache.retain(|id, _| live_ids.contains(id.as_str()));
            }
        }
        Ok(ids
            .into_iter()
            .zip(excerpts)
            .filter_map(|(id, excerpt)| excerpt.map(|excerpt| (id, excerpt)))
            .collect())
    }

    /// 写路径提交后更新单篇笔记的摘录缓存（规则仍由 core 决定）。
    pub(crate) fn cache_note_excerpt(&self, id: &str, body: &str) {
        if let Ok(mut cache) = self.note_excerpts.try_borrow_mut() {
            cache.insert(id.to_string(), excerpt_of(body));
        }
    }

    /// 永久删除笔记后移除其摘录缓存。
    pub(crate) fn remove_note_excerpt(&self, id: &str) {
        if let Ok(mut cache) = self.note_excerpts.try_borrow_mut() {
            cache.remove(id);
        }
    }

    /// 完整恢复 / 重新种子后清空摘录缓存，下一次列表冷读重建。
    pub(crate) fn clear_note_excerpt_cache(&self) {
        if let Ok(mut cache) = self.note_excerpts.try_borrow_mut() {
            cache.clear();
        }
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
        self.clear_mentions_cache();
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
        self.clear_mentions_cache();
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
        })?;
        self.remove_note_excerpt(id);
        self.remove_note_revision_summaries(id);
        self.clear_mentions_cache();
        Ok(())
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
