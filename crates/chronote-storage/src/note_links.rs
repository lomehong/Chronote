//! 笔记 ↔ 笔记链接索引（技术方案 §33）。正文的 `chronote-note://<id>[#h=…|#t=…]` Markdown 链接
//! 是**真相**；`note_links` 表是派生索引，保存笔记时由 [`sync_note_links_tx`] 同步、迁移时由
//! [`backfill_links_tx`] 回填。反向链接面板与「谁链接到我」靠表查，不用每次扫全库正文。
//!
//! 解析用 `pulldown-cmark` 事件流（不用正则）：只认 Markdown 链接 / 自动链接的目标，代码块里
//! 出现的字样不算。指向不存在笔记的链接不建索引行（外键会拒），正文里原样保留。

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use rusqlite::{params, Connection, Transaction};

use chronote_core::ids::new_id;

use crate::error::StorageError;
use crate::Db;

/// 链接协议前缀（大小写不敏感，与渲染白名单、前端 `noteLinks.ts` 同一约定）。
const SCHEME: &str = "chronote-note://";

/// 从正文解析出的一条出链：目标笔记 id 与锚（`#h=…` / `#t=…` 原样，不含 `#`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingLink {
    pub to_note_id: String,
    /// 锚（去掉前导 `#`；没有锚为空串）
    pub anchor: String,
}

/// 一条已建的链接行（反向 / 正向面板用）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NoteLink {
    pub id: String,
    pub from_note_id: String,
    pub to_note_id: String,
    #[serde(default)]
    pub anchor: String,
    pub created_at: String,
}

/// 解析正文里所有指向笔记的链接（去重：同一目标 + 同一锚只算一条）。
pub fn parse_note_links(body: &str) -> Vec<OutgoingLink> {
    let mut out: Vec<OutgoingLink> = Vec::new();
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    // 代码块 / 行内代码里的字样由解析器产出为 Text / Code 事件而不是 Link，天然不算链接
    for event in Parser::new(body) {
        if let Event::Start(Tag::Link { dest_url, .. }) = event {
            if let Some(link) = parse_dest(&dest_url) {
                if seen.insert((link.to_note_id.clone(), link.anchor.clone())) {
                    out.push(link);
                }
            }
        }
    }
    out
}

/// 解析单个链接目标；不是笔记链接返回 `None`。锚原样保留（未解码——定位由前端做）。
fn parse_dest(dest: &str) -> Option<OutgoingLink> {
    let lower = dest.to_ascii_lowercase();
    if !lower.starts_with(SCHEME) {
        return None;
    }
    let rest = &dest[SCHEME.len()..];
    let (id, anchor) = match rest.find('#') {
        Some(at) => (&rest[..at], rest[at + 1..].to_string()),
        None => (rest, String::new()),
    };
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    Some(OutgoingLink {
        to_note_id: id.to_string(),
        anchor,
    })
}

/// 把一篇笔记的出链同步进索引：先删旧行、再按正文重建。在调用方的事务里执行。
/// 目标笔记不存在的链接静默跳过（正文保留，面板里由前端标「已失效」——索引不记它，
/// 这样不会因为外键失败而让整次保存失败）。
pub(crate) fn sync_note_links_tx(
    tx: &Transaction,
    note_id: &str,
    body: &str,
    now: &str,
) -> Result<(), StorageError> {
    tx.execute("DELETE FROM note_links WHERE from_note_id = ?1", [note_id])?;
    for link in parse_note_links(body) {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1)",
            [&link.to_note_id],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if !exists {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO note_links (id, from_note_id, to_note_id, anchor, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id(), note_id, link.to_note_id, link.anchor, now],
        )?;
    }
    Ok(())
}

/// 重建整库的链接索引（迁移 3 → 4 的回填，以及恢复备份后）。幂等。
pub(crate) fn backfill_links_tx(tx: &Transaction, now: &str) -> Result<(), StorageError> {
    tx.execute("DELETE FROM note_links", [])?;
    let rows: Vec<(String, String)> = {
        let mut stmt = tx.prepare("SELECT id, body FROM notes")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };
    for (note_id, body) in rows {
        sync_note_links_tx(tx, &note_id, &body, now)?;
    }
    Ok(())
}

/// 从 `note_id` 出去的链接（按目标 id 排序）。
pub(crate) fn links_from_tx(
    conn: &Connection,
    note_id: &str,
) -> Result<Vec<NoteLink>, StorageError> {
    query_links(
        conn,
        "SELECT id, from_note_id, to_note_id, anchor, created_at FROM note_links \
         WHERE from_note_id = ?1 ORDER BY to_note_id, anchor",
        [note_id],
    )
}

/// 指向 `note_id` 的链接（反向链接；按来源 id 排序）。
pub(crate) fn links_to_tx(conn: &Connection, note_id: &str) -> Result<Vec<NoteLink>, StorageError> {
    query_links(
        conn,
        "SELECT id, from_note_id, to_note_id, anchor, created_at FROM note_links \
         WHERE to_note_id = ?1 ORDER BY from_note_id, anchor",
        [note_id],
    )
}

/// 某条链接行（删除 / 解除时按 id 取）。
pub(crate) fn link_by_id_tx(conn: &Connection, id: &str) -> Result<Option<NoteLink>, StorageError> {
    query_links(
        conn,
        "SELECT id, from_note_id, to_note_id, anchor, created_at FROM note_links WHERE id = ?1",
        [id],
    )
    .map(|mut v| {
        if v.is_empty() {
            None
        } else {
            Some(v.remove(0))
        }
    })
}

fn query_links(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<NoteLink>, StorageError> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, link_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NoteLink> {
    Ok(NoteLink {
        id: row.get(0)?,
        from_note_id: row.get(1)?,
        to_note_id: row.get(2)?,
        anchor: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
        created_at: row.get(4)?,
    })
}

impl Db {
    /// 面板用：指向 `note_id` 的链接（反向）与从它出去的链接（正向），都带对面的标题摘要。
    /// 另一端已永久删除的行不返回（外键已级联）；在回收站的返回并由调用方标灰。
    pub fn note_links_around(
        &self,
        note_id: &str,
    ) -> Result<(Vec<NoteLink>, Vec<NoteLink>), StorageError> {
        Ok((
            links_to_tx(&self.conn, note_id)?,
            links_from_tx(&self.conn, note_id)?,
        ))
    }

    /// 把 `note_id` 正文里第一处「目标标题的出现」改写成 Markdown 笔记链接。
    /// 优先改《标题》书名号引用（更明确），没有再改裸标题；都没有返回 `Ok(false)`。
    /// 走 `update_note` 路径：记历史版本、动 `updated_at`、同步链接索引。
    pub fn note_link_add(
        &mut self,
        note_id: &str,
        target_id: &str,
        target_title: &str,
        now: &str,
    ) -> Result<bool, StorageError> {
        let Some(note) = self.get_note(note_id)? else {
            return Ok(false);
        };
        let title = target_title.trim();
        if title.is_empty() {
            return Ok(false);
        }
        let body = &note.body;
        let bracketed = format!("《{title}》");
        let link_text = format!("[《{title}》](chronote-note://{target_id})");
        let new_body = if body.contains(&bracketed) {
            body.replacen(&bracketed, &link_text, 1)
        } else if body.contains(title) {
            body.replacen(title, &link_text, 1)
        } else {
            return Ok(false);
        };
        // 已经是链接（避免重复包裹）：正文里已含同一目标链接就不动
        if parse_note_links(&note.body)
            .iter()
            .any(|l| l.to_note_id == target_id)
        {
            return Ok(false);
        }
        let outcome = self.update_note(note_id, &note.title, &new_body, now)?;
        let _ = outcome;
        Ok(true)
    }

    /// 解除一条链接：把 `from_note_id` 正文里指向 `to_note_id` 的那处 Markdown 链接
    /// 还原成它的链接文字（`[《甲》](chronote-note://x)` → `《甲》`）。走 `update_note`。
    pub fn note_link_remove(&mut self, link_id: &str, now: &str) -> Result<bool, StorageError> {
        let Some(link) = link_by_id_tx(&self.conn, link_id)? else {
            return Ok(false);
        };
        let Some(note) = self.get_note(&link.from_note_id)? else {
            return Ok(false);
        };
        let new_body = strip_links_to(&note.body, &link.to_note_id);
        if new_body == note.body {
            return Ok(false);
        }
        self.update_note(&link.from_note_id, &note.title, &new_body, now)?;
        Ok(true)
    }
}

/// 把正文里所有指向 `target` 的 Markdown 链接还原成链接文字（`[《甲》](chronote-note://x)` → `《甲》`）。
/// 用解析器拿到每个链接的整体字节区间（不用正则猜），从后往前替换以免偏移失效。
pub(crate) fn strip_links_to(body: &str, target: &str) -> String {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<usize> = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                if parse_dest(&dest_url).is_some_and(|l| l.to_note_id == target) {
                    open = Some(range.start);
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some(start) = open.take() {
                    spans.push((start, range.end));
                }
            }
            _ => {}
        }
    }
    if spans.is_empty() {
        return body.to_string();
    }
    let mut out = body.to_string();
    for (start, end) in spans.into_iter().rev() {
        if let Some(text) = link_text_of(&out[start..end]) {
            out.replace_range(start..end, &text);
        }
    }
    out
}

/// 从 `[text](url)` 里取 `text`（不支持嵌套方括号——笔记链接的文字是《标题》，不会嵌套）。
fn link_text_of(slice: &str) -> Option<String> {
    let rest = slice.strip_prefix('[')?;
    let close = rest.find("](")?;
    Some(rest[..close].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_note_links_with_and_without_anchors() {
        let body =
            "见 [《甲》](chronote-note://n1) 与 [《乙》](chronote-note://n2#h=%E4%BD%BF%E7%94%A8) \
                    还有 [丙](CHRONOTE-NOTE://n3#t=abc)。";
        let links = parse_note_links(body);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].to_note_id, "n1");
        assert_eq!(links[0].anchor, "");
        assert_eq!(links[1].to_note_id, "n2");
        assert_eq!(links[1].anchor, "h=%E4%BD%BF%E7%94%A8");
        assert_eq!(links[2].to_note_id, "n3");
        assert_eq!(links[2].anchor, "t=abc");
    }

    #[test]
    fn ignores_links_in_code_and_non_note_schemes() {
        let body = "正常 [a](chronote-note://n1)。\n\n```\n[代码里](chronote-note://n9)\n```\n\n\
                    行内 `[x](chronote-note://n8)` 不算，[外链](https://example.com) 也不算。";
        let links = parse_note_links(body);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].to_note_id, "n1");
    }

    #[test]
    fn dedupes_same_target_and_anchor_and_skips_empty_id() {
        let body = "[a](chronote-note://n1) [b](chronote-note://n1) [c](chronote-note://n1#h=x) [d](chronote-note://)";
        let links = parse_note_links(body);
        assert_eq!(links.len(), 2);
    }

    #[test]
    fn strips_only_links_to_target() {
        let body = "见 [《甲》](chronote-note://n1) 与 [《乙》](chronote-note://n2#h=x)，外链 [e](https://x.y)。";
        assert_eq!(
            strip_links_to(body, "n1"),
            "见 《甲》 与 [《乙》](chronote-note://n2#h=x)，外链 [e](https://x.y)。"
        );
        assert_eq!(strip_links_to(body, "n9"), body);
    }

    #[test]
    fn autolinks_count_too() {
        let body = "<chronote-note://n7>";
        let links = parse_note_links(body);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].to_note_id, "n7");
    }
}
