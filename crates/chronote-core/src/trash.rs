//! 回收站（产品文档 7.7、技术方案 6）：移入、恢复、永久删除对对象与关系的影响。
//!
//! - 移入 / 恢复只改 `deleted_at`，不删除行、不删除关系、不动 `updated_at`；
//! - 永久删除只删所选对象；它的关系全部随之删除，另一端对象保留。

use crate::link::Link;
use crate::note::NoteSummary;
use crate::task::Task;

/// 把任务移入回收站；已在回收站则不动。返回是否发生变化。
pub fn trash_task(task: &mut Task, now: &str) -> bool {
    if task.deleted_at.is_some() {
        return false;
    }
    task.deleted_at = Some(now.to_string());
    true
}

/// 从回收站恢复任务；不在回收站则不动。返回是否发生变化。
pub fn restore_task(task: &mut Task) -> bool {
    if task.deleted_at.is_none() {
        return false;
    }
    task.deleted_at = None;
    true
}

/// 永久删除任务：删该任务及其全部关联；另一端（笔记）保留。返回是否删到了任务。
pub fn purge_task(tasks: &mut Vec<Task>, links: &mut Vec<Link>, id: &str) -> bool {
    let before = tasks.len();
    tasks.retain(|t| t.id != id);
    let removed = tasks.len() != before;
    if removed {
        links.retain(|l| l.task_id != id);
    }
    removed
}

/// 把笔记移入回收站；已在回收站则不动。返回是否发生变化。
pub fn trash_note(note: &mut NoteSummary, now: &str) -> bool {
    if note.deleted_at.is_some() {
        return false;
    }
    note.deleted_at = Some(now.to_string());
    true
}

/// 从回收站恢复笔记；不在回收站则不动。返回是否发生变化。
pub fn restore_note(note: &mut NoteSummary) -> bool {
    if note.deleted_at.is_none() {
        return false;
    }
    note.deleted_at = None;
    true
}

/// 永久删除笔记：删该笔记及其全部关联；另一端（任务）保留。返回是否删到了笔记。
pub fn purge_note(notes: &mut Vec<NoteSummary>, links: &mut Vec<Link>, id: &str) -> bool {
    let before = notes.len();
    notes.retain(|n| n.id != id);
    let removed = notes.len() != before;
    if removed {
        links.retain(|l| l.note_id != id);
    }
    removed
}
