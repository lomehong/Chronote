//! 全部默认排序（技术方案 4.7）。并列时以 `id` 作稳定兜底。
//!
//! 时间戳是统一格式的 UTC 文本（2.4-6），可直接按字符串比较。

use std::cmp::Ordering;

use crate::note::NoteSummary;
use crate::task::Task;

fn cmp_opt_desc(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => y.cmp(x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// 未完成任务：计划日期升序、无日期置后；同一天按创建时间升序；id 兜底。
/// 今日待办、待续任务、计划日 / 周视图的未完成分组、回顾·待继续计划同用此序。
pub fn cmp_open_task(a: &Task, b: &Task) -> Ordering {
    let ka = (a.planned_date.is_none(), a.planned_date);
    let kb = (b.planned_date.is_none(), b.planned_date);
    ka.cmp(&kb)
        .then_with(|| a.created_at.cmp(&b.created_at))
        .then_with(|| a.id.cmp(&b.id))
}

/// 已完成任务：完成时间倒序；id 倒序兜底。
/// 今日已完成、计划日 / 周视图的已完成分组同用此序。
pub fn cmp_done_task(a: &Task, b: &Task) -> Ordering {
    cmp_opt_desc(a.completed_at.as_deref(), b.completed_at.as_deref()).then_with(|| b.id.cmp(&a.id))
}

/// 笔记列表与搜索结果：更新时间倒序；id 倒序兜底。
pub fn cmp_note_summary(a: &NoteSummary, b: &NoteSummary) -> Ordering {
    b.updated_at
        .cmp(&a.updated_at)
        .then_with(|| b.id.cmp(&a.id))
}

/// 回收站：删除时间倒序；id 倒序兜底。
pub fn cmp_trash(a_deleted_at: &str, a_id: &str, b_deleted_at: &str, b_id: &str) -> Ordering {
    b_deleted_at.cmp(a_deleted_at).then_with(|| b_id.cmp(a_id))
}

/// 按未完成任务的顺序排序。
pub fn sort_open_tasks(tasks: &mut [Task]) {
    tasks.sort_by(cmp_open_task);
}

/// 按已完成任务的顺序排序。
pub fn sort_done_tasks(tasks: &mut [Task]) {
    tasks.sort_by(cmp_done_task);
}

/// 按笔记列表的顺序排序（更新时间倒序）。
pub fn sort_notes(notes: &mut [NoteSummary]) {
    notes.sort_by(cmp_note_summary);
}
