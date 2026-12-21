//! 关联区视图（P-04 笔记关联条、P-02 任务详情关联笔记；技术方案 4.8）：
//! 只列两端都不在回收站的可见关联，另给出在回收站里的隐藏关联数（“N 篇 / 个在回收站”提示）。
//! 成员与顺序口径在这里：任务侧笔记按更新时间倒序；笔记侧任务未完成在前（默认任务序），已完成在后（完成时间倒序）。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::note::NoteSummary;
use crate::sort;
use crate::task::Task;
use crate::workspace::Workspace;

/// 任务详情的「关联笔记」区：可见笔记 + 隐藏（在回收站）的关联笔记数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLinksView {
    pub notes: Vec<NoteSummary>,
    pub hidden_notes: usize,
}

/// 笔记关联条：可见任务 + 隐藏（在回收站）的关联任务数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteLinksView {
    pub tasks: Vec<Task>,
    pub hidden_tasks: usize,
}

/// 任务详情关联区投影：任务不存在或在回收站 → 空（无隐藏计数）。
pub fn view_task_links(ws: &Workspace, task_id: &str) -> TaskLinksView {
    let Some(task) = ws.tasks.iter().find(|t| t.id == task_id) else {
        return TaskLinksView {
            notes: Vec::new(),
            hidden_notes: 0,
        };
    };
    if task.is_trashed() {
        return TaskLinksView {
            notes: Vec::new(),
            hidden_notes: 0,
        };
    }
    // 单次索引笔记，按关联扫描一次；避免每条关联再线性查找全部笔记（P4）。
    let notes_by_id: HashMap<&str, &NoteSummary> =
        ws.notes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut notes: Vec<NoteSummary> = Vec::new();
    let mut hidden_notes = 0usize;
    for link in &ws.links {
        if link.task_id != task_id {
            continue;
        }
        if let Some(note) = notes_by_id.get(link.note_id.as_str()) {
            if note.is_trashed() {
                hidden_notes += 1;
            } else {
                notes.push((*note).clone());
            }
        }
    }
    notes.sort_by(sort::cmp_note_summary);
    TaskLinksView {
        notes,
        hidden_notes,
    }
}

/// 笔记关联条投影：笔记不存在或在回收站 → 空（无隐藏计数）。
pub fn view_note_links(ws: &Workspace, note_id: &str) -> NoteLinksView {
    let Some(note) = ws.notes.iter().find(|n| n.id == note_id) else {
        return NoteLinksView {
            tasks: Vec::new(),
            hidden_tasks: 0,
        };
    };
    if note.is_trashed() {
        return NoteLinksView {
            tasks: Vec::new(),
            hidden_tasks: 0,
        };
    }
    // 单次索引任务，按关联扫描一次（P4）。
    let tasks_by_id: HashMap<&str, &Task> = ws.tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut tasks: Vec<Task> = Vec::new();
    let mut hidden_tasks = 0usize;
    for link in &ws.links {
        if link.note_id != note_id {
            continue;
        }
        if let Some(task) = tasks_by_id.get(link.task_id.as_str()) {
            if task.is_trashed() {
                hidden_tasks += 1;
            } else {
                tasks.push((*task).clone());
            }
        }
    }
    tasks.sort_by(|a, b| {
        let done_a = a.is_done();
        let done_b = b.is_done();
        match (done_a, done_b) {
            (false, false) => sort::cmp_open_task(a, b),
            (true, true) => sort::cmp_done_task(a, b),
            (false, true) => std::cmp::Ordering::Less,
            (true, false) => std::cmp::Ordering::Greater,
        }
    });
    NoteLinksView {
        tasks,
        hidden_tasks,
    }
}
