//! 笔记历史版本（存储集成）：保存时自动留旧版、空转与空白初始内容不记、恢复旧版可撤销、
//! 上限淘汰、级联删除、回收站语义与 schema v1→v2 自动迁移。

use chronote_core::limits::NOTE_REVISIONS_MAX;
use rusqlite::Connection;

use crate::{Db, StorageError};

use super::{TestDb, LATER, LATER2, NOW};

#[test]
fn update_records_previous_version_and_skips_noop_and_blank() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "正文", NOW).unwrap();
    assert!(t.db.list_note_revisions(&note.id).unwrap().is_empty());

    // 内容未变（自动保存空转）：不产生历史版本
    let noop = t.db.update_note(&note.id, " 标题 ", "正文", LATER).unwrap();
    assert!(!noop.changed);
    assert!(t.db.list_note_revisions(&note.id).unwrap().is_empty());

    // 确有变化：保存前的那一版记入历史，时间取那一版当时写入的时间
    let saved = t.db.update_note(&note.id, "标题", "正文二", LATER).unwrap();
    assert!(saved.changed);
    let list = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "标题");
    assert_eq!(list[0].created_at, NOW);
    assert_eq!(list[0].excerpt, "正文");
    assert_eq!(list[0].chars, 2);

    let full = t.db.get_note_revision(&note.id, &list[0].id).unwrap();
    assert_eq!(full.note_id, note.id);
    assert_eq!(full.body, "正文");
    assert_eq!(full.title, "标题");
    assert_eq!(full.created_at, NOW);

    // 再改一次：历史按时间倒序，最新在前
    let saved2 =
        t.db.update_note(&note.id, "标题二", "正文三", LATER2)
            .unwrap();
    assert!(saved2.changed);
    let list = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].created_at, LATER);
    assert_eq!(list[0].title, "标题");
    assert_eq!(list[1].created_at, NOW);

    // 新建的空笔记：空白初始内容不记历史；第一次写入内容后再改才产生第一条历史
    let blank = t.db.create_note("", "", NOW).unwrap();
    t.db.update_note(&blank.id, "初稿", "第一版", LATER)
        .unwrap();
    assert!(t.db.list_note_revisions(&blank.id).unwrap().is_empty());
    t.db.update_note(&blank.id, "二稿", "第二版", LATER2)
        .unwrap();
    let blank_revs = t.db.list_note_revisions(&blank.id).unwrap();
    assert_eq!(blank_revs.len(), 1);
    assert_eq!(blank_revs[0].title, "初稿");
    assert_eq!(blank_revs[0].created_at, LATER);
}

#[test]
fn restore_revision_is_reversible_and_can_be_repeated_idempotently() {
    let mut t = TestDb::new();
    let note = t.db.create_note("第一版", "旧的正文", NOW).unwrap();
    t.db.update_note(&note.id, "第二版", "新的正文", LATER)
        .unwrap();
    let first_revision = t.db.list_note_revisions(&note.id).unwrap()[0].id.clone();

    // 恢复到第一版：笔记内容变回第一版，updated_at 记恢复时间；恢复前的第二版进入历史
    let restored =
        t.db.restore_note_revision(&note.id, &first_revision, LATER2)
            .unwrap();
    assert!(restored.changed);
    assert_eq!(restored.note.title, "第一版");
    assert_eq!(restored.note.body, "旧的正文");
    assert_eq!(restored.note.updated_at, LATER2);
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap(), restored.note);

    let list = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(list.len(), 2, "恢复前的当前内容被保存为历史版本");
    assert_eq!(list[0].created_at, LATER);
    assert_eq!(list[0].title, "第二版");
    assert_eq!(list[0].excerpt, "新的正文");
    assert_eq!(list[1].id, first_revision);
    assert_eq!(list[1].title, "第一版");

    // 再恢复同一版（当前内容已经相同）：changed = false，不新增历史、不动 updated_at
    let again =
        t.db.restore_note_revision(&note.id, &first_revision, "2026-12-20T05:00:00.000Z")
            .unwrap();
    assert!(!again.changed);
    assert_eq!(again.note.updated_at, LATER2);
    assert_eq!(t.db.list_note_revisions(&note.id).unwrap().len(), 2);

    // 恢复那个「第二版」历史版本：又回到第二版（仍可再恢复回来）
    let second_revision = list[0].id.clone();
    let back =
        t.db.restore_note_revision(&note.id, &second_revision, "2026-12-20T06:00:00.000Z")
            .unwrap();
    assert!(back.changed);
    assert_eq!(back.note.title, "第二版");
    assert_eq!(back.note.body, "新的正文");
}

#[test]
fn revisions_are_scoped_to_note_and_missing_or_trashed_returns_not_found() {
    let mut t = TestDb::new();
    let a = t.db.create_note("A", "内容", NOW).unwrap();
    let b = t.db.create_note("B", "内容", NOW).unwrap();
    t.db.update_note(&a.id, "A2", "内容2", LATER).unwrap();
    let rev_a = t.db.list_note_revisions(&a.id).unwrap()[0].id.clone();

    // 别的笔记的版本 ID 不匹配
    assert!(matches!(
        t.db.get_note_revision(&b.id, &rev_a),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.restore_note_revision(&b.id, &rev_a, LATER2),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.get_note_revision(&a.id, "no-such-revision"),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.list_note_revisions("no-such-note"),
        Err(StorageError::NotFound)
    ));

    // 回收站里的笔记：历史仍保留在库里，但不允许通过历史接口读取 / 恢复；恢复笔记后历史仍在
    t.db.trash_note(&a.id, LATER2).unwrap();
    assert!(matches!(
        t.db.list_note_revisions(&a.id),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.get_note_revision(&a.id, &rev_a),
        Err(StorageError::NotFound)
    ));
    t.db.restore_note(&a.id).unwrap();
    assert_eq!(t.db.list_note_revisions(&a.id).unwrap().len(), 1);

    // 永久删除笔记：历史版本随外键级联删除
    t.db.trash_note(&a.id, LATER2).unwrap();
    t.db.purge_note(&a.id).unwrap();
    let count: i64 =
        t.db.conn
            .query_row(
                "SELECT count(*) FROM note_revisions WHERE note_id = ?1",
                [a.id.as_str()],
                |row| row.get(0),
            )
            .unwrap();
    assert_eq!(count, 0, "永久删除笔记后历史版本被级联清理");
}

#[test]
fn revisions_are_pruned_to_the_latest_limit() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "v0", NOW).unwrap();
    let total_updates = NOTE_REVISIONS_MAX + 5;
    for i in 1..=total_updates {
        let body = format!("v{i}");
        let stamp = format!("2026-12-20T03:{:02}:{:02}.000Z", i / 60, i % 60);
        t.db.update_note(&note.id, "标题", &body, &stamp).unwrap();
    }
    let list = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(list.len(), NOTE_REVISIONS_MAX, "只保留最近的上限条数");
    // 最新一条历史是倒数第二次保存的内容；最旧的 v0 已被淘汰
    assert_eq!(list[0].excerpt, format!("v{}", total_updates - 1));
    assert!(list.iter().all(|r| r.excerpt != "v0"));
    assert_eq!(
        list.last().unwrap().excerpt,
        format!("v{}", total_updates - NOTE_REVISIONS_MAX)
    );
}

#[test]
fn schema_v1_database_migrates_to_v2_without_losing_notes() {
    let tmp = super::TempDir::new();
    let path = tmp.db_path();
    {
        // 构造一份旧的版本 1 数据库（没有 note_revisions 表）
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            r#"
CREATE TABLE tasks (
  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL CHECK (status IN ('todo', 'done')), planned_date TEXT,
  completed_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT,
  CHECK ((status = 'done') = (completed_at IS NOT NULL)),
  CHECK (planned_date IS NULL OR length(planned_date) = 10)
);
CREATE TABLE notes (
  id TEXT PRIMARY KEY, title TEXT NOT NULL DEFAULT '', body TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT
);
CREATE TABLE task_note_links (
  task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (task_id, note_id)
);
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
INSERT INTO meta (key, value) VALUES ('schema_version', '1');
INSERT INTO notes (id, title, body, created_at, updated_at, deleted_at)
  VALUES ('old-note', '旧笔记', '版本 1 里的正文', '2026-12-20T02:00:00.000Z', '2026-12-20T02:00:00.000Z', NULL);
"#,
        )
        .unwrap();
    }

    let mut db = Db::open(&path).expect("旧库打开并自动升级");
    assert_eq!(db.schema_version().unwrap().as_deref(), Some("2"));
    let old = db.get_note("old-note").unwrap().expect("旧笔记仍在");
    assert_eq!(old.title, "旧笔记");
    assert_eq!(old.body, "版本 1 里的正文");

    // 升级后的库支持历史版本
    db.update_note("old-note", "新标题", "新正文", LATER)
        .unwrap();
    let revs = db.list_note_revisions("old-note").unwrap();
    assert_eq!(revs.len(), 1);
    let full = db.get_note_revision("old-note", &revs[0].id).unwrap();
    assert_eq!(full.body, "版本 1 里的正文");
    let restored = db
        .restore_note_revision("old-note", &revs[0].id, LATER2)
        .unwrap();
    assert!(restored.changed);
    assert_eq!(restored.note.title, "旧笔记");
    assert_eq!(restored.note.body, "版本 1 里的正文");
    drop(db);

    // 不支持的更高版本：拒绝打开且不改写
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE meta SET value = '3' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    }
    let err = match Db::open(&path) {
        Ok(_) => panic!("未知版本应拒绝打开"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("不支持的数据库版本：3"), "{err}");
}

#[test]
fn revision_summary_cache_warms_and_invalidates() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "v0", NOW).unwrap();
    t.db.update_note(&note.id, "标题", "v1", LATER).unwrap();
    t.db.update_note(&note.id, "标题", "v2", LATER2).unwrap();
    let cold = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(cold.len(), 2);
    assert_eq!(t.db.revision_summaries.borrow().len(), 2);
    let warm = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(cold, warm);
    assert_eq!(t.db.revision_summaries.borrow().len(), 2);

    // 历史恢复会新增一条摘要
    let first = cold[0].id.clone();
    t.db.restore_note_revision(&note.id, &first, "2026-12-21T00:00:00.000Z")
        .unwrap();
    let after_restore = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(after_restore.len(), 3);
    assert_eq!(t.db.revision_summaries.borrow().len(), 3);

    // 永久删除笔记后清掉该笔记的摘要
    t.db.trash_note(&note.id, "2026-12-21T01:00:00.000Z")
        .unwrap();
    t.db.purge_note(&note.id).unwrap();
    assert!(t.db.revision_summaries.borrow().is_empty());
}
