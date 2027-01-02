//! 笔记搜索（技术方案 4.6、AC-16）：标题或正文匹配、LIKE 字面量转义、只读不改 updated_at。

use super::{TestDb, LATER, LATER2, NOW};
use crate::tests::new_task_helper;
use crate::NoteSearchHit;
use chronote_core::note::NoteSummary;

#[test]
fn search_matches_title_and_body_and_returns_snippets() {
    let mut t = TestDb::new();
    let by_title =
        t.db.create_note("Rust 学习笔记", "与关键字无关的正文", NOW)
            .unwrap();
    let by_body =
        t.db.create_note(
            "随手记",
            "今天读到一段关于 rust 所有权的内容，记下来。",
            LATER,
        )
        .unwrap();
    let unrelated = t.db.create_note("买菜", "西红柿、鸡蛋", NOW).unwrap();

    let hits = t.db.search_notes("Rust").unwrap();
    assert_eq!(hits.len(), 2);
    // 更新时间倒序：正文匹配的（LATER）在前
    assert_eq!(hits[0].note.id, by_body.id);
    assert_eq!(hits[1].note.id, by_title.id);
    assert!(
        hits[0].snippet.contains("rust"),
        "正文片段含匹配上下文：{}",
        hits[0].snippet
    );
    assert!(hits.iter().all(|h| h.note.id != unrelated.id));

    // ASCII 大小写不敏感（查询大写 / 小写都行）；首尾空白归一
    assert_eq!(t.db.search_notes("RUST").unwrap().len(), 2);
    assert_eq!(t.db.search_notes("  rust  ").unwrap().len(), 2);

    // 中文精确匹配
    let hits = t.db.search_notes("所有权").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, by_body.id);
    assert!(hits[0].snippet.contains("所有权"));
}

#[test]
fn search_treats_like_wildcards_as_literals() {
    let mut t = TestDb::new();
    let pct = t.db.create_note("进度 100% 完成", "", NOW).unwrap();
    let plain = t.db.create_note("进度 1000 完成", "", NOW).unwrap();
    let under = t.db.create_note("a_b 命名", "", NOW).unwrap();
    let no_under = t.db.create_note("axb 命名", "", NOW).unwrap();
    let slash = t.db.create_note("路径", "C:\\temp\\log", NOW).unwrap();

    let hits = t.db.search_notes("100%").unwrap();
    assert_eq!(
        hits.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(),
        vec![pct.id.as_str()]
    );
    assert!(hits.iter().all(|h| h.note.id != plain.id));

    let hits = t.db.search_notes("a_b").unwrap();
    assert_eq!(
        hits.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(),
        vec![under.id.as_str()]
    );
    assert!(hits.iter().all(|h| h.note.id != no_under.id));

    let hits = t.db.search_notes("%").unwrap();
    assert_eq!(
        hits.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(),
        vec![pct.id.as_str()],
        "% 只匹配字面量 %"
    );

    let hits = t.db.search_notes("\\temp").unwrap();
    assert_eq!(
        hits.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(),
        vec![slash.id.as_str()]
    );
}

#[test]
fn search_is_read_only_and_excludes_trash() {
    // AC-16：标题匹配与正文匹配的笔记都返回；搜索前后 updated_at 不变
    let mut t = TestDb::new();
    let keep = t.db.create_note("关键字在标题", "正文", NOW).unwrap();
    let trashed =
        t.db.create_note("关键字在标题（已删）", "关键字在正文", LATER)
            .unwrap();
    t.db.trash_note(&trashed.id, LATER2).unwrap();

    let before: Vec<_> =
        t.db.list_notes()
            .unwrap()
            .into_iter()
            .map(|n| (n.id, n.updated_at, n.deleted_at))
            .collect();
    let hits = t.db.search_notes("关键字").unwrap();
    assert_eq!(hits.len(), 1, "回收站里的笔记不返回");
    assert_eq!(hits[0].note.id, keep.id);
    assert_eq!(hits[0].note.deleted_at, None);
    let after: Vec<_> =
        t.db.list_notes()
            .unwrap()
            .into_iter()
            .map(|n| (n.id, n.updated_at, n.deleted_at))
            .collect();
    assert_eq!(before, after, "搜索是只读的：不改 updated_at、不改任何行");
    assert_eq!(t.db.get_note(&keep.id).unwrap().unwrap().updated_at, NOW);
}

#[test]
fn search_empty_query_returns_nothing() {
    let mut t = TestDb::new();
    t.db.create_note("标题", "正文", NOW).unwrap();
    assert!(t.db.search_notes("").unwrap().is_empty());
    assert!(t.db.search_notes("   \t ").unwrap().is_empty());
}

#[test]
fn search_snippet_is_bounded_and_marks_truncation() {
    let mut t = TestDb::new();
    let long = format!("{}关键字{}", "前".repeat(200), "后".repeat(200));
    let note = t.db.create_note("长文", &long, NOW).unwrap();
    let hits = t.db.search_notes("关键字").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, note.id);
    assert!(hits[0].snippet.starts_with('…') && hits[0].snippet.ends_with('…'));
    let chars = hits[0].snippet.chars().count();
    assert!(chars <= 74, "片段约 72 字符 + 两个省略号，实际 {chars}");
    assert!(hits[0].snippet.contains("关键字"));

    // 让 new_task_helper 不报未使用
    assert_eq!(new_task_helper("x").title, "x");
}

#[test]
fn limited_search_matches_full_search_total_and_prefix() {
    let mut t = TestDb::new();
    for i in 0..5 {
        t.db.create_note(&format!("关键字标题 {i}"), "关键字正文", NOW)
            .unwrap();
    }
    let full = t.db.search_notes("关键字").unwrap();
    assert_eq!(full.len(), 5);
    for limit in [1usize, 3, 5, 100] {
        let (total, shown) = t.db.search_notes_limited("关键字", limit).unwrap();
        assert_eq!(total, 5, "total 与全量搜索一致");
        assert_eq!(shown.len(), limit.min(5));
        for (limited, full_hit) in shown.iter().zip(full.iter()) {
            assert_eq!(limited.note.id, full_hit.note.id);
            assert_eq!(limited.snippet, full_hit.snippet);
        }
    }
    let (empty_total, empty) = t.db.search_notes_limited("   ", 10).unwrap();
    assert_eq!((empty_total, empty.len()), (0, 0));
}

/// §36：限量搜索改成一遍扫描（id 投影上的窗口计数）之后，结果必须与旧的双扫 SQL 逐条相同——
/// 旧实现留在这里当预言机。查询集覆盖：中文、ASCII 大小写、`%` / `_` / `\` 字面量、首尾空白、未命中、
/// 命中数少于 / 等于 / 多于 limit、同一更新时间下按 id 倒序、回收站排除、标签按名字排序。
#[test]
fn limited_search_matches_legacy_double_scan_sql() {
    fn legacy_limited(t: &TestDb, query: &str, limit: usize) -> (usize, Vec<NoteSearchHit>) {
        let q = chronote_core::search::normalize_query(query);
        if q.is_empty() {
            return (0, Vec::new());
        }
        let pattern = format!("%{}%", crate::links::escape_like(q));
        let limit = limit.max(1);
        let tx = t.db.conn.unchecked_transaction().unwrap();
        let total: i64 = tx
            .query_row(
                r#"SELECT count(*) FROM notes
                 WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')"#,
                rusqlite::params![&pattern],
                |row| row.get(0),
            )
            .unwrap();
        let mut stmt = tx
            .prepare(
                r#"SELECT id, title, created_at, updated_at, body, notebook_id FROM notes
                 WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')
                 ORDER BY updated_at DESC, id DESC LIMIT ?2"#,
            )
            .unwrap();
        let mapped = stmt
            .query_map(rusqlite::params![&pattern, limit as i64], |row| {
                let summary = NoteSummary {
                    id: row.get(0).unwrap(),
                    title: row.get(1).unwrap(),
                    created_at: row.get(2).unwrap(),
                    updated_at: row.get(3).unwrap(),
                    deleted_at: None,
                    notebook_id: row.get::<_, Option<String>>(5).unwrap().unwrap_or_default(),
                    tags: Vec::new(),
                };
                let body: String = row.get(4).unwrap();
                Ok((summary, body))
            })
            .unwrap();
        let mut hits = Vec::new();
        for row in mapped {
            let (note, body) = row.unwrap();
            let snippet = crate::links::make_snippet(&body, q);
            hits.push(NoteSearchHit { note, snippet });
        }
        drop(stmt);
        crate::links::attach_tags_batch(&tx, &mut hits).unwrap();
        tx.commit().unwrap();
        (total.max(0) as usize, hits)
    }

    let mut t = TestDb::new();
    let a =
        t.db.create_note("Rust 学习笔记", "100% 纯 Rust：a_b 与 c\\d", NOW)
            .unwrap();
    let _b =
        t.db.create_note("rust 小抄", "rust rust rust", LATER)
            .unwrap();
    let c =
        t.db.create_note("中文标题", "这里提到 Rust 与 rust。", LATER2)
            .unwrap();
    // 与 c 同一更新时间：并列时按 id 倒序
    let d =
        t.db.create_note("rust rust", "并列更新时间甲", LATER2)
            .unwrap();
    let e = t.db.create_note("回收站里的 rust", "rust", NOW).unwrap();
    t.db.note_tags_set(&a.id, &["主题/Rust".to_string(), "来源".to_string()], NOW)
        .unwrap();
    t.db.trash_note(&e.id, LATER2).unwrap();
    // 并列的顺序确实依赖 id 倒序（而不是碰巧）
    assert_ne!(c.id.cmp(&d.id), std::cmp::Ordering::Equal);

    for q in [
        "Rust",
        "rust",
        "RUST",
        "100%",
        "a_b",
        "c\\d",
        "  rust  ",
        "中文",
        "不存在的词组qxz",
        "并列更新时间",
    ] {
        for limit in [1usize, 2, 3, 10] {
            let legacy = legacy_limited(&t, q, limit);
            let current = t.db.search_notes_limited(q, limit).unwrap();
            assert_eq!(current, legacy, "query={q:?} limit={limit}");
        }
    }
    // 标签跟着命中走（按名字排序：主 U+4E3B 在 来 U+6765 之前）
    let (_, hits) = t.db.search_notes_limited("学习笔记", 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, a.id);
    assert_eq!(
        hits[0].note.tags,
        vec!["主题/Rust".to_string(), "来源".to_string()]
    );
}
