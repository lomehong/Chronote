//! 任务 ↔ 笔记关联（产品文档 5.3、7.7-3、技术方案 4.8）。
//!
//! 多对多、无所有权；同一对至多一条关系；关系只是关系，不删对象、不改正文。
//! 一端在回收站时关系保留但隐藏；两端都恢复后重新显示。

use serde::{Deserialize, Serialize};

use crate::note::NoteSummary;
use crate::task::Task;

/// 一条任务 ↔ 笔记关联。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub task_id: String,
    pub note_id: String,
    pub created_at: String,
}

/// 某一对是否已经关联（去重判定，5.3-4）。
pub fn is_linked(links: &[Link], task_id: &str, note_id: &str) -> bool {
    links
        .iter()
        .any(|l| l.task_id == task_id && l.note_id == note_id)
}

/// 任务可见的关联笔记：两端都不在回收站（4.8）。回收站里的任务没有可见关联。
pub fn visible_notes_for_task<'a>(
    links: &'a [Link],
    notes: &'a [NoteSummary],
    task: &Task,
) -> Vec<&'a NoteSummary> {
    if task.is_trashed() {
        return Vec::new();
    }
    links
        .iter()
        .filter(|l| l.task_id == task.id)
        .filter_map(|l| notes.iter().find(|n| n.id == l.note_id))
        .filter(|n| !n.is_trashed())
        .collect()
}

/// 与某任务关联、但当前在回收站里的笔记数（“N 篇关联笔记在回收站”提示用）。
pub fn hidden_notes_for_task(links: &[Link], notes: &[NoteSummary], task: &Task) -> usize {
    if task.is_trashed() {
        return 0;
    }
    links
        .iter()
        .filter(|l| l.task_id == task.id)
        .filter_map(|l| notes.iter().find(|n| n.id == l.note_id))
        .filter(|n| n.is_trashed())
        .count()
}

/// 笔记可见的关联任务：两端都不在回收站（4.8）。回收站里的笔记没有可见关联。
pub fn visible_tasks_for_note<'a>(
    links: &'a [Link],
    tasks: &'a [Task],
    note: &NoteSummary,
) -> Vec<&'a Task> {
    if note.is_trashed() {
        return Vec::new();
    }
    links
        .iter()
        .filter(|l| l.note_id == note.id)
        .filter_map(|l| tasks.iter().find(|t| t.id == l.task_id))
        .filter(|t| !t.is_trashed())
        .collect()
}

/// 与某笔记关联、但当前在回收站里的任务数。
pub fn hidden_tasks_for_note(links: &[Link], tasks: &[Task], note: &NoteSummary) -> usize {
    if note.is_trashed() {
        return 0;
    }
    links
        .iter()
        .filter(|l| l.note_id == note.id)
        .filter_map(|l| tasks.iter().find(|t| t.id == l.task_id))
        .filter(|t| t.is_trashed())
        .count()
}
