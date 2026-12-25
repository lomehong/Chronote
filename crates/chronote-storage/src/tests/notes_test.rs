//! 笔记 CRUD、自动保存空转、上限与回收站（存储集成）。

use super::{LATER, LATER2, NOW};
use crate::StorageError;

use super::TestDb;

#[test]
fn create_note_normalizes_title_and_keeps_body_raw() {
    let mut t = TestDb::new();
    let body = "  第一行\n\n- 列表  ";
    let note = t.db.create_note("  会议纪要 ", body, NOW).unwrap();
    assert_eq!(note.title, "会议纪要");
    assert_eq!(note.body, body, "正文原样保存");
    assert_eq!(note.created_at, NOW);
    assert_eq!(note.updated_at, NOW);
    assert_eq!(t.db.get_note(&note.id).unwrap().as_ref(), Some(&note));

    // 空标题合法：展示为“未命名笔记”
    let unnamed = t.db.create_note("   ", "", NOW).unwrap();
    assert_eq!(unnamed.title, "");
    assert_eq!(unnamed.display_title(), "未命名笔记");
}

#[test]
fn create_note_validation_rejects_without_writing() {
    let mut t = TestDb::new();
    let err = t.db.create_note(&"题".repeat(201), "", NOW).unwrap_err();
    assert!(
        matches!(err, StorageError::Validation(ref e) if e.field == "title" && e.rule == "too_long")
    );
    let err =
        t.db.create_note("", &"文".repeat(100_001), NOW)
            .unwrap_err();
    assert!(
        matches!(err, StorageError::Validation(ref e) if e.field == "body" && e.limit == Some(100_000))
    );
    assert!(t.db.list_notes().unwrap().is_empty());
}

#[test]
fn update_note_saves_and_noop_does_not_touch_updated_at() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "正文", NOW).unwrap();

    // 自动保存空转（含仅首尾空白不同）：changed = false，updated_at 不变
    let noop = t.db.update_note(&note.id, " 标题 ", "正文", LATER).unwrap();
    assert!(!noop.changed);
    assert_eq!(noop.note.updated_at, NOW);
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap().updated_at, NOW);

    // 确有变化：标题与正文同时写入，updated_at 更新
    let saved =
        t.db.update_note(&note.id, "  新标题 ", "新正文", LATER)
            .unwrap();
    assert!(saved.changed);
    assert_eq!(saved.note.title, "新标题");
    assert_eq!(saved.note.body, "新正文");
    assert_eq!(saved.note.updated_at, LATER);
    assert_eq!(saved.note.created_at, NOW);
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap(), saved.note);

    // 仅标题变化也算变化
    let title_only =
        t.db.update_note(&note.id, "只改标题", "新正文", LATER2)
            .unwrap();
    assert!(title_only.changed);
    assert_eq!(title_only.note.updated_at, LATER2);
}

#[test]
fn update_note_over_limit_rejected_and_saved_body_not_truncated() {
    // AC-17（存储侧）：超过 100,000 标量被拒，已保存正文不被截断
    let mut t = TestDb::new();
    let note = t.db.create_note("长文", "原来的正文", NOW).unwrap();
    let too_long = "文".repeat(100_001);
    let err =
        t.db.update_note(&note.id, "长文", &too_long, LATER)
            .unwrap_err();
    assert!(matches!(err, StorageError::Validation(ref e) if e.field == "body"));
    let stored = t.db.get_note(&note.id).unwrap().unwrap();
    assert_eq!(stored.body, "原来的正文");
    assert_eq!(stored.updated_at, NOW);

    // 恰好 100,000 标量可以保存
    let exact = "文".repeat(100_000);
    let ok = t.db.update_note(&note.id, "长文", &exact, LATER).unwrap();
    assert!(ok.changed);
    assert_eq!(ok.note.body.chars().count(), 100_000);
}

#[test]
fn missing_or_trashed_note_cannot_be_edited() {
    let mut t = TestDb::new();
    assert!(matches!(
        t.db.update_note("nope", "a", "b", NOW),
        Err(StorageError::NotFound)
    ));
    let note = t.db.create_note("标题", "正文", NOW).unwrap();
    t.db.trash_note(&note.id, LATER).unwrap();
    assert!(matches!(
        t.db.update_note(&note.id, "新", "新", LATER2),
        Err(StorageError::NotFound)
    ));
}

#[test]
fn list_notes_orders_by_updated_desc() {
    let mut t = TestDb::new();
    let a = t.db.create_note("A", "", NOW).unwrap();
    let b = t.db.create_note("B", "", NOW).unwrap();
    let c = t.db.create_note("C", "", NOW).unwrap();
    t.db.update_note(&a.id, "A", "改", LATER).unwrap();
    let list = t.db.list_notes().unwrap();
    assert_eq!(
        list.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec![a.id.as_str(), c.id.as_str(), b.id.as_str()]
    );
}

#[test]
fn trash_restore_note_keeps_updated_at_and_rows() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "正文", NOW).unwrap();

    let trashed = t.db.trash_note(&note.id, LATER).unwrap();
    assert_eq!(trashed.deleted_at.as_deref(), Some(LATER));
    assert_eq!(trashed.updated_at, NOW, "移入回收站不动 updated_at");
    // 重复移入：保留第一次的删除时间
    let again = t.db.trash_note(&note.id, LATER2).unwrap();
    assert_eq!(again.deleted_at.as_deref(), Some(LATER));
    // 行还在，正文还在
    let stored = t.db.get_note(&note.id).unwrap().unwrap();
    assert_eq!(stored.body, "正文");
    assert_eq!(stored.deleted_at.as_deref(), Some(LATER));

    let restored = t.db.restore_note(&note.id).unwrap();
    assert_eq!(restored.deleted_at, None);
    assert_eq!(restored.updated_at, NOW, "恢复不动 updated_at");
    assert!(t.db.restore_note(&note.id).unwrap().deleted_at.is_none());

    assert!(matches!(
        t.db.trash_note("nope", NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.restore_note("nope"),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.purge_note("nope"),
        Err(StorageError::NotFound)
    ));

    t.db.purge_note(&note.id).unwrap();
    assert!(t.db.get_note(&note.id).unwrap().is_none());
}

#[test]
fn list_note_excerpts_returns_flattened_body_preview_per_note() {
    let mut t = TestDb::new();
    let a =
        t.db.create_note("第一篇", "  第一行\n\n  第二行   结尾  ", NOW)
            .unwrap();
    let b = t.db.create_note("空的", "", NOW).unwrap();
    let mut excerpts = t.db.list_note_excerpts().unwrap();
    excerpts.sort();
    assert_eq!(
        excerpts,
        vec![
            (a.id.clone(), "第一行 第二行 结尾".to_string()),
            (b.id.clone(), String::new()),
        ]
    );
}

#[test]
fn note_excerpt_cache_updates_on_save_and_clears_on_restore() {
    let mut t = TestDb::new();
    let a = t.db.create_note("A", "旧正文", NOW).unwrap();
    let b = t.db.create_note("B", "另一篇", NOW).unwrap();

    // 冷读填充缓存；暖读仍返回全部笔记
    let first = t.db.list_note_excerpts().unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(t.db.note_excerpts.borrow().len(), 2);

    // 保存后只更新对应缓存项，列表反映新正文
    t.db.update_note(&a.id, "A", "新正文", LATER).unwrap();
    let after_save = t.db.list_note_excerpts().unwrap();
    let a_excerpt = after_save
        .iter()
        .find(|(id, _)| id == &a.id)
        .map(|(_, excerpt)| excerpt.as_str())
        .unwrap();
    assert_eq!(a_excerpt, "新正文");
    assert_eq!(t.db.note_excerpts.borrow().len(), 2);

    // 备份包含 A/B；备份后再永久删除 B
    let backup = t.tmp.dir().join("cache-backup.json");
    t.db.create_backup(&backup, LATER, "0.2.2").unwrap();
    t.db.trash_note(&b.id, LATER).unwrap();
    t.db.purge_note(&b.id).unwrap();
    let after_purge = t.db.list_note_excerpts().unwrap();
    assert_eq!(after_purge.len(), 1);
    assert_eq!(t.db.note_excerpts.borrow().len(), 1);

    // 完整恢复替换笔记后清空缓存，下一次读取按备份内容重建（B 回来）
    t.db.update_note(&a.id, "A", "恢复前正文", LATER2).unwrap();
    t.db.restore_backup(&backup, None, LATER2, "0.2.2").unwrap();
    assert!(t.db.note_excerpts.borrow().is_empty());
    let restored = t.db.list_note_excerpts().unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(
        restored
            .iter()
            .find(|(id, _)| id == &a.id)
            .map(|(_, excerpt)| excerpt.as_str())
            .unwrap(),
        "新正文"
    );
}

#[test]
fn notes_export_source_lists_live_notes_oldest_first_and_is_read_only() {
    let mut t = TestDb::new();
    let first = t.db.create_note("第一篇", "正文一", NOW).unwrap();
    let second = t.db.create_note("第二篇", "正文二", LATER).unwrap();
    let trashed = t.db.create_note("回收站里的", "不应导出", LATER2).unwrap();
    t.db.trash_note(&trashed.id, LATER2).unwrap();
    // 导出读的是全文，按创建时间排；后来改过的笔记仍按创建时间就位。
    t.db.update_note(&first.id, "第一篇（改）", "正文一改", LATER2)
        .unwrap();

    let source = t.db.notes_export_source().unwrap();
    assert_eq!(
        source.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec![first.id.as_str(), second.id.as_str()],
        "未在回收站的笔记，按创建时间升序"
    );
    assert_eq!(source[0].title, "第一篇（改）");
    assert_eq!(source[0].body, "正文一改");
    assert_eq!(source[0].created_at, NOW);
    assert_eq!(source[1].body, "正文二");
    assert_eq!(source[1].created_at, LATER);

    // 只读：不改任何行（更新时间原样）。
    let stamps = |t: &TestDb| -> Vec<String> {
        t.db.list_notes()
            .unwrap()
            .into_iter()
            .map(|note| note.updated_at)
            .collect()
    };
    let before = stamps(&t);
    t.db.notes_export_source().unwrap();
    assert_eq!(stamps(&t), before);
}

#[test]
fn write_text_atomic_appends_one_newline_and_replaces_an_existing_file() {
    let t = TestDb::new();
    let dir = t.tmp.dir();
    let target = dir.join("笔记.md");
    crate::write_text_atomic(&target, "# 标题\n\n正文", "导出的笔记").unwrap();
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "# 标题\n\n正文\n",
        "末尾恰好一个换行"
    );
    // 目标已存在：整体替换（保存对话框里用户已确认覆盖）。
    crate::write_text_atomic(&target, "新内容", "导出的笔记").unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "新内容\n");
    // 目录里不留临时文件。
    let leftovers: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    // 父目录不存在：如实报错，不是静默成功。
    let missing = dir.join("没有这个目录").join("x.md");
    let error = crate::write_text_atomic(&missing, "x", "导出的笔记").unwrap_err();
    assert!(
        matches!(error, StorageError::Database(ref message) if message.contains("导出的笔记")),
        "{error:?}"
    );
}
