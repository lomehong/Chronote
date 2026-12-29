//! 印象笔记导入页脚的解析与剥离（技术方案 §31）：把 v0.2.11 及之前导入时写在正文末尾的
//! 「笔记本 / 标签」说明行还原成真实的笔记本与标签。
//!
//! 页脚由 `chronote-markdown::enex::compose_import_note` 生成，格式完全确定：
//! `正文 + "\n\n---\n" + "*来自印象笔记( · 笔记本：X)?( · 标签：a、b)*" + ("\n原文链接：…")?`
//! （正文为空时没有 `---` 前缀；超长截断标记「\n\n（正文过长，已截断）」在页脚之后。）
//! 解析只锚定在正文末尾，且要求整段结构完全吻合——不吻合就返回 `None`，绝不动用户手写的正文。
//!
//! 名字在写入时经过 `escape_plain_text` 转义（反斜杠 + ASCII 标点），这里反转义回来。

use rusqlite::params;

use crate::error::StorageError;

/// 名字里的转义只出现在 ASCII 标点前（`escape_plain_text` / `push_escaped` 只在这些字符前加反斜杠），
/// 反转义就是把反斜杠去掉。
fn unescape_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(&next) = chars.peek() {
                if next.is_ascii_punctuation() {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out
}

/// 从正文末尾解析出的归属：`body` 是剥掉页脚后的正文（保留原文链接行与截断标记）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFooter {
    pub notebook: Option<String>,
    pub tags: Vec<String>,
    pub body: String,
}

const ITALIC_PREFIX: &str = "*来自印象笔记";
const SOURCE_LINK_PREFIX: &str = "原文链接：";
const TRUNCATION_MARK: &str = "（正文过长，已截断）";

/// 一次性迁移（schema v2 → v3 的一部分）：扫描全部笔记，把末尾的导入页脚还原成真实结构——
/// 建笔记本与标签、回填 `notes.notebook_id`、写 `note_tags`、正文剥掉页脚（保留原文链接行与
/// 截断标记）。没有页脚的笔记不动。`default_notebook_id` 是没有笔记本的笔记的归属。
pub(crate) fn migrate_note_footers(
    tx: &rusqlite::Transaction,
    default_notebook_id: &str,
    now: &str,
) -> Result<(), StorageError> {
    let mut stmt = tx.prepare("SELECT id, body FROM notes")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut updates = Vec::new();
    for row in rows {
        let (id, body) = row?;
        if let Some(parsed) = parse_trailing_footer(&body) {
            updates.push((id, parsed));
        }
    }
    drop(stmt);
    for (id, parsed) in updates {
        let notebook_id = match parsed.notebook.as_deref() {
            Some(name) => crate::notebooks::ensure_by_name_tx(tx, name, now)?,
            None => default_notebook_id.to_string(),
        };
        tx.execute(
            "UPDATE notes SET body = ?2, notebook_id = ?3 WHERE id = ?1",
            params![id.as_str(), parsed.body.as_str(), notebook_id.as_str()],
        )?;
        for tag in &parsed.tags {
            if let Some(tag_id) = crate::tags::ensure_by_name_tx(tx, tag, now)? {
                tx.execute(
                    "INSERT OR IGNORE INTO note_tags (note_id, tag_id) VALUES (?1, ?2)",
                    params![id.as_str(), tag_id],
                )?;
            }
        }
    }
    Ok(())
}

/// 解析正文末尾的页脚；结构不完全吻合（或正文根本没有页脚）返回 `None`。
/// 原文链接行（页脚第二行）是内容来源不是结构：保留在返回的 `body` 里。
pub fn parse_trailing_footer(body: &str) -> Option<ParsedFooter> {
    // 截断标记在页脚之后：先摘下来，最后原样接回（标记前还有 `\n\n`，一并去掉）
    let (work, truncation) = match body.strip_suffix(TRUNCATION_MARK) {
        Some(head) => (head.trim_end_matches('\n'), true),
        None => (body, false),
    };

    // 斜体行的位置：可能是最后一行，或倒数第二行（最后一行是保留的原文链接）
    let (before_last, last_line) = match work.rsplit_once('\n') {
        Some((head, last)) => (head, last),
        None => ("", work),
    };
    let (before_italic, italic, link_line) = if last_line.starts_with(SOURCE_LINK_PREFIX) {
        let (head, italic) = match before_last.rsplit_once('\n') {
            Some((head, last)) => (head, last),
            None => ("", before_last),
        };
        (head, italic, Some(last_line))
    } else {
        (before_last, last_line, None)
    };

    // 斜体行：整行必须是 `*来自印象笔记…*`
    let inner = italic.strip_prefix(ITALIC_PREFIX)?.strip_suffix('*')?;

    // 斜体行之前：要么以 `\n\n---` 结尾（原正文非空；`---` 后的换行已被上面消费），要么正文为空、
    // 斜体行就是开头
    let rest = match before_italic.strip_suffix("\n\n---") {
        Some(head) => head.trim_end().to_string(),
        None => {
            if before_italic.is_empty() {
                String::new()
            } else {
                return None;
            }
        }
    };

    // 段内按 ` · ` 拆：`笔记本：X`、`标签：a、b`（顺序固定，缺省的段不出现；inner 以分隔符开头）
    let mut notebook = None;
    let mut tags = Vec::new();
    for part in inner.split(" · ").filter(|part| !part.is_empty()) {
        if let Some(name) = part.strip_prefix("笔记本：") {
            if notebook.is_some() || name.is_empty() {
                return None;
            }
            notebook = Some(unescape_name(name));
            continue;
        }
        if let Some(list) = part.strip_prefix("标签：") {
            if !tags.is_empty() {
                return None;
            }
            for tag in list.split('、') {
                let tag = unescape_name(tag);
                if !tag.is_empty() {
                    tags.push(tag);
                }
            }
            continue;
        }
        return None;
    }
    // 一段都没有（只有「来自印象笔记」）也算页脚：归属为空，进默认笔记本

    let mut out = rest;
    if let Some(link) = link_line {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(link);
    }
    if truncation {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(TRUNCATION_MARK);
    }
    Some(ParsedFooter {
        notebook,
        tags,
        body: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_exact_footer_shapes_the_importer_wrote() {
        // 完整：笔记本 + 标签
        let parsed = parse_trailing_footer(
            "正文第一段\n\n---\n*来自印象笔记 · 笔记本：工作 · 标签：甲、乙*",
        )
        .expect("full");
        assert_eq!(parsed.notebook.as_deref(), Some("工作"));
        assert_eq!(parsed.tags, ["甲", "乙"]);
        assert_eq!(parsed.body, "正文第一段");
        // 只有笔记本 + 原文链接行（保留）
        let parsed = parse_trailing_footer(
            "剪藏正文\n\n---\n*来自印象笔记 · 笔记本：工作*\n原文链接：[https://example.com/a](https://example.com/a)",
        )
        .expect("link");
        assert_eq!(parsed.notebook.as_deref(), Some("工作"));
        assert!(parsed.tags.is_empty());
        assert_eq!(
            parsed.body,
            "剪藏正文\n\n原文链接：[https://example.com/a](https://example.com/a)"
        );
        // 只有「来自印象笔记」：空标题空标签的导入
        let parsed = parse_trailing_footer("\n\n---\n*来自印象笔记*").expect("bare");
        assert_eq!(parsed.notebook, None);
        assert!(parsed.tags.is_empty());
        assert_eq!(parsed.body, "");
        // 空正文 + 页脚（compose 在空正文时不写 ---）
        let parsed = parse_trailing_footer("*来自印象笔记 · 笔记本：工作*").expect("empty body");
        assert_eq!(parsed.body, "");
    }

    #[test]
    fn parses_footers_followed_by_the_truncation_mark() {
        let parsed = parse_trailing_footer(
            "长文\n\n---\n*来自印象笔记 · 笔记本：工作 · 标签：甲*\n\n（正文过长，已截断）",
        )
        .expect("truncated");
        assert_eq!(parsed.notebook.as_deref(), Some("工作"));
        assert_eq!(parsed.tags, ["甲"]);
        assert_eq!(parsed.body, "长文\n\n（正文过长，已截断）");
    }

    #[test]
    fn unescapes_names_written_through_escape_plain_text() {
        let parsed = parse_trailing_footer(
            "正文\n\n---\n*来自印象笔记 · 笔记本：\\-旧事\\*记 · 标签：\\[核心\\]、C\\+\\+*",
        )
        .expect("escaped");
        assert_eq!(parsed.notebook.as_deref(), Some("-旧事*记"));
        assert_eq!(parsed.tags, ["[核心]", "C++"]);
    }

    #[test]
    fn refuses_bodies_that_do_not_end_with_the_exact_footer_block() {
        // 普通正文没有页脚
        assert_eq!(parse_trailing_footer("普通正文"), None);
        assert_eq!(parse_trailing_footer(""), None);
        // 斜体行出现在中间（后面还有别的内容）不匹配
        assert_eq!(
            parse_trailing_footer("*来自印象笔记 · 笔记本：工作*\n\n后续内容"),
            None
        );
        // 用户手写的类似行：段内容不是「笔记本：/标签：」就不认
        assert_eq!(
            parse_trailing_footer("正文\n\n---\n*来自印象笔记的读后感*"),
            None
        );
        // 缺 `---` 前缀且前面还有正文：不匹配（导入器在正文非空时一定会写 ---）
        assert_eq!(
            parse_trailing_footer("正文\n*来自印象笔记 · 笔记本：工作*"),
            None
        );
        // 重复段 / 未知段：不认
        assert_eq!(
            parse_trailing_footer("正文\n\n---\n*来自印象笔记 · 笔记本：甲 · 笔记本：乙*"),
            None
        );
        assert_eq!(
            parse_trailing_footer("正文\n\n---\n*来自印象笔记 · 作者：某人*"),
            None
        );
    }
}
