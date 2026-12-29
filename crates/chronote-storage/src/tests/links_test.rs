//! 关联、解除、两个方向的“新建并关联”与事务原子性（存储集成，AC-18～22）。

use chronote_core::task::TaskStatus;

use super::{TestDb, LATER, NOW};
use crate::links::fault::{arm, disarm, FaultPoint};
use crate::{LinkOutcome, StorageError};

#[test]
fn link_is_idempotent_and_unlink_removes_only_relation() {
    let mut t = TestDb::new();
    let task =
        t.db.create_task(&crate::tests::new_task_helper("任务"), NOW)
            .unwrap();
    let note = t.db.create_note("笔记", "正文", NOW).unwrap();

    assert_eq!(
        t.db.link(&task.id, &note.id, LATER).unwrap(),
        LinkOutcome::Linked
    );
    // 重复关联：返回“已关联”，不报错，仍只有一条，created_at 保持第一次的
    assert_eq!(
        t.db.link(&task.id, &note.id, "2026-12-21T00:00:00.000Z")
            .unwrap(),
        LinkOutcome::AlreadyLinked
    );
    let links = t.db.list_links().unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].created_at, LATER);

    // 新增关联不更新对象时间（2.5）
    assert_eq!(t.db.get_task(&task.id).unwrap().unwrap().updated_at, NOW);
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap().updated_at, NOW);

    // 解除：只删关系行，两个对象都在
    assert!(t.db.unlink(&task.id, &note.id).unwrap());
    assert!(t.db.list_links().unwrap().is_empty());
    assert!(t.db.get_task(&task.id).unwrap().is_some());
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap().body, "正文");
    assert!(
        !t.db.unlink(&task.id, &note.id).unwrap(),
        "再解除一次返回 false"
    );
}

#[test]
fn link_requires_live_objects_on_both_ends() {
    let mut t = TestDb::new();
    let task =
        t.db.create_task(&crate::tests::new_task_helper("任务"), NOW)
            .unwrap();
    let note = t.db.create_note("笔记", "", NOW).unwrap();
    assert!(matches!(
        t.db.link("missing", &note.id, NOW),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        t.db.link(&task.id, "missing", NOW),
        Err(StorageError::NotFound)
    ));

    // 回收站里的对象不能新建关联
    t.db.trash_note(&note.id, LATER).unwrap();
    assert!(matches!(
        t.db.link(&task.id, &note.id, LATER),
        Err(StorageError::NotFound)
    ));
    assert!(t.db.list_links().unwrap().is_empty());
}

#[test]
fn create_note_linked_is_one_transaction() {
    // AC-18：从任务新建笔记：笔记与关联一起出现，关联两端可见；任务内容与更新时间不变
    let mut t = TestDb::new();
    let task =
        t.db.create_task(&crate::tests::new_task_helper("来源任务"), NOW)
            .unwrap();
    let created =
        t.db.create_note_linked(&task.id, "  新笔记 ", "# 正文", LATER, None)
            .unwrap();
    assert_eq!(created.note.title, "新笔记");
    assert_eq!(created.note.body, "# 正文");
    assert_eq!(created.link.task_id, task.id);
    assert_eq!(created.link.note_id, created.note.id);
    assert_eq!(created.link.created_at, LATER);

    let links = t.db.list_links().unwrap();
    assert_eq!(links, vec![created.link.clone()]);
    assert_eq!(
        t.db.get_note(&created.note.id).unwrap().unwrap(),
        created.note
    );
    assert_eq!(
        t.db.get_task(&task.id).unwrap().unwrap().updated_at,
        NOW,
        "新增关联不更新任务"
    );

    // 校验失败：什么都不写（笔记标题允许为空，但最多 200 个标量）
    let before_notes = t.db.list_notes().unwrap().len();
    let before_links = t.db.list_links().unwrap().len();
    let err =
        t.db.create_note_linked(&task.id, &"题".repeat(201), "正文", LATER, None)
            .unwrap_err();
    assert!(matches!(err, StorageError::Validation(_)));
    assert!(matches!(
        t.db.create_note_linked("missing-task", "标题", "正文", LATER, None),
        Err(StorageError::NotFound)
    ));
    assert_eq!(t.db.list_notes().unwrap().len(), before_notes);
    assert_eq!(t.db.list_links().unwrap().len(), before_links);

    // 回收站里的任务不能作为来源
    t.db.trash_task(&task.id, LATER).unwrap();
    assert!(matches!(
        t.db.create_note_linked(&task.id, "标题", "正文", LATER, None),
        Err(StorageError::NotFound)
    ));
    assert_eq!(t.db.list_notes().unwrap().len(), before_notes);
}

#[test]
fn create_note_linked_rolls_back_when_link_insert_fails() {
    // AC-22（故障注入）：笔记行已插入、关联行尚未插入时失败 → 整体回滚，无新笔记、无单向关联
    let mut t = TestDb::new();
    let task =
        t.db.create_task(&crate::tests::new_task_helper("来源任务"), NOW)
            .unwrap();
    arm(FaultPoint::AfterNoteInsert);
    let err =
        t.db.create_note_linked(&task.id, "会回滚的笔记", "正文", LATER, None)
            .unwrap_err();
    assert!(matches!(err, StorageError::Database(_)), "得到 {err:?}");
    assert!(t.db.list_notes().unwrap().is_empty(), "笔记不应留下");
    assert!(t.db.list_links().unwrap().is_empty(), "关联不应留下");
    disarm();

    // 连接仍可用，随后正常创建成功
    let created =
        t.db.create_note_linked(&task.id, "正常笔记", "正文", LATER, None)
            .unwrap();
    assert_eq!(t.db.list_notes().unwrap().len(), 1);
    assert_eq!(t.db.list_links().unwrap(), vec![created.link]);
}

#[test]
fn create_task_linked_gives_dataless_task_and_keeps_note_body() {
    // AC-19 + AC-23：从笔记新建任务：无日期、双向可见，原正文不变
    let mut t = TestDb::new();
    let note =
        t.db.create_note("来源笔记", "原正文 **不变**", NOW)
            .unwrap();
    // 先把笔记关联到一个已完成任务，随后保存笔记：任务状态与关系不变（AC-23）
    let done_task =
        t.db.create_task(&crate::tests::new_task_helper("已完成任务"), NOW)
            .unwrap();
    t.db.set_task_status(&done_task.id, true, LATER).unwrap();
    t.db.link(&done_task.id, &note.id, LATER).unwrap();
    let saved =
        t.db.update_note(&note.id, "来源笔记", "原正文 **不变**，补一句", LATER)
            .unwrap();
    assert!(saved.changed);
    assert_eq!(
        t.db.get_task(&done_task.id).unwrap().unwrap().status,
        TaskStatus::Done
    );
    assert_eq!(t.db.list_links().unwrap().len(), 1);

    let created =
        t.db.create_task_linked(&note.id, "  从笔记来的任务 ", None, LATER)
            .unwrap();
    assert_eq!(created.task.title, "从笔记来的任务");
    assert_eq!(created.task.status, TaskStatus::Todo);
    assert_eq!(created.task.planned_date, None, "从笔记新建的任务无日期");
    assert_eq!(created.task.completed_at, None);
    assert_eq!(created.task.created_at, LATER);
    assert_eq!(created.link.task_id, created.task.id);
    assert_eq!(created.link.note_id, note.id);

    // 自定义链接让两端都可见：任务侧 1 篇笔记；笔记侧 2 个任务
    let ws = t.db.load_workspace().unwrap();
    let task_ref = ws.task(&created.task.id).unwrap();
    assert_eq!(
        chronote_core::link::visible_notes_for_task(&ws.links, &ws.notes, task_ref).len(),
        1
    );
    let note_ref = ws.note(&note.id).unwrap();
    assert_eq!(
        chronote_core::link::visible_tasks_for_note(&ws.links, &ws.tasks, note_ref).len(),
        2
    );
    // 原正文未被关联操作改动（只有刚才那次显式保存的修改）
    assert_eq!(
        t.db.get_note(&note.id).unwrap().unwrap().body,
        "原正文 **不变**，补一句"
    );

    // 校验与不存在
    assert!(matches!(
        t.db.create_task_linked(&note.id, "  ", None, LATER),
        Err(StorageError::Validation(_))
    ));
    assert!(matches!(
        t.db.create_task_linked("missing-note", "标题", None, LATER),
        Err(StorageError::NotFound)
    ));
    assert_eq!(t.db.list_tasks().unwrap().len(), 2);
}

#[test]
fn create_task_linked_rolls_back_when_link_insert_fails() {
    let mut t = TestDb::new();
    let note = t.db.create_note("来源笔记", "正文", NOW).unwrap();
    arm(FaultPoint::AfterTaskInsert);
    let err =
        t.db.create_task_linked(&note.id, "会回滚的任务", None, LATER)
            .unwrap_err();
    assert!(matches!(err, StorageError::Database(_)), "得到 {err:?}");
    assert!(t.db.list_tasks().unwrap().is_empty(), "任务不应留下");
    assert!(t.db.list_links().unwrap().is_empty(), "关联不应留下");
    disarm();

    let created =
        t.db.create_task_linked(&note.id, "正常任务", None, LATER)
            .unwrap();
    assert_eq!(t.db.list_tasks().unwrap().len(), 1);
    assert_eq!(t.db.list_links().unwrap(), vec![created.link]);
}

#[test]
fn create_task_linked_accepts_optional_planned_date() {
    // 7.3：新建关联任务可选择计划日期；不选时保持无日期
    let mut t = TestDb::new();
    let note = t.db.create_note("来源笔记", "正文", NOW).unwrap();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    let created =
        t.db.create_task_linked(&note.id, "带日期的任务", Some(date), LATER)
            .unwrap();
    assert_eq!(created.task.planned_date, Some(date));
    assert_eq!(created.task.status, TaskStatus::Todo);
    assert_eq!(t.db.list_links().unwrap(), vec![created.link]);

    let plain =
        t.db.create_task_linked(&note.id, "不带日期的任务", None, LATER)
            .unwrap();
    assert_eq!(plain.task.planned_date, None);
    assert_eq!(t.db.list_links().unwrap().len(), 2);
    assert_eq!(t.db.list_tasks().unwrap().len(), 2);
}
