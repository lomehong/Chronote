//! 工作区概览（第四批 §27）：一次调用替代 3~5 次查询，给内置助手的 `workspace_overview`
//! 工具与「今日简报 / 周回顾草稿」场景入口提供口径。单次扫描快照（性能约束，技术方案 §21）；
//! 所有计数与列表的口径只在这里，前端与工具网关不得重复实现。

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::clock::{parse_utc, Clock};
use crate::task::TaskStatus;
use crate::workspace::Workspace;

/// 最近更新的笔记一行（概览里只带标题与时间，不带正文）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewNoteLine {
    pub id: String,
    pub title: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceOverview {
    /// 今天（本地日期）
    pub today: NaiveDate,
    /// 今日待办：未完成且计划日期 = 今天
    pub due_today: usize,
    /// 待续任务：未完成且计划日期 < 今天
    pub carried: usize,
    /// 今日已完成：完成时间的本地日期 = 今天
    pub done_today: usize,
    /// 未来三天（明天起，含第三天）的安排数
    pub upcoming_3_days: usize,
    /// 没有计划日期的未完成任务数
    pub unscheduled: usize,
    /// 最近 7 天（今天往前 7 个本地日，含今天）完成的任务数
    pub done_last_7_days: usize,
    /// 笔记总数（不含回收站）
    pub notes_total: usize,
    /// 最近更新的 5 篇笔记（不含回收站，按更新时间倒序）
    pub recent_notes: Vec<OverviewNoteLine>,
    /// 回收站条目数（任务 + 笔记）
    pub trash_count: usize,
}

pub fn workspace_overview(ws: &Workspace, clock: &dyn Clock) -> WorkspaceOverview {
    let today = clock.today_local();
    let week_earliest = today - chrono::Duration::days(6);
    let mut out = WorkspaceOverview {
        today,
        due_today: 0,
        carried: 0,
        done_today: 0,
        upcoming_3_days: 0,
        unscheduled: 0,
        done_last_7_days: 0,
        notes_total: 0,
        recent_notes: Vec::new(),
        trash_count: 0,
    };

    for task in &ws.tasks {
        if task.is_trashed() {
            out.trash_count += 1;
            continue;
        }
        match task.status {
            TaskStatus::Todo => match task.planned_date {
                Some(date) if date == today => out.due_today += 1,
                Some(date) if date < today => out.carried += 1,
                Some(date) if date <= today + chrono::Duration::days(3) => {
                    out.upcoming_3_days += 1;
                }
                None => out.unscheduled += 1,
                Some(_) => {}
            },
            TaskStatus::Done => {
                let Some(completed_at) = task.completed_at.as_deref().and_then(parse_utc) else {
                    continue;
                };
                let local = clock.local_date(&completed_at);
                if local == today {
                    out.done_today += 1;
                }
                if local >= week_earliest && local <= today {
                    out.done_last_7_days += 1;
                }
            }
        }
    }

    let mut notes: Vec<&crate::note::NoteSummary> = Vec::new();
    for note in &ws.notes {
        if note.is_trashed() {
            out.trash_count += 1;
            continue;
        }
        out.notes_total += 1;
        notes.push(note);
    }
    notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out.recent_notes = notes
        .into_iter()
        .take(5)
        .map(|note| OverviewNoteLine {
            id: note.id.clone(),
            title: note.title.clone(),
            updated_at: note.updated_at.clone(),
        })
        .collect();
    out
}
