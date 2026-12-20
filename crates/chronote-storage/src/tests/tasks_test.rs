//! 任务 CRUD 与状态流转（存储集成）。

use chrono::NaiveDate;
use chronote_core::task::{NewTask, TaskStatus};

use super::{LATER, LATER2, NOW};
use crate::StorageError;

use super::TestDb;

fn nd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn new_task(title: &str) -> NewTask {
    NewTask {
        title: title.to_string(),
        description: String::new(),
        planned_date: None,
    }
}

#[test]
fn create_task_persists_and_normalizes() {
    let mut t = TestDb::new();
    let input = NewTask {
        title: "  整理读书笔记  ".to_string(),
        description: "  原样\n保留  ".to_string(),
        planned_date: Some(nd(2026, 12, 20)),
    };
    let task = t.db.create_task(&input, NOW).unwrap();
    assert_eq!(task.title, "整理读书笔记");
    assert_eq!(task.description, "  原样\n保留  ");
    assert_eq!(task.status, TaskStatus::Todo);
    assert_eq!(task.planned_date, Some(nd(2026, 12, 20)));
    assert_eq!(task.completed_at, None);
    assert_eq!(task.created_at, NOW);
    assert_eq!(task.updated_at, NOW);
    assert_eq!(t.db.get_task(&task.id).unwrap().as_ref(), Some(&task));

    // id 是 UUID v7（36 字符、带连字符）
    assert_eq!(task.id.len(), 36);
    assert!(task.id.contains('-'));
}

#[test]
fn create_task_validation_error_writes_nothing() {
    let mut t = TestDb::new();
    let err = t.db.create_task(&new_task("   "), NOW).unwrap_err();
    match err {
        StorageError::Validation(e) => {
            assert_eq!(e.field, "title");
            assert_eq!(e.rule, "required");
        }
        other => panic!("应为校验错误，得到 {other:?}"),
    }
    assert_eq!(
        err_code(&t.db.create_task(&new_task(""), NOW).unwrap_err()),
        "validation"
    );
    assert!(t.db.list_tasks().unwrap().is_empty());

    let err =
        t.db.create_task(
            &NewTask {
                title: "ok".to_string(),
                description: "x".repeat(2001),
                planned_date: None,
            },
            NOW,
        )
        .unwrap_err();
    assert!(matches!(err, StorageError::Validation(ref e) if e.field == "description"));
    assert!(t.db.list_tasks().unwrap().is_empty());
}

fn err_code(e: &StorageError) -> &'static str {
    e.code()
}

#[test]
fn update_task_edits_and_respects_updated_at() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task("旧标题"), NOW).unwrap();

    let edited =
        t.db.update_task(&task.id, "  新标题  ", "描述", LATER)
            .unwrap();
    assert_eq!(edited.title, "新标题");
    assert_eq!(edited.description, "描述");
    assert_eq!(edited.updated_at, LATER);
    assert_eq!(edited.created_at, NOW);

    // 再次提交相同内容：不变、updated_at 不变
    let same =
        t.db.update_task(&task.id, "新标题", "描述", LATER2)
            .unwrap();
    assert_eq!(same, edited);

    // 校验失败：数据库里的行不变
    let err =
        t.db.update_task(&task.id, &"x".repeat(201), "不应写入", LATER2)
            .unwrap_err();
    assert!(matches!(err, StorageError::Validation(ref e) if e.field == "title"));
    assert_eq!(t.db.get_task(&task.id).unwrap().unwrap(), edited);
}

#[test]
fn complete_and_reopen_persist_status_invariant() {
    let mut t = TestDb::new();
    let input = NewTask {
        title: "写周报".to_string(),
        description: String::new(),
        planned_date: Some(nd(2026, 12, 20)),
    };
    let task = t.db.create_task(&input, NOW).unwrap();

    let done = t.db.set_task_status(&task.id, true, LATER).unwrap();
    assert_eq!(done.status, TaskStatus::Done);
    assert_eq!(done.completed_at.as_deref(), Some(LATER));
    assert_eq!(done.updated_at, LATER);
    assert_eq!(
        done.planned_date,
        Some(nd(2026, 12, 20)),
        "完成保留计划日期"
    );
    assert_eq!(t.db.get_task(&task.id).unwrap().unwrap(), done);

    // 重复完成：无变化
    let again = t.db.set_task_status(&task.id, true, LATER2).unwrap();
    assert_eq!(again, done);

    let reopened = t.db.set_task_status(&task.id, false, LATER2).unwrap();
    assert_eq!(reopened.status, TaskStatus::Todo);
    assert_eq!(reopened.completed_at, None);
    assert_eq!(
        reopened.planned_date,
        Some(nd(2026, 12, 20)),
        "重新打开日期不变"
    );
    assert_eq!(reopened.updated_at, LATER2);
    assert_eq!(t.db.get_task(&task.id).unwrap().unwrap(), reopened);

    // 重复打开：无变化
    let again =
        t.db.set_task_status(&task.id, false, "2026-12-21T00:00:00.000Z")
            .unwrap();
    assert_eq!(again, reopened);
}

#[test]
fn set_task_date_schedule_and_unschedule_same_id() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task("改期"), NOW).unwrap();
    assert_eq!(task.planned_date, None);

    let scheduled =
        t.db.set_task_date(&task.id, Some(nd(2026, 12, 24)), LATER)
            .unwrap();
    assert_eq!(scheduled.id, task.id);
    assert_eq!(scheduled.planned_date, Some(nd(2026, 12, 24)));
    assert_eq!(scheduled.updated_at, LATER);
    assert_eq!(t.db.list_tasks().unwrap().len(), 1, "改期不复制任务");
    assert_eq!(
        t.db.get_task(&task.id).unwrap().unwrap().planned_date,
        Some(nd(2026, 12, 24))
    );

    // 同一天再设：无变化
    let same =
        t.db.set_task_date(&task.id, Some(nd(2026, 12, 24)), LATER2)
            .unwrap();
    assert_eq!(same, scheduled);

    // 改到另一天：仍是同一 id
    let moved =
        t.db.set_task_date(&task.id, Some(nd(2026, 12, 25)), LATER2)
            .unwrap();
    assert_eq!(moved.id, task.id);
    assert_eq!(moved.planned_date, Some(nd(2026, 12, 25)));
    assert_eq!(t.db.list_tasks().unwrap().len(), 1);

    let cleared =
        t.db.set_task_date(&task.id, None, "2026-12-21T00:00:00.000Z")
            .unwrap();
    assert_eq!(cleared.planned_date, None);
    assert_eq!(cleared.id, task.id);
}

#[test]
fn missing_task_operations_return_not_found() {
    let mut t = TestDb::new();
    assert!(t.db.get_task("nope").unwrap().is_none());
    assert!(matches!(
        t.db.update_task("nope", "a", "", NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.set_task_status("nope", true, NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.set_task_date("nope", None, NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.trash_task("nope", NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.restore_task("nope"),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.purge_task("nope"),
        Err(StorageError::NotFound)
    ));
}

#[test]
fn list_tasks_is_ordered_by_created_then_id() {
    let mut t = TestDb::new();
    let a = t.db.create_task(&new_task("后创建"), LATER).unwrap();
    let b = t.db.create_task(&new_task("先创建"), NOW).unwrap();
    let list = t.db.list_tasks().unwrap();
    assert_eq!(
        list.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        vec![b.id.as_str(), a.id.as_str()]
    );
}
