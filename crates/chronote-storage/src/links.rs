//! 任务 ↔ 笔记关联的存储操作：关联 / 解除、两个方向的“新建并关联”，以及笔记正文搜索。

use std::collections::HashMap;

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
        self.refresh_mmap();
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
            let (note, body) = row?;
            let snippet = make_snippet(&body, q);
            hits.push(NoteSearchHit { note, snippet });
        }
        // 标签一次批量补齐（§35）：以前每条命中各发一次 `tags_of_note`，100 条命中就是 100 次查询。
        attach_tags_batch(&self.conn, &mut hits)?;
        Ok(hits)
    }

    /// 限量搜索（Agent 工具用）：同一读事务内返回准确总数与至多 `limit` 条带片段的命中，
    /// 只为返回的片段生成正文片段，避免为全部命中构造摘要。
    ///
    /// §36 起只扫一遍：窗口计数 `count(*) OVER ()` 只投影 id（不把全部命中的正文物化进窗口），
    /// 再按 id 取这一页的正文造片段。以前是 `count(*)` 与分页查询各扫一遍 LIKE——`notes_snapshot_v2`
    /// 按 `created_at` 排、服务不了 `ORDER BY updated_at DESC`，分页查询也得全扫，未命中时是双倍代价
    /// （5,000 篇未命中：不开 mmap 时 245 → 123 ms，开 mmap 后 234 → 68 ms，探针 `perf_probe_scan_matrix`）。
    /// 总数仍精确。
    pub fn search_notes_limited(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<(usize, Vec<NoteSearchHit>), StorageError> {
        let q = search::normalize_query(query);
        if q.is_empty() {
            return Ok((0, Vec::new()));
        }
        self.refresh_mmap();
        let pattern = format!("%{}%", escape_like(q));
        let limit = limit.max(1);
        let tx = self.conn.unchecked_transaction()?;
        let mut page: Vec<String> = Vec::new();
        let mut total = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"SELECT id, count(*) OVER () FROM notes
                 WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')
                 ORDER BY updated_at DESC, id DESC LIMIT ?2"#,
            )?;
            let rows = stmt.query_map(params![&pattern, limit as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (id, n) = row?;
                total = n.max(0) as usize;
                page.push(id);
            }
        }
        // 这一页的正文：按 id 取（400 个一批，SQLite 变量上限 999，留余量），按 `page` 的顺序拼回
        let mut hits: Vec<NoteSearchHit> = Vec::with_capacity(page.len());
        for chunk in page.chunks(400) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT id, title, created_at, updated_at, body, notebook_id FROM notes WHERE id IN ({placeholders})"
            );
            let mut stmt = tx.prepare(&sql)?;
            let ids: Vec<&str> = chunk.iter().map(String::as_str).collect();
            let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |row| {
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
            let mut by_id: HashMap<String, NoteSearchHit> = HashMap::with_capacity(chunk.len());
            for row in rows {
                let (note, body) = row?;
                let snippet = make_snippet(&body, q);
                by_id.insert(note.id.clone(), NoteSearchHit { note, snippet });
            }
            for id in chunk {
                if let Some(hit) = by_id.remove(id) {
                    hits.push(hit);
                }
            }
        }
        attach_tags_batch(&tx, &mut hits)?;
        tx.commit()?;
        Ok((total, hits))
    }

    /// 读取笔记摘要（供其他模块使用）。
    pub fn get_note_summary(&self, id: &str) -> Result<Option<NoteSummary>, StorageError> {
        find_note_summary(&self.conn, id)
    }
}

/// 给一组搜索命中批量补标签名（按名字排序）：一条 `IN (…)` 查询代替逐条 `tags_of_note`。
/// 分块 400 个 id（SQLite 变量上限 999，留余量）；`Connection` 参数让读事务（`&Transaction` 解引用）也能用。
pub(crate) fn attach_tags_batch(
    conn: &Connection,
    hits: &mut [NoteSearchHit],
) -> Result<(), StorageError> {
    if hits.is_empty() {
        return Ok(());
    }
    let mut by_note: HashMap<String, Vec<String>> = HashMap::new();
    for chunk in hits.chunks(400) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT nt.note_id, t.name FROM note_tags nt \
             JOIN tags t ON t.id = nt.tag_id WHERE nt.note_id IN ({placeholders}) \
             ORDER BY t.name, nt.note_id"
        );
        let ids: Vec<&str> = chunk.iter().map(|h| h.note.id.as_str()).collect();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (note_id, name) = row?;
            by_note.entry(note_id).or_default().push(name);
        }
    }
    for hit in hits {
        if let Some(tags) = by_note.remove(&hit.note.id) {
            hit.note.tags = tags;
        }
    }
    Ok(())
}

/// LIKE 字面量转义：`\`、`%`、`_` 前加反斜杠（配合 `ESCAPE '\'\'`）。
pub(crate) fn escape_like(q: &str) -> String {
    let mut out = String::with_capacity(q.len());
    for ch in q.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// 片段里命中前预留的字符数与总长度（标量）。
const SNIPPET_BEFORE: usize = 24;
const SNIPPET_LEN: usize = 72;
/// 取窗口时命中前 / 命中后各留多少个**原文**标量：压平会折叠空白，留得比成品多才凑得够。
const WINDOW_BEFORE: usize = SNIPPET_BEFORE + 8;
const WINDOW_AFTER: usize = SNIPPET_LEN + 64;

/// 正文片段：把换行 / 制表压成空格、连续空白折叠成一个，围绕首个匹配位置取约 72 个字符，
/// 两端截断时加省略号。
///
/// §35 起不再整篇 flatten + `Vec<char>`（10 万字的笔记每条命中都要为此分配两份全文）：
/// 先在原文上找命中（ASCII 不区分大小写），再只把**命中前后一小段**拿去压平、截取。
/// 找不到命中（比如只匹配在标题里）就从正文开头取。
pub(crate) fn make_snippet(body: &str, query: &str) -> String {
    let needle = query.to_ascii_lowercase();
    let hit = find_ascii_ci(body, &needle);
    let (window_start, window_end) = snippet_window(body, hit);
    let window = &body[window_start..window_end];
    let flat = flatten_whitespace(window);
    let flat_len = flat.chars().count();
    let match_char = find_ascii_ci(&flat, &needle).map_or(0, |at| flat[..at].chars().count());
    let start = match_char.saturating_sub(SNIPPET_BEFORE).min(flat_len);
    let end = (start + SNIPPET_LEN).min(flat_len);
    let mut out: String = flat.chars().skip(start).take(end - start).collect();
    if window_start > 0 || start > 0 {
        out.insert(0, '…');
    }
    if end < flat_len || window_end < body.len() {
        out.push('…');
    }
    out
}

/// 在 `hay` 里找 `needle` 首次出现的字节位置：ASCII 字母不区分大小写，其余字节精确比较。
/// 等价于 `hay.to_ascii_lowercase().find(needle)`（调用方传的 `needle` 已小写），但不分配整篇小写副本。
pub(crate) fn find_ascii_ci(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let (hay, needle) = (text.as_bytes(), needle.as_bytes());
    let mut from = 0;
    while let Some(offset) = hay[from..]
        .iter()
        .position(|b| b.eq_ignore_ascii_case(&needle[0]))
    {
        let at = from + offset;
        let candidate = hay.get(at..at + needle.len())?;
        let hit = text.is_char_boundary(at)
            && candidate
                .iter()
                .zip(needle)
                .all(|(a, b)| a.eq_ignore_ascii_case(b));
        if hit {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// 压平一段正文：空白（换行 / 制表 / 连续空格）折叠成单个空格，首尾空白去掉。
fn flatten_whitespace(text: &str) -> String {
    let mut flat = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space {
            if !flat.is_empty() {
                flat.push(' ');
            }
            pending_space = false;
        }
        flat.push(ch);
    }
    flat
}

/// 命中周围的原文窗口（字节区间，char 边界安全）：命中前最多 `WINDOW_BEFORE` 个标量，
/// 命中起最多 `WINDOW_AFTER` 个标量；没命中就从正文开头取 `WINDOW_AFTER` 个标量。
fn snippet_window(body: &str, hit: Option<usize>) -> (usize, usize) {
    let Some(hit) = hit else {
        let end = body
            .char_indices()
            .nth(WINDOW_AFTER)
            .map_or(body.len(), |(i, _)| i);
        return (0, end);
    };
    let start = body[..hit]
        .char_indices()
        .rev()
        .nth(WINDOW_BEFORE - 1)
        .map_or(0, |(i, _)| i);
    let end = body[hit..]
        .char_indices()
        .nth(WINDOW_AFTER)
        .map_or(body.len(), |(i, _)| hit + i);
    (start, end)
}

#[cfg(test)]
mod snippet_tests {
    use super::*;

    #[test]
    fn snippet_folds_whitespace_and_marks_truncation() {
        // 命中前有 40 个字（超过 SNIPPET_BEFORE），命中后正文还很长：两端都该有省略号
        let body = "开头".repeat(20)
            + "\n\n第二行里有\t检索词 在这里，后面还有很长的正文。"
            + &"尾巴".repeat(60);
        let got = make_snippet(&body, "检索词");
        assert!(got.contains("检索词"), "{got}");
        assert!(
            !got.contains('\n') && !got.contains('\t'),
            "换行 / 制表压成空格：{got}"
        );
        assert!(got.starts_with('…'), "前面被截断加省略号：{got}");
        assert!(got.ends_with('…'), "后面被截断加省略号：{got}");
        assert!(
            got.chars().count() <= SNIPPET_LEN + 2,
            "长度约 72：{}",
            got.chars().count()
        );
        // 空白折叠：不会出现连续两个空格
        assert!(!got.contains("  "), "{got}");
        // 命中在片段中段：前面正好 SNIPPET_BEFORE 个字符（按标量数，不是字节数）
        let head = got.trim_start_matches('…');
        let before = head
            .find("检索词")
            .map_or(0, |at| head[..at].chars().count());
        assert_eq!(before, SNIPPET_BEFORE, "{got}");
    }

    #[test]
    fn snippet_is_ascii_case_insensitive_and_starts_at_head_when_no_hit() {
        let body = format!(
            "开头。{}Rust 在这里。{}",
            "前".repeat(100),
            "后".repeat(100)
        );
        let got = make_snippet(&body, "rust");
        assert!(got.contains("Rust"), "ASCII 不区分大小写命中：{got}");
        assert!(got.starts_with('…') && got.ends_with('…'), "{got}");
        let head = make_snippet("只有正文没有命中词。", "不存在");
        assert_eq!(head, "只有正文没有命中词。", "没命中从头取：{head}");
        let long_head = make_snippet(&"字".repeat(300), "不存在");
        assert!(
            long_head.starts_with("字") && long_head.ends_with('…') && !long_head.starts_with('…'),
            "没命中的长正文：从头取 72 个再加尾部省略号：{long_head}"
        );
    }

    #[test]
    fn snippet_handles_multibyte_and_no_panic_on_edges() {
        // 多字节字符不会被首字节误配（「检」的 UTF-8 首字节 0xE6 只会落在 char 边界上）
        let body = "中文中文Rust中文中文";
        let got = make_snippet(body, "Rust");
        assert_eq!(got, body, "短正文原样：{got}");
        assert_eq!(make_snippet("", "x"), "");
        assert_eq!(make_snippet("短", ""), "短");
        assert_eq!(make_snippet("  \n\t ", "x"), "");
        // 首字节相同但整体不同：不能误判命中
        assert_eq!(make_snippet("甲乙丙", "甲乙丁"), "甲乙丙");
    }

    #[test]
    fn find_ascii_ci_matches_lowercase_find() {
        let hay = "AbC 中文 deF 中文 abc";
        assert_eq!(find_ascii_ci(hay, "abc"), Some(0));
        assert_eq!(find_ascii_ci(hay, "def"), Some("AbC 中文 ".len()));
        assert_eq!(find_ascii_ci(hay, "中文 de"), Some("AbC ".len()));
        assert_eq!(find_ascii_ci(hay, "zzz"), None);
        assert_eq!(find_ascii_ci(hay, ""), Some(0));
        assert_eq!(find_ascii_ci("", "a"), None);
        assert_eq!(find_ascii_ci("", ""), Some(0));
        // 结尾只剩部分候选时不能越界
        assert_eq!(find_ascii_ci("ab", "abc"), None);
    }
}
