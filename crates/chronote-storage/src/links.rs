//! 任务 ↔ 笔记关联的存储操作：关联 / 解除、两个方向的“新建并关联”，以及笔记正文搜索。

use chrono::NaiveDate;
use chronote_core::ids::new_id;
use chronote_core::link::Link;
use chronote_core::note::{Note, NoteSummary};
use chronote_core::search;
use chronote_core::task::{NewTask, Task};
use chronote_core::views::notes::NoteSearchHit;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::{in_tx, Db};
use crate::error::StorageError;
use crate::notes::find_note_summary;

/// 关联操作的结果：新建了关系，或这一对本来就已经关联（5.3-4：重复请求返回“已关联”，不报错）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkOutcome {
    Linked,
    AlreadyLinked,
}

/// “从任务新建笔记并关联”的结果（单事务）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedNote {
    pub note: Note,
    pub link: Link,
}

/// “从笔记新建任务并关联”的结果（单事务）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedTask {
    pub task: Task,
    pub link: Link,
}

/// 测试专用故障点（技术方案 11.3）：仅在 `cfg(test)` 下可被注入，用来验证事务原子性。
pub(crate) mod fault {
    #[cfg(test)]
    use std::cell::Cell;

    use crate::error::StorageError;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[allow(dead_code)]
    pub(crate) enum FaultPoint {
        /// 新建笔记并关联：笔记行已插入、关联行尚未插入
        AfterNoteInsert,
        /// 从笔记新建任务：任务行已插入、关联行尚未插入
        AfterTaskInsert,
    }

    #[cfg(test)]
    thread_local! {
        static NEXT: Cell<Option<FaultPoint>> = const { Cell::new(None) };
    }

    /// 在下一步到达 `point` 时返回一次错误（用后即清）。
    #[cfg(test)]
    pub(crate) fn arm(point: FaultPoint) {
        NEXT.with(|c| c.set(Some(point)));
    }

    #[cfg(test)]
    pub(crate) fn disarm() {
        NEXT.with(|c| c.set(None));
    }

    pub(crate) fn fail_point(_point: FaultPoint) -> Result<(), StorageError> {
        #[cfg(test)]
        {
            NEXT.with(|c| {
                if c.get() == Some(_point) {
                    c.set(None);
                    Err(StorageError::Database(format!(
                        "测试注入的故障：{_point:?}"
                    )))
                } else {
                    Ok(())
                }
            })
        }
        #[cfg(not(test))]
        {
            Ok(())
        }
    }
}

fn insert_link_row(conn: &Connection, link: &Link) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO task_note_links (task_id, note_id, created_at) VALUES (?1, ?2, ?3)",
        params![
            link.task_id.as_str(),
            link.note_id.as_str(),
            link.created_at.as_str()
        ],
    )?;
    Ok(())
}

fn require_live_task_row(conn: &Connection, id: &str) -> Result<(), StorageError> {
    let live: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?1 AND deleted_at IS NULL)",
        [id],
        |row| row.get::<_, i64>(0),
    )? != 0;
    if live {
        Ok(())
    } else {
        Err(StorageError::NotFound)
    }
}

fn require_live_note_row(conn: &Connection, id: &str) -> Result<(), StorageError> {
    let live: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1 AND deleted_at IS NULL)",
        [id],
        |row| row.get::<_, i64>(0),
    )? != 0;
    if live {
        Ok(())
    } else {
        Err(StorageError::NotFound)
    }
}

impl Db {
    /// 关联任务与笔记：已关联返回 `AlreadyLinked`（不报错、仍只有一条）；两端必须存在且在回收站外。
    pub fn link(
        &mut self,
        task_id: &str,
        note_id: &str,
        now: &str,
    ) -> Result<LinkOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            require_live_task_row(tx, task_id)?;
            require_live_note_row(tx, note_id)?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO task_note_links (task_id, note_id, created_at) \
                 VALUES (?1, ?2, ?3)",
                params![task_id, note_id, now],
            )?;
            Ok(if inserted > 0 {
                LinkOutcome::Linked
            } else {
                LinkOutcome::AlreadyLinked
            })
        })
    }

    /// 解除关联：只删关系行，不删对象、不改正文（5.3-2）。返回是否真的删掉了一条关系。
    pub fn unlink(&mut self, task_id: &str, note_id: &str) -> Result<bool, StorageError> {
        let removed = self.conn.execute(
            "DELETE FROM task_note_links WHERE task_id = ?1 AND note_id = ?2",
            params![task_id, note_id],
        )?;
        Ok(removed > 0)
    }

    /// 从任务新建笔记并关联（7.2）：`INSERT notes` + `INSERT links` 在同一事务里——
    /// 要么都成，要么都不成（5.3-3、AC-18、AC-22）。`notebook_id` 为空时进默认笔记本。
    pub fn create_note_linked(
        &mut self,
        task_id: &str,
        title: &str,
        body: &str,
        now: &str,
        notebook_id: Option<&str>,
    ) -> Result<CreatedNote, StorageError> {
        let created = in_tx(&mut self.conn, |tx| {
            require_live_task_row(tx, task_id)?;
            let notebook_id = crate::notebooks::ensure_notebook_id_tx(tx, notebook_id, now)?;
            let note = Note::new(new_id(), title, body, now)?;
            let mut note = note;
            note.notebook_id = notebook_id;
            crate::notes::insert_note_row(tx, &note)?;
            fault::fail_point(fault::FaultPoint::AfterNoteInsert)?;
            let link = Link {
                task_id: task_id.to_string(),
                note_id: note.id.clone(),
                created_at: now.to_string(),
            };
            insert_link_row(tx, &link)?;
            Ok(CreatedNote { note, link })
        })?;
        self.cache_note_excerpt(&created.note.id, &created.note.body);
        self.clear_mentions_cache();
        Ok(created)
    }

    /// 从笔记新建任务并关联（7.3）：计划日期可选（`None` = 不选日期，默认无日期，AC-19），
    /// 原笔记正文不变。`INSERT tasks` + `INSERT links` 在同一事务里（AC-22）。
    pub fn create_task_linked(
        &mut self,
        note_id: &str,
        title: &str,
        planned_date: Option<NaiveDate>,
        now: &str,
    ) -> Result<CreatedTask, StorageError> {
        in_tx(&mut self.conn, |tx| {
            require_live_note_row(tx, note_id)?;
            let input = NewTask {
                title: title.to_string(),
                description: String::new(),
                planned_date,
            };
            let task = Task::new(new_id(), &input, now)?;
            crate::tasks::insert_task_row(tx, &task)?;
            fault::fail_point(fault::FaultPoint::AfterTaskInsert)?;
            let link = Link {
                task_id: task.id.clone(),
                note_id: note_id.to_string(),
                created_at: now.to_string(),
            };
            insert_link_row(tx, &link)?;
            Ok(CreatedTask { task, link })
        })
    }

    /// 全部关联（含两端在回收站里的），按 task_id、note_id 排序；快照装载用。
    pub fn list_links(&self) -> Result<Vec<Link>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT task_id, note_id, created_at FROM task_note_links ORDER BY task_id, note_id",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok(Link {
                task_id: row.get(0)?,
                note_id: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    }

    /// 笔记搜索（4.6）：查询去首尾空白，为空返回空结果；匹配标题或正文（SQLite LIKE，
    /// ASCII 字母不区分大小写；`%`、`_`、`\` 作字面量转义）；只返回未在回收站的笔记摘要 + 正文片段，
    /// 按更新时间倒序。只读：不写任何行，不改动 `updated_at`（AC-16）。
    pub fn search_notes(&self, query: &str) -> Result<Vec<NoteSearchHit>, StorageError> {
        let q = search::normalize_query(query);
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = format!("%{}%", escape_like(q));
        let mut stmt = self.conn.prepare(
            r#"SELECT id, title, created_at, updated_at, body, notebook_id FROM notes
             WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')
             ORDER BY updated_at DESC, id DESC"#,
        )?;
        let mapped = stmt.query_map([&pattern], |row| {
            let summary = NoteSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                deleted_at: None,
                notebook_id: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                tags: Vec::new(),
            };
            let body: String = row.get(4)?;
            Ok((summary, body))
        })?;
        let mut hits = Vec::new();
        for row in mapped {
            let (mut note, body) = row?;
            note.tags = Db::tags_of_note(&self.conn, &note.id)?;
            let snippet = make_snippet(&body, q);
            hits.push(NoteSearchHit { note, snippet });
        }
        Ok(hits)
    }

    /// 限量搜索（Agent 工具用）：同一读事务内返回准确总数与至多 `limit` 条带片段的命中，
    /// 只为返回的片段生成正文片段，避免为全部命中构造摘要。
    pub fn search_notes_limited(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<(usize, Vec<NoteSearchHit>), StorageError> {
        let q = search::normalize_query(query);
        if q.is_empty() {
            return Ok((0, Vec::new()));
        }
        let pattern = format!("%{}%", escape_like(q));
        let limit = limit.max(1);
        let tx = self.conn.unchecked_transaction()?;
        let total: i64 = tx.query_row(
            r#"SELECT count(*) FROM notes
             WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')"#,
            params![&pattern],
            |row| row.get(0),
        )?;
        let mut stmt = tx.prepare(
            r#"SELECT id, title, created_at, updated_at, body, notebook_id FROM notes
             WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')
             ORDER BY updated_at DESC, id DESC LIMIT ?2"#,
        )?;
        let mapped = stmt.query_map(params![&pattern, limit as i64], |row| {
            let summary = NoteSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                deleted_at: None,
                notebook_id: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                tags: Vec::new(),
            };
            let body: String = row.get(4)?;
            Ok((summary, body))
        })?;
        let mut hits = Vec::new();
        for row in mapped {
            let (mut note, body) = row?;
            note.tags = Db::tags_of_note(&tx, &note.id)?;
            let snippet = make_snippet(&body, q);
            hits.push(NoteSearchHit { note, snippet });
        }
        drop(stmt);
        tx.commit()?;
        Ok((total.max(0) as usize, hits))
    }

    /// 读取笔记摘要（供其他模块使用）。
    pub fn get_note_summary(&self, id: &str) -> Result<Option<NoteSummary>, StorageError> {
        find_note_summary(&self.conn, id)
    }
}

/// LIKE 字面量转义：`\`、`%`、`_` 前加反斜杠（配合 `ESCAPE '\'\'`）。
fn escape_like(q: &str) -> String {
    let mut out = String::with_capacity(q.len());
    for ch in q.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// 正文片段：把换行压成空格，围绕首个匹配位置取约 72 个字符，两端截断时加省略号。
fn make_snippet(body: &str, query: &str) -> String {
    let flat: String = body
        .chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lowered = flat.to_ascii_lowercase();
    let needle = query.to_ascii_lowercase();
    // to_ascii_lowercase 不改变字节长度，字节位置可直接换算成字符下标。
    let match_char = lowered
        .find(&needle)
        .map(|byte_pos| lowered[..byte_pos].chars().count())
        .unwrap_or(0);
    let start = match_char.saturating_sub(24).min(chars.len());
    let end = (start + 72).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}
