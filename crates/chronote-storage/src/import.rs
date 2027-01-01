//! 从印象笔记导入笔记（技术方案 §29 / §31）：批量写入 + 按「标题 + 创建时间」去重。
//!
//! 时间取导入来源的原始时间，由调用方先换成 `clock.stamp()` 的格式；笔记本与标签按名字就地创建
//! （宽松规范化：去首尾空白、截到 50 个标量；空笔记本名回落到默认笔记本）。整批在同一个
//! `BEGIN IMMEDIATE` 事务里写完，快照由应用壳在提交后重建。校验失败整批回滚、什么都不写。

use std::collections::HashSet;

use chronote_core::ids::new_id;
use chronote_core::note::Note;
use rusqlite::{params, Connection};

use crate::db::{in_tx, Db};
use crate::error::StorageError;
use crate::notebooks::ensure_by_name_tx;
use crate::notes::insert_note_row;
use crate::tags::ensure_by_name_tx as ensure_tag_by_name_tx;

/// 一条待导入的笔记：标题与正文沿用产品规则的上限，时间是 UTC RFC 3339（毫秒、`Z` 结尾）；
/// `notebook` 为空（或纯空白）时进默认笔记本，`tags` 里的空名字跳过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteImport {
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub notebook: String,
    pub tags: Vec<String>,
}

/// 一次导入的结果：新建笔记的 id 与因为重复跳过的条数。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesImported {
    pub ids: Vec<String>,
    pub skipped_duplicates: usize,
}

/// 试运行的结果：这批里有多少条会新建、多少条因为之前导入过而跳过。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportPreview {
    pub new: usize,
    pub duplicates: usize,
}

/// 去重键：标题（与 `validate_title` 一致，去首尾空白）+ 创建时间。
fn key_of(title: &str, created_at: &str) -> (String, String) {
    (title.trim().to_string(), created_at.to_string())
}

/// 已存在的键（含回收站里的笔记：导入过又删掉的不算新笔记）。
fn existing_keys(conn: &Connection) -> Result<HashSet<(String, String)>, StorageError> {
    let mut stmt = conn.prepare("SELECT title, created_at FROM notes")?;
    let keys = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(keys
        .into_iter()
        .map(|(title, created_at)| key_of(&title, &created_at))
        .collect())
}

/// 按顺序把这批的键并进 `keys`，返回每一条是否算新建（之前有过、或本批前面有过都不算）。
/// 去重规则只有这一处：试运行、批量导入、账号导入的「要不要下载」都走它。
fn mark_new(keys: &mut HashSet<(String, String)>, items: &[NoteImport]) -> Vec<bool> {
    items
        .iter()
        .map(|item| keys.insert(key_of(&item.title, &item.created_at)))
        .collect()
}

impl Db {
    /// 试运行：按与 [`Db::import_notes`] 完全相同的规则数出新建与重复的条数（批内的重复也算重复）。
    pub fn preview_import(&self, items: &[NoteImport]) -> Result<ImportPreview, StorageError> {
        let mut keys = existing_keys(&self.conn)?;
        let mut preview = ImportPreview::default();
        for is_new in mark_new(&mut keys, items) {
            if is_new {
                preview.new += 1;
            } else {
                preview.duplicates += 1;
            }
        }
        Ok(preview)
    }

    /// 与 [`Db::preview_import`] 同一套规则，但标出**哪些**条目会新建（返回与 `items` 等长的标记）。
    /// 从账号导入时用它决定哪些笔记需要先下载正文——已经导入过的就不必再下载。
    pub fn import_new_flags(&self, items: &[NoteImport]) -> Result<Vec<bool>, StorageError> {
        let mut keys = existing_keys(&self.conn)?;
        Ok(mark_new(&mut keys, items))
    }

    /// 批量导入：一个事务里写完整批；标题 + 创建时间之前出现过的（含回收站里的、含本批里的）
    /// 跳过。任何一条校验失败整批回滚。
    pub fn import_notes(&mut self, items: &[NoteImport]) -> Result<NotesImported, StorageError> {
        let outcome = in_tx(&mut self.conn, |tx| {
            let now = crate::notebooks::now_stamp();
            let mut keys = existing_keys(tx)?;
            let mut ids = Vec::with_capacity(items.len());
            let mut skipped_duplicates = 0;
            for (item, is_new) in items.iter().zip(mark_new(&mut keys, items)) {
                if !is_new {
                    skipped_duplicates += 1;
                    continue;
                }
                let notebook_id = ensure_by_name_tx(tx, &item.notebook, &now)?;
                let note = Note::with_stamps(
                    new_id(),
                    &item.title,
                    &item.body,
                    &item.created_at,
                    &item.updated_at,
                )?;
                let mut note = note;
                note.notebook_id = notebook_id;
                note.tags = {
                    let mut tags = Vec::new();
                    for raw in &item.tags {
                        let name: String = raw.trim().chars().take(50).collect();
                        if !name.is_empty() && !tags.contains(&name) {
                            tags.push(name);
                        }
                    }
                    tags
                };
                insert_note_row(tx, &note)?;
                for tag in &note.tags {
                    let tag_id = ensure_tag_by_name_tx(tx, tag, &now)?
                        .ok_or_else(|| StorageError::Database(format!("标签名无效：{tag}")))?;
                    tx.execute(
                        "INSERT INTO note_tags (note_id, tag_id) VALUES (?1, ?2)",
                        params![note.id.as_str(), tag_id],
                    )?;
                }
                ids.push(note.id);
            }
            // 批次内顺序插入：先插入的笔记若链接到同批后面的笔记，建行时目标还不存在——
            // 批次结束后按正文重建一次出链索引补齐（§33）
            crate::note_links::backfill_links_tx(tx, &now)?;
            Ok(NotesImported {
                ids,
                skipped_duplicates,
            })
        })?;
        if !outcome.ids.is_empty() {
            self.clear_note_excerpt_cache();
            self.clear_mentions_cache();
        }
        Ok(outcome)
    }
}
