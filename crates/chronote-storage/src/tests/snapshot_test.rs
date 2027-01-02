//! 建表 / PRAGMA / 快照装载（存储集成）。

use super::{TempDir, TestDb, LATER, NOW};
use crate::tests::new_task_helper;
use crate::{Db, StorageError, SCHEMA_VERSION};

fn pragma_text(db: &Db, name: &str) -> String {
    db.conn
        .query_row(&format!("PRAGMA {name}"), [], |row| {
            let v: rusqlite::types::Value = row.get(0)?;
            Ok(match v {
                rusqlite::types::Value::Text(s) => s,
                rusqlite::types::Value::Integer(i) => i.to_string(),
                other => format!("{other:?}"),
            })
        })
        .unwrap()
}

#[test]
fn file_db_uses_wal_full_sync_foreign_keys_and_exclusive_locking() {
    let t = TestDb::new();
    assert_eq!(
        pragma_text(&t.db, "journal_mode").to_ascii_lowercase(),
        "wal"
    );
    assert_eq!(pragma_text(&t.db, "foreign_keys"), "1");
    assert_eq!(pragma_text(&t.db, "synchronous"), "2", "synchronous = FULL");
    assert_eq!(
        pragma_text(&t.db, "locking_mode").to_ascii_lowercase(),
        "exclusive"
    );
    // §36：读走内存映射，上限是 SQLite 的编译期上限；落盘仍是 FULL，两者互不影响
    assert_eq!(
        pragma_text(&t.db, "mmap_size"),
        crate::db::MMAP_BYTES.to_string()
    );
    assert_eq!(pragma_text(&t.db, "synchronous"), "2");
    assert_eq!(
        t.db.schema_version().unwrap().as_deref(),
        Some(SCHEMA_VERSION)
    );
    assert_eq!(t.db.path(), Some(t.path().as_path()));
}

#[test]
fn empty_db_loads_only_the_default_notebook() {
    let t = TestDb::new();
    let ws = t.db.load_workspace().unwrap();
    assert!(ws.tasks.is_empty());
    assert!(ws.notes.is_empty());
    assert!(ws.links.is_empty());
    assert!(ws.tags.is_empty());
    // 空库也有一个默认笔记本「笔记」，计数为 0
    assert_eq!(ws.notebooks.len(), 1);
    assert_eq!(ws.notebooks[0].name, "笔记");
    assert_eq!(ws.notebooks[0].notes, 0);
}

#[test]
fn snapshot_includes_tasks_notes_summaries_and_links() {
    let mut t = TestDb::new();
    let task_a = t.db.create_task(&new_task_helper("任务 A"), NOW).unwrap();
    let task_b = t.db.create_task(&new_task_helper("任务 B"), LATER).unwrap();
    let note =
        t.db.create_note("笔记", "很长的正文不该进快照", NOW)
            .unwrap();
    let link = t.db.link(&task_a.id, &note.id, LATER).unwrap();
    assert_eq!(link, crate::LinkOutcome::Linked);
    // 回收站对象仍在快照里（带 deleted_at）
    t.db.trash_task(&task_b.id, LATER).unwrap();

    let ws = t.db.load_workspace().unwrap();
    assert_eq!(ws.tasks.len(), 2);
    assert_eq!(ws.tasks[0].id, task_a.id);
    assert_eq!(ws.tasks[1].id, task_b.id);
    assert_eq!(ws.tasks[1].deleted_at.as_deref(), Some(LATER));
    assert_eq!(ws.notes.len(), 1);
    assert_eq!(ws.notes[0].id, note.id);
    assert_eq!(ws.notes[0].title, "笔记");
    // 序列化后的摘要里没有正文（快照不含 body）
    let json = serde_json::to_string(&ws.notes[0]).unwrap();
    assert!(!json.contains("body"), "笔记摘要不应带正文：{json}");
    assert!(!json.contains("很长的正文"));
    assert_eq!(ws.links.len(), 1);
    assert_eq!(ws.links[0].task_id, task_a.id);
    assert_eq!(ws.links[0].note_id, note.id);
}

#[test]
fn failed_write_leaves_snapshot_unchanged() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task_helper("任务"), NOW).unwrap();
    let before = t.db.load_workspace().unwrap();

    // 校验失败
    assert!(t.db.create_task(&new_task_helper("  "), LATER).is_err());
    assert!(t.db.update_task(&task.id, "", "", LATER).is_err());
    assert!(t.db.create_note("", &"x".repeat(100_001), LATER).is_err());
    // 不存在
    assert!(matches!(
        t.db.purge_task("missing"),
        Err(StorageError::NotFound)
    ));
    assert_eq!(t.db.load_workspace().unwrap(), before, "失败的写不改变快照");

    // 成功的写之后快照反映最后一次提交
    t.db.set_task_status(&task.id, true, LATER).unwrap();
    let after = t.db.load_workspace().unwrap();
    assert_eq!(after.tasks[0].status, chronote_core::task::TaskStatus::Done);
    assert_eq!(after.tasks[0].completed_at.as_deref(), Some(LATER));
}

#[test]
fn reopening_existing_db_keeps_data_and_refuses_unknown_version() {
    let tmp = TempDir::new();
    let path = tmp.db_path();
    {
        let mut db = Db::open(&path).unwrap();
        db.create_task(&new_task_helper("持久化任务"), NOW).unwrap();
        db.create_note("持久化笔记", "正文", NOW).unwrap();
        db.meta_set("last_backup_at", "2026-12-20T05:00:00.000Z")
            .unwrap();
        assert_eq!(
            db.meta_get("last_backup_at").unwrap().as_deref(),
            Some("2026-12-20T05:00:00.000Z")
        );
        assert_eq!(db.meta_get("no_such_key").unwrap(), None);
    }
    // 重新打开：数据还在，版本不变、没有被重置
    {
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap().as_deref(), Some("4"));
        assert_eq!(db.list_tasks().unwrap().len(), 1);
        assert_eq!(db.list_notes().unwrap().len(), 1);
        assert_eq!(
            db.meta_get("last_backup_at").unwrap().as_deref(),
            Some("2026-12-20T05:00:00.000Z")
        );
    }
    // 未知版本：拒绝打开，且不改写数据
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    }
    let err = Db::open(&path).err().expect("未知版本应被拒绝");
    assert!(
        matches!(err, StorageError::Database(ref m) if m.contains("不支持的数据库版本")),
        "{err:?}"
    );
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, "99", "拒绝打开时不能改写版本");
        let count: i64 = conn
            .query_row("SELECT count(*) FROM tasks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "拒绝打开时不能动数据");
    }
}

#[test]
fn schema_checks_enforce_done_iff_completed_at() {
    let t = TestDb::new();
    // 绕过领域层直接写违反不变量的行：数据库 CHECK 必须拒绝（2.4-1）
    let bad_done = t.db.conn.execute(
        "INSERT INTO tasks (id, title, status, completed_at, created_at, updated_at) VALUES ('x', 't', 'done', NULL, 'a', 'a')",
        [],
    );
    assert!(bad_done.is_err(), "done 但无 completed_at 应被 CHECK 拒绝");
    let bad_todo = t.db.conn.execute(
        "INSERT INTO tasks (id, title, status, completed_at, created_at, updated_at) VALUES ('y', 't', 'todo', '2026-12-20T00:00:00.000Z', 'a', 'a')",
        [],
    );
    assert!(bad_todo.is_err(), "todo 却有 completed_at 应被 CHECK 拒绝");
    let bad_date = t.db.conn.execute(
        "INSERT INTO tasks (id, title, status, planned_date, created_at, updated_at) VALUES ('z', 't', 'todo', '2026-12-2', 'a', 'a')",
        [],
    );
    assert!(bad_date.is_err(), "计划日期长度不是 10 应被 CHECK 拒绝");
    // 外键：关联的两端必须存在（2.4-3）
    let orphan = t.db.conn.execute(
        "INSERT INTO task_note_links (task_id, note_id, created_at) VALUES ('no-task', 'no-note', 'a')",
        [],
    );
    assert!(orphan.is_err(), "悬空关联应被外键拒绝");
}

#[test]
fn in_memory_db_works_without_wal() {
    let mut db = Db::open_in_memory().unwrap();
    let task = db.create_task(&new_task_helper("内存任务"), NOW).unwrap();
    assert_eq!(db.get_task(&task.id).unwrap().unwrap().title, "内存任务");
    assert_eq!(db.load_workspace().unwrap().tasks.len(), 1);
    // 重复主键关联去重（5.3-4）
    let note = db.create_note("笔记", "", NOW).unwrap();
    assert_eq!(
        db.link(&task.id, &note.id, NOW).unwrap(),
        crate::LinkOutcome::Linked
    );
    assert_eq!(
        db.link(&task.id, &note.id, LATER).unwrap(),
        crate::LinkOutcome::AlreadyLinked
    );
    let dup = db.conn.execute(
        "INSERT INTO task_note_links (task_id, note_id, created_at) VALUES (?1, ?2, 'x')",
        rusqlite::params![task.id, note.id],
    );
    assert!(dup.is_err(), "同一对关系只能有一条（主键）");
}
