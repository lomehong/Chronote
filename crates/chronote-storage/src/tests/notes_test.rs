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
