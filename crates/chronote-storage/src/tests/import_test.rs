//! 从印象笔记导入：原时间落库、按标题 + 创建时间去重、整批回滚（存储集成）。

use super::{TestDb, LATER, NOW};
use crate::{NoteImport, StorageError};

fn item(title: &str, created: &str, updated: &str) -> NoteImport {
    NoteImport {
        title: title.to_string(),
        body: format!("正文：{title}"),
        created_at: created.to_string(),
        updated_at: updated.to_string(),
        notebook: "工作".to_string(),
        tags: Vec::new(),
    }
}

#[test]
fn import_notes_keeps_the_original_stamps_and_returns_ids() {
    let mut t = TestDb::new();
    let created = "2018-03-05T09:30:00.000Z";
    let updated = "2020-09-12T08:00:00.000Z";
    let outcome =
        t.db.import_notes(&[
            item("周会记录", created, updated),
            item("旧笔记", created, created),
        ])
        .unwrap();
    assert_eq!(outcome.skipped_duplicates, 0);
    assert_eq!(outcome.ids.len(), 2);

    let note = t.db.get_note(&outcome.ids[0]).unwrap().expect("应当存在");
    assert_eq!(note.title, "周会记录");
    assert_eq!(note.body, "正文：周会记录");
    assert_eq!(note.created_at, created);
    assert_eq!(note.updated_at, updated);
    assert!(note.deleted_at.is_none());

    // 快照里能读到；摘录缓存清过之后列表照常给出摘要
    let workspace = t.db.load_workspace().unwrap();
    assert_eq!(workspace.notes.len(), 2);
    let rows = t.db.list_notes().unwrap();
    assert_eq!(rows.len(), 2);
    // 列表按更新时间倒序：导入的笔记按它们原来的更新时间排
    assert_eq!(rows[0].title, "周会记录");
    assert_eq!(rows[1].title, "旧笔记");
}

#[test]
fn import_notes_skips_duplicates_by_title_and_created_at() {
    let mut t = TestDb::new();
    let created = "2018-03-05T09:30:00.000Z";
    // 之前导入过的一条（还在工作区）与一条导入后又移进回收站的
    let first =
        t.db.import_notes(&[item("周会记录", created, created)])
            .unwrap();
    let trashed =
        t.db.import_notes(&[item(
            "旧草稿",
            "2017-01-01T00:00:00.000Z",
            "2017-01-01T00:00:00.000Z",
        )])
        .unwrap();
    t.db.trash_note(&trashed.ids[0], NOW).unwrap();
    // 同名但创建时间不同的普通笔记不算重复
    let same_title = t.db.create_note("周会记录", "后来自己写的", NOW).unwrap();
    assert_eq!(same_title.created_at, NOW);

    let outcome =
        t.db.import_notes(&[
            item("  周会记录  ", created, created),
            item(
                "旧草稿",
                "2017-01-01T00:00:00.000Z",
                "2017-01-01T00:00:00.000Z",
            ),
            item("新笔记", "2019-06-01T12:00:00.000Z", LATER),
            item("新笔记", "2019-06-01T12:00:00.000Z", LATER),
        ])
        .unwrap();
    assert_eq!(outcome.skipped_duplicates, 3, "已有的两条 + 批内重复的一条");
    assert_eq!(outcome.ids.len(), 1);
    let rows = t.db.list_notes().unwrap();
    assert_eq!(rows.len(), 4, "第一条 + 回收站里的 + 同名的 + 新导入的一条");
    assert_eq!(rows.iter().filter(|row| !row.is_trashed()).count(), 3);
    assert_eq!(first.ids.len(), 1);
}

#[test]
fn preview_import_counts_the_same_duplicates_as_the_real_import() {
    let mut t = TestDb::new();
    t.db.create_note("已经在的", "", NOW).unwrap();
    let items = [
        item("已经在的", NOW, NOW),
        item("批内重复", LATER, LATER),
        item("批内重复", LATER, LATER),
        item(
            "全新的",
            "2016-05-05T05:05:05.000Z",
            "2016-05-05T05:05:05.000Z",
        ),
    ];
    let preview = t.db.preview_import(&items).unwrap();
    assert_eq!(preview.new, 2);
    assert_eq!(preview.duplicates, 2);
    assert_eq!(t.db.list_notes().unwrap().len(), 1, "试运行不写");

    let outcome = t.db.import_notes(&items).unwrap();
    assert_eq!(outcome.ids.len(), preview.new);
    assert_eq!(outcome.skipped_duplicates, preview.duplicates);
}

#[test]
fn import_new_flags_mark_exactly_what_the_real_import_would_write() {
    let mut t = TestDb::new();
    t.db.create_note("已经在的", "", NOW).unwrap();
    let trashed =
        t.db.import_notes(&[item(
            "回收站里的",
            "2017-01-01T00:00:00.000Z",
            "2017-01-01T00:00:00.000Z",
        )])
        .unwrap();
    t.db.trash_note(&trashed.ids[0], NOW).unwrap();
    let items = [
        item("已经在的", NOW, NOW),
        item("批内重复", LATER, LATER),
        item("批内重复", LATER, LATER),
        item(
            "回收站里的",
            "2017-01-01T00:00:00.000Z",
            "2017-01-01T00:00:00.000Z",
        ),
        item(
            "全新的",
            "2016-05-05T05:05:05.000Z",
            "2016-05-05T05:05:05.000Z",
        ),
    ];
    // 已有的、回收站里的、批内重复的都不算新
    assert_eq!(
        t.db.import_new_flags(&items).unwrap(),
        vec![false, true, false, false, true]
    );
    assert_eq!(t.db.list_notes().unwrap().len(), 2, "只查不写");
    // 标记与真正导入的结果一致
    let outcome = t.db.import_notes(&items).unwrap();
    assert_eq!(outcome.ids.len(), 2);
    assert_eq!(outcome.skipped_duplicates, 3);
}

#[test]
fn import_notes_is_all_or_nothing_when_one_note_is_invalid() {
    let mut t = TestDb::new();
    let err =
        t.db.import_notes(&[
            item("合法的", LATER, LATER),
            item(&"题".repeat(201), LATER, LATER),
        ])
        .unwrap_err();
    assert!(matches!(
        err,
        StorageError::Validation(ref e) if e.field == "title" && e.rule == "too_long"
    ));
    assert!(t.db.list_notes().unwrap().is_empty(), "整批回滚");
    let mut too_long = item("正文过长", LATER, LATER);
    too_long.body = "文".repeat(100_001);
    let err = t.db.import_notes(&[too_long]).unwrap_err();
    assert!(matches!(
        err,
        StorageError::Validation(ref e) if e.field == "body" && e.limit == Some(100_000)
    ));
    assert!(t.db.list_notes().unwrap().is_empty());
}
