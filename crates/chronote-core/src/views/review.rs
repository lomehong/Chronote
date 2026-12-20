//! 回顾（P-05，技术方案 4.5）：一段连续自然日 `[from, to]` 的三个列表与三个摘要数字。
//! 三个数字由同一函数产出并直接取自三个列表的长度，保证“数字 = 列表条数”。

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::clock::{parse_utc, Clock};
use crate::note::NoteSummary;
use crate::sort;
use crate::task::{Task, TaskStatus};
use crate::views::plan::week_start;
use crate::views::{rows, TaskRow};
use crate::workspace::Workspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSummary {
    pub completed_tasks: usize,
    pub created_notes: usize,
    pub pending_plans: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewView {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// 范围完成的任务：先按完成日期分组（倒序），组内完成时间倒序
    pub completed_tasks: Vec<TaskRow>,
    /// 范围新建的笔记：创建时间倒序（范围内修改不计入新建）
    pub created_notes: Vec<NoteSummary>,
    /// 待继续计划：未完成且计划日期在范围内；计划日期升序
    pub pending_plans: Vec<TaskRow>,
    /// 摘要数字 = 上面三个列表的条数
    pub summary: ReviewSummary,
}

/// 最近七天：`[T-6, T]`。
pub fn recent_seven_days(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let from = today.checked_sub_days(Days::new(6)).unwrap_or(today);
    (from, today)
}

/// 自然周：所选日期所在周的周一至周日。
pub fn natural_week(anchor: NaiveDate) -> (NaiveDate, NaiveDate) {
    let start = week_start(anchor);
    let end = start.checked_add_days(Days::new(6)).unwrap_or(start);
    (start, end)
}

/// 回顾投影。`from > to` 时三个列表为空。
pub fn view_review(
    ws: &Workspace,
    from: NaiveDate,
    to: NaiveDate,
    clock: &dyn Clock,
) -> ReviewView {
    let in_range = |d: NaiveDate| d >= from && d <= to;

    // 完成任务：已完成、未在回收站、完成时间的本地日期在范围内。
    // 已重新打开的任务 completed_at 为空，自然排除（AC-25）。
    let mut completed: Vec<(NaiveDate, &Task)> = ws
        .tasks
        .iter()
        .filter(|t| !t.is_trashed() && t.status == TaskStatus::Done)
        .filter_map(|t| {
            let done_at = t.completed_at.as_deref().and_then(parse_utc)?;
            let day = clock.local_date(&done_at);
            in_range(day).then_some((day, t))
        })
        .collect();
    completed.sort_by(|(da, a), (db, b)| db.cmp(da).then_with(|| sort::cmp_done_task(a, b)));

    // 新建笔记：创建时间的本地日期在范围内；范围外创建、范围内修改的不计入（AC-26）。
    let mut created: Vec<&NoteSummary> = ws
        .notes
        .iter()
        .filter(|n| !n.is_trashed())
        .filter(|n| {
            parse_utc(&n.created_at)
                .map(|c| in_range(clock.local_date(&c)))
                .unwrap_or(false)
        })
        .collect();
    created.sort_by(|a, b| sort::cmp_note_summary(a, b));

    // 待继续计划：未完成且计划日期在范围内；无日期任务不进；改期到范围外的自然移出（AC-27）。
    let mut pending: Vec<&Task> = ws
        .tasks
        .iter()
        .filter(|t| !t.is_trashed() && t.status == TaskStatus::Todo)
        .filter(|t| t.planned_date.is_some_and(in_range))
        .collect();
    pending.sort_by(|a, b| sort::cmp_open_task(a, b));

    let completed_tasks = rows(ws, &completed.iter().map(|(_, t)| *t).collect::<Vec<_>>());
    let created_notes: Vec<NoteSummary> = created.into_iter().cloned().collect();
    let pending_plans = rows(ws, &pending);
    let summary = ReviewSummary {
        completed_tasks: completed_tasks.len(),
        created_notes: created_notes.len(),
        pending_plans: pending_plans.len(),
    };
    ReviewView {
        from,
        to,
        completed_tasks,
        created_notes,
        pending_plans,
        summary,
    }
}
