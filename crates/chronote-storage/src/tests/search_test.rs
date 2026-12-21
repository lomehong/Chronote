//! 笔记搜索（技术方案 4.6、AC-16）：标题或正文匹配、LIKE 字面量转义、只读不改 updated_at。

use super::{TestDb, LATER, LATER2, NOW};
use crate::tests::new_task_helper;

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
