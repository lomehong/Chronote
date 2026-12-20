//! 今日（P-01，技术方案 4.2）。三组互斥，均排除回收站对象；无计划日期的任务不进今日页。

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::clock::{parse_utc, Clock};
use crate::sort;
use crate::task::{Task, TaskStatus};
use crate::views::{rows, TaskRow};
use crate::workspace::Workspace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayView {
    /// 今天（本地日期）
    pub date: NaiveDate,
    /// 今日待办：未完成且计划日期 = 今天
    pub due: Vec<TaskRow>,
    /// 待续任务：未完成且计划日期 < 今天（日期字段保持原样）
    pub carried: Vec<TaskRow>,
    /// 今日已完成：已完成且完成时间的本地日期 = 今天
    pub done: Vec<TaskRow>,
}

pub fn view_today(ws: &Workspace, clock: &dyn Clock) -> TodayView {
    let today = clock.today_local();
    let live = || ws.tasks.iter().filter(|t| !t.is_trashed());

    let mut due: Vec<&Task> = live()
        .filter(|t| t.status == TaskStatus::Todo && t.planned_date == Some(today))
        .collect();
    due.sort_by(|a, b| sort::cmp_open_task(a, b));

    let mut carried: Vec<&Task> = live()
        .filter(|t| t.status == TaskStatus::Todo && t.planned_date.is_some_and(|d| d < today))
        .collect();
    carried.sort_by(|a, b| sort::cmp_open_task(a, b));

    let mut done: Vec<&Task> = live()
        .filter(|t| {
            t.status == TaskStatus::Done
                && t.completed_at
                    .as_deref()
                    .and_then(parse_utc)
                    .is_some_and(|c| clock.local_date(&c) == today)
        })
        .collect();
    done.sort_by(|a, b| sort::cmp_done_task(a, b));

    TodayView {
        date: today,
        due: rows(ws, &due),
        carried: rows(ws, &carried),
        done: rows(ws, &done),
    }
}
