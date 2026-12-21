//! 计划页（P-03，技术方案 4.4）：日视图与周视图（周一至周日）。
//! 任务保持原计划日期，即使已在别的日期完成（6.4）。

use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::sort;
use crate::task::{Task, TaskStatus};
use crate::views::{rows, RowStats, TaskRow};
use crate::workspace::Workspace;

/// 某一天的计划：未完成 / 已完成两组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanDay {
    pub date: NaiveDate,
    pub open: Vec<TaskRow>,
    pub done: Vec<TaskRow>,
}

/// 周视图：`start`（周一）到 `end`（周日），`days` 恒为 7 天。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanWeek {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub days: Vec<PlanDay>,
}

/// `date` 所在自然周的周一（周起始日 = 日期减去自周一起的天数）。
pub fn week_start(date: NaiveDate) -> NaiveDate {
    let offset = u64::from(date.weekday().num_days_from_monday());
    date.checked_sub_days(Days::new(offset)).unwrap_or(date)
}

/// `date` 所在自然周的周日。
pub fn week_end(date: NaiveDate) -> NaiveDate {
    week_start(date)
        .checked_add_days(Days::new(6))
        .unwrap_or(date)
}

fn day_tasks(ws: &Workspace, date: NaiveDate) -> PlanDay {
    let mut open: Vec<&Task> = ws
        .tasks
        .iter()
        .filter(|t| !t.is_trashed() && t.planned_date == Some(date) && t.status == TaskStatus::Todo)
        .collect();
    open.sort_by(|a, b| sort::cmp_open_task(a, b));
    let mut done: Vec<&Task> = ws
        .tasks
        .iter()
        .filter(|t| !t.is_trashed() && t.planned_date == Some(date) && t.status == TaskStatus::Done)
        .collect();
    done.sort_by(|a, b| sort::cmp_done_task(a, b));
    PlanDay {
        date,
        open: rows(ws, &open),
        done: rows(ws, &done),
    }
}

/// 日视图：计划日期 = `date` 的未在回收站任务。
pub fn view_plan_day(ws: &Workspace, date: NaiveDate) -> PlanDay {
    day_tasks(ws, date)
}

/// 周视图：`anchor` 所在自然周（周一至周日）逐日分组。
/// 单次扫描任务按日期分桶，行统计（可见笔记/关联计数）只计算一次（P4）。
pub fn view_plan_week(ws: &Workspace, anchor: NaiveDate) -> PlanWeek {
    let start = week_start(anchor);
    let end = week_end(anchor);
    let mut open: Vec<Vec<&Task>> = (0..7).map(|_| Vec::new()).collect();
    let mut done: Vec<Vec<&Task>> = (0..7).map(|_| Vec::new()).collect();
    for task in &ws.tasks {
        if task.is_trashed() {
            continue;
        }
        let Some(date) = task.planned_date else {
            continue;
        };
        if date < start || date > end {
            continue;
        }
        let index = date.signed_duration_since(start).num_days();
        if !(0..7).contains(&index) {
            continue;
        }
        let index = index as usize;
        if task.status == TaskStatus::Todo {
            open[index].push(task);
        } else {
            done[index].push(task);
        }
    }
    let stats = RowStats::new(ws);
    let mut days = Vec::with_capacity(7);
    for i in 0..7u64 {
        if let Some(d) = start.checked_add_days(Days::new(i)) {
            open[i as usize].sort_by(|a, b| sort::cmp_open_task(a, b));
            done[i as usize].sort_by(|a, b| sort::cmp_done_task(a, b));
            days.push(PlanDay {
                date: d,
                open: stats.rows(&open[i as usize]),
                done: stats.rows(&done[i as usize]),
            });
        }
    }
    PlanWeek { start, end, days }
}
