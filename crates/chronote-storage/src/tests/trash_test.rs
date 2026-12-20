//! 回收站与级联（存储集成，AC-28～30）：移入不删关系；永久删除只删所选对象及其关系。

use chronote_core::link::{hidden_notes_for_task, visible_notes_for_task};

use super::{TestDb, LATER, LATER2, NOW};
use crate::tests::new_task_helper;

#[test]
fn trash_keeps_links_and_hides_until_both_restored() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task_helper("任务"), NOW).unwrap();
    let note = t.db.create_note("笔记", "正文", NOW).unwrap();
    t.db.link(&task.id, &note.id, NOW).unwrap();

    // 笔记进回收站：关系行还在，任务侧看不到该笔记，但计入“在回收站”提示（AC-28）
    t.db.trash_note(&note.id, LATER).unwrap();
    assert_eq!(t.db.list_links().unwrap().len(), 1, "关系保留");
    let ws = t.db.load_workspace().unwrap();
    let task_ref = ws.task(&task.id).unwrap();
    assert!(visible_notes_for_task(&ws.links, &ws.notes, task_ref).is_empty());
    assert_eq!(hidden_notes_for_task(&ws.links, &ws.notes, task_ref), 1);

    // 单方恢复（笔记恢复、任务仍可见）→ 重新显示（AC-29：两端都不在回收站）
    t.db.restore_note(&note.id).unwrap();
    let ws = t.db.load_workspace().unwrap();
    let task_ref = ws.task(&task.id).unwrap();
    assert_eq!(
        visible_notes_for_task(&ws.links, &ws.notes, task_ref).len(),
        1
    );

    // 任务进回收站、笔记仍在 → 任务侧没有可见关联；笔记侧看到“在回收站的任务”
    t.db.trash_task(&task.id, LATER).unwrap();
    let ws = t.db.load_workspace().unwrap();
    let note_ref = ws.note(&note.id).unwrap();
    assert!(chronote_core::link::visible_tasks_for_note(&ws.links, &ws.tasks, note_ref).is_empty());
    assert_eq!(
        chronote_core::link::hidden_tasks_for_note(&ws.links, &ws.tasks, note_ref),
        1
    );
    // 任务恢复：重新显示
    t.db.restore_task(&task.id).unwrap();
    let ws = t.db.load_workspace().unwrap();
    let note_ref = ws.note(&note.id).unwrap();
    assert_eq!(
        chronote_core::link::visible_tasks_for_note(&ws.links, &ws.tasks, note_ref).len(),
        1
    );
    assert_eq!(t.db.list_links().unwrap().len(), 1, "全程没有删关系");
}

#[test]
fn trash_and_restore_do_not_touch_updated_at() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task_helper("任务"), NOW).unwrap();
    let trashed = t.db.trash_task(&task.id, LATER).unwrap();
    assert_eq!(trashed.deleted_at.as_deref(), Some(LATER));
    assert_eq!(trashed.updated_at, NOW);
    // 重复移入：保留第一次的删除时间
    let again = t.db.trash_task(&task.id, LATER2).unwrap();
    assert_eq!(again.deleted_at.as_deref(), Some(LATER));
    // 回收站里的任务不能编辑
    assert!(matches!(
        t.db.update_task(&task.id, "改", "", LATER2),
        Err(crate::StorageError::NotFound)
    ));
    let restored = t.db.restore_task(&task.id).unwrap();
    assert_eq!(restored.deleted_at, None);
    assert_eq!(restored.updated_at, NOW);
    assert!(t.db.restore_task(&task.id).unwrap().deleted_at.is_none());
}

#[test]
fn purge_task_cascades_only_its_links() {
    // AC-30：永久删除只删所选对象及其关系，另一端对象保留
    let mut t = TestDb::new();
    let t1 = t.db.create_task(&new_task_helper("任务一"), NOW).unwrap();
    let t2 = t.db.create_task(&new_task_helper("任务二"), NOW).unwrap();
    let note = t.db.create_note("笔记", "正文", NOW).unwrap();
    t.db.link(&t1.id, &note.id, NOW).unwrap();
    t.db.link(&t2.id, &note.id, NOW).unwrap();

    t.db.purge_task(&t1.id).unwrap();
    assert!(t.db.get_task(&t1.id).unwrap().is_none());
    let links = t.db.list_links().unwrap();
    assert_eq!(links.len(), 1, "只删该任务的关系（外键级联）");
    assert_eq!(links[0].task_id, t2.id);
    // 笔记与另一条关系保留
    assert_eq!(t.db.get_note(&note.id).unwrap().unwrap().body, "正文");
    assert!(t.db.get_task(&t2.id).unwrap().is_some());
    assert!(matches!(
        t.db.purge_task(&t1.id),
        Err(crate::StorageError::NotFound)
    ));
}

#[test]
fn purge_note_cascades_only_its_links() {
    let mut t = TestDb::new();
    let task = t.db.create_task(&new_task_helper("任务"), NOW).unwrap();
    let n1 = t.db.create_note("笔记一", "正文一", NOW).unwrap();
    let n2 = t.db.create_note("笔记二", "正文二", NOW).unwrap();
    t.db.link(&task.id, &n1.id, NOW).unwrap();
    t.db.link(&task.id, &n2.id, NOW).unwrap();

    t.db.purge_note(&n1.id).unwrap();
    assert!(t.db.get_note(&n1.id).unwrap().is_none());
    let links = t.db.list_links().unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].note_id, n2.id);
    // 任务保留；另一篇笔记保留
    assert!(t.db.get_task(&task.id).unwrap().is_some());
    assert!(t.db.get_note(&n2.id).unwrap().is_some());
    assert!(matches!(
        t.db.purge_note(&n1.id),
        Err(crate::StorageError::NotFound)
    ));
}
