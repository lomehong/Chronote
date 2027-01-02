//! 未链接提及（技术方案 §33）：别的笔记正文里出现了目标笔记的标题、但没建链接——这是 Obsidian
//! 「Unlinked mentions」的做法，也是一张现成的「待整理清单」。
//!
//! 判定规则（所有者 2027-01-01 选定）：裸标题出现（`kind = Title`）与《标题》书名号引用
//! （`kind = Bracketed`）都算；同一篇里两种都有时取书名号（更明确）。排除自己、排除已在
//! `note_links` 里建了链接的。**只读不改**：这里不碰任何正文。
//!
//! 正文不在快照里，所以用一次流式扫描全库（`SELECT id, body`），不是 N 次 LIKE：
//! 2562 篇约 14 MB 正文，单次扫描可接受。结果按目标笔记 id 缓存，任一正文写入时清空。

use rusqlite::{Connection, OptionalExtension};

use chronote_core::views::links::{MentionKind, NoteMention};

use crate::error::StorageError;
use crate::Db;

/// 命中处摘要的半宽（标量）：截取命中前后各这么多字，加省略号。
const EXCERPT_RADIUS: usize = 28;

/// `Db::note_mentions` 的纯计算部分：给定目标标题与全库正文，找出提及。
/// 单独拆出来便于直测（不经数据库）。
#[cfg(test)]
pub(crate) fn find_mentions_in<'a>(
    target_id: &str,
    target_title: &str,
    rows: impl Iterator<Item = &'a (String, String, String)>,
    already_linked: impl Fn(&str) -> bool,
) -> Vec<NoteMention> {
    let title = target_title.trim();
    if title.is_empty() {
        return Vec::new();
    }
    let bracketed = format!("《{title}》");
    let mut out = Vec::new();
    for (id, _title, body) in rows {
        if id == target_id || already_linked(id) {
            continue;
        }
        let (kind, at, hit_len) = if let Some(at) = body.find(&bracketed) {
            (MentionKind::Bracketed, at, bracketed.chars().count())
        } else if let Some(at) = body.find(title) {
            (MentionKind::Title, at, title.chars().count())
        } else {
            continue;
        };
        out.push(NoteMention {
            note_id: id.clone(),
            kind,
            excerpt: excerpt_around(body, at, hit_len),
        });
    }
    out
}

/// 命中处前后一小段：空白折叠、超长加省略号。
pub(crate) fn excerpt_around(body: &str, at: usize, hit_len: usize) -> String {
    let chars: Vec<char> = body.chars().collect();
    // at 是字节偏移；转成标量下标
    let start_scalar = body[..at].chars().count();
    let lo = start_scalar.saturating_sub(EXCERPT_RADIUS);
    let hi = (start_scalar + hit_len + EXCERPT_RADIUS).min(chars.len());
    let mut piece: String = chars[lo..start_scalar].iter().collect();
    piece.push('【');
    piece.extend(&chars[start_scalar..(start_scalar + hit_len).min(chars.len())]);
    piece.push('】');
    piece.extend(&chars[(start_scalar + hit_len).min(chars.len())..hi]);
    let folded: String = piece
        .split(|c: char| c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    if lo > 0 {
        out.push('…');
    }
    out.push_str(&folded);
    if hi < chars.len() {
        out.push('…');
    }
    out
}

/// 读全库未回收笔记的 (id, body)，流式：一行一行取、借用正文（不一次性装进内存，也不拷贝）。
///
/// §36 回到全扫（v0.5.x 中间一度用 `body LIKE` 粗筛）：SQLite 判定 LIKE 时同样要把每篇正文从溢出页装进内存，
/// 粗筛并不省读；而这里的精确判定是大小写敏感的 `find`，LIKE 的 ASCII 不区分大小写只会多取一些判定不了的
/// 正文（标题含英文时）。探针 `perf_probe_scan_matrix`：5,000 篇 138 → 122 ms（开 mmap 后 72 → 62 ms），
/// 结果逐条相同。
pub(crate) fn scan_live_bodies(
    conn: &Connection,
    target_id: &str,
    target_title: &str,
    already_linked: impl Fn(&str) -> bool,
) -> Result<Vec<NoteMention>, StorageError> {
    let title = target_title.trim();
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt =
        conn.prepare("SELECT id, body FROM notes WHERE deleted_at IS NULL AND id != ?1")?;
    let mut rows = stmt.query([target_id])?;
    let bracketed = format!("《{title}》");
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let id = crate::db::borrowed_text(row, 0)?;
        if already_linked(id) {
            continue;
        }
        let body = crate::db::borrowed_text(row, 1)?;
        let (kind, at, hit_len) = if let Some(at) = body.find(&bracketed) {
            (MentionKind::Bracketed, at, bracketed.chars().count())
        } else if let Some(at) = body.find(title) {
            (MentionKind::Title, at, title.chars().count())
        } else {
            continue;
        };
        out.push(NoteMention {
            note_id: id.to_owned(),
            kind,
            excerpt: excerpt_around(body, at, hit_len),
        });
    }
    Ok(out)
}

impl Db {
    /// 「提到了这篇但没链接」的笔记清单（§33）：排除自己、排除已在 `note_links` 里链接到它的。
    /// 结果按目标笔记缓存；任何笔记的标题 / 正文 / 回收站状态变化时缓存整个清空（见 `clear_mentions_cache` 的调用点）。
    pub fn note_mentions(&self, note_id: &str) -> Result<Vec<NoteMention>, StorageError> {
        if let Ok(cache) = self.mentions_cache.try_borrow() {
            if let Some(hit) = cache.get(note_id) {
                return Ok(hit.clone());
            }
        }
        // 只要标题与回收状态：不为拿一个标题把整篇正文读出来
        let target: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT title, deleted_at FROM notes WHERE id = ?1",
                [note_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((title, deleted_at)) = target else {
            return Ok(Vec::new());
        };
        if deleted_at.is_some() {
            return Ok(Vec::new());
        }
        // 已经链接到这篇的来源笔记（外键保证来源仍在 notes 里）
        let linked: std::collections::HashSet<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT from_note_id FROM note_links WHERE to_note_id = ?1")?;
            let rows = stmt.query_map([note_id], |row| row.get::<_, String>(0))?;
            let mut set = std::collections::HashSet::new();
            for row in rows {
                set.insert(row?);
            }
            set
        };
        self.refresh_mmap();
        let mentions = scan_live_bodies(&self.conn, note_id, &title, |id| linked.contains(id))?;
        if let Ok(mut cache) = self.mentions_cache.try_borrow_mut() {
            cache.insert(note_id.to_string(), mentions.clone());
        }
        Ok(mentions)
    }

    /// 清空未链接提及缓存（任何笔记的标题 / 正文 / 回收站状态 / 删除变化之后调用）。
    pub(crate) fn clear_mentions_cache(&self) {
        if let Ok(mut cache) = self.mentions_cache.try_borrow_mut() {
            cache.clear();
        }
    }

    /// 正文保存后的缓存维护（§35）。标题没变时，这篇笔记**自己**的缓存（别的笔记提到它）只取决于
    /// 它的标题和别的笔记的正文，照旧有效；其它缓存目标 `T` 的清单里只可能有这一篇的条目变了——
    /// 原来就有 `note_id` 是它的条目，或新正文里出现了 `T` 的标题（书名号引用也含标题）。这两种情况
    /// 把 `T` 从缓存里拿掉（下次读时重扫），其余目标原样保留。
    /// 以前每次保存都整表清空，紧接着的 `view_note_links` 就是一次全库 LIKE 扫描（2500 篇约 50 ms）。
    pub(crate) fn invalidate_mentions_after_body_change(
        &self,
        note_id: &str,
        new_body: &str,
    ) -> Result<(), StorageError> {
        // 先在短借用里挑出候选，再去查标题，最后另起短借用删除：不跨查询持有缓存借用
        let candidates: Vec<(String, bool)> = {
            let Ok(cache) = self.mentions_cache.try_borrow() else {
                return Ok(());
            };
            cache
                .iter()
                .filter(|(target, _)| target.as_str() != note_id)
                .map(|(target, hits)| (target.clone(), hits.iter().any(|m| m.note_id == note_id)))
                .collect()
        };
        let mut stale: Vec<String> = Vec::new();
        for (target, listed) in candidates {
            if listed {
                stale.push(target);
                continue;
            }
            let title: Option<String> = self
                .conn
                .query_row("SELECT title FROM notes WHERE id = ?1", [&target], |row| {
                    row.get(0)
                })
                .optional()?;
            if let Some(title) = title {
                let title = title.trim();
                if !title.is_empty() && new_body.contains(title) {
                    stale.push(target);
                }
            }
        }
        if stale.is_empty() {
            return Ok(());
        }
        if let Ok(mut cache) = self.mentions_cache.try_borrow_mut() {
            for target in &stale {
                cache.remove(target);
            }
        }
        Ok(())
    }

    /// 测试用：缓存里的目标数（验证「普通保存不整表清空」）。
    #[cfg(test)]
    pub(crate) fn mentions_cache_len(&self) -> usize {
        self.mentions_cache
            .try_borrow()
            .map_or(0, |cache| cache.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, title: &str, body: &str) -> (String, String, String) {
        (id.to_string(), title.to_string(), body.to_string())
    }

    #[test]
    fn finds_bare_title_and_bracketed_preferring_bracketed() {
        let rows = [
            row("a", "别的", "这篇提到 知识地图 所以算"),
            row("b", "别的", "看《知识地图》就行"),
            row("c", "别的", "两者都有 知识地图 与《知识地图》"),
            row("d", "别的", "完全无关"),
        ];
        let mentions = find_mentions_in("t", "知识地图", rows.iter(), |_| false);
        assert_eq!(mentions.len(), 3);
        assert_eq!(mentions[0].note_id, "a");
        assert_eq!(mentions[0].kind, MentionKind::Title);
        assert_eq!(mentions[1].note_id, "b");
        assert_eq!(mentions[1].kind, MentionKind::Bracketed);
        // 同一篇两种都有：取书名号
        assert_eq!(mentions[2].kind, MentionKind::Bracketed);
        // 摘要用【】包住命中（书名号命中时包住整个《…》）、折叠空白
        assert!(
            mentions[0].excerpt.contains("【知识地图】"),
            "{}",
            mentions[0].excerpt
        );
        assert!(
            mentions[1].excerpt.contains("【《知识地图》】"),
            "{}",
            mentions[1].excerpt
        );
    }

    #[test]
    fn excludes_self_and_already_linked_and_empty_title() {
        let rows = [
            row("t", "知识地图", "自己是 知识地图"),
            row("x", "别的", "已链接的 知识地图"),
            row("y", "别的", "没链接的 知识地图"),
        ];
        let mentions = find_mentions_in("t", "知识地图", rows.iter(), |id| id == "x");
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].note_id, "y");
        assert!(find_mentions_in("t", "  ", rows.iter(), |_| false).is_empty());
    }

    #[test]
    fn excerpt_marks_truncation_with_ellipsis() {
        let long = "前".repeat(80) + "知识地图" + &"后".repeat(80);
        let rows = [row("a", "x", &long)];
        let mentions = find_mentions_in("t", "知识地图", rows.iter(), |_| false);
        let e = &mentions[0].excerpt;
        assert!(e.starts_with('…') && e.ends_with('…'), "{e}");
        assert!(e.contains("【知识地图】"));
        assert!(e.chars().count() < 80, "摘要应被截短：{e}");
    }
}
