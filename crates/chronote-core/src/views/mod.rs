//! 五个页面的投影（技术方案 4）：对快照的纯函数，每次现算、不缓存。

pub mod links;
pub mod notebooks;
pub mod notes;
pub mod overview;
pub mod plan;
pub mod review;
pub mod tasks;
pub mod today;
pub mod trash;

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::task::{Task, TaskStatus};
use crate::workspace::Workspace;

/// 任务列表行：今日、任务页、计划、回顾共用（4.3：描述不进列表）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRow {
    pub id: String,
    pub title: String,
    pub status: TaskStatus,
    pub planned_date: Option<NaiveDate>,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// 可见关联笔记数量（不含回收站内的笔记）
    pub linked_notes: usize,
}

/// 一次投影共享的行统计：可见笔记集合与每条任务的可见关联计数。
/// 周计划等多次调用行投影时复用，避免逐日重复扫描全部关联（P4）。
pub(crate) struct RowStats<'a> {
    visible_counts: HashMap<&'a str, usize>,
}

impl<'a> RowStats<'a> {
    pub(crate) fn new(ws: &'a Workspace) -> Self {
        let live_notes: HashSet<&str> = ws
            .notes
            .iter()
            .filter(|n| !n.is_trashed())
            .map(|n| n.id.as_str())
            .collect();
        let mut visible_counts: HashMap<&str, usize> = HashMap::new();
        for l in &ws.links {
            if live_notes.contains(l.note_id.as_str()) {
                *visible_counts.entry(l.task_id.as_str()).or_insert(0) += 1;
            }
        }
        Self { visible_counts }
    }

    pub(crate) fn rows(&self, tasks: &[&Task]) -> Vec<TaskRow> {
        tasks
            .iter()
            .map(|t| TaskRow {
                id: t.id.clone(),
                title: t.title.clone(),
                status: t.status,
                planned_date: t.planned_date,
                completed_at: t.completed_at.clone(),
                created_at: t.created_at.clone(),
                updated_at: t.updated_at.clone(),
                linked_notes: if t.is_trashed() {
                    0
                } else {
                    self.visible_counts.get(t.id.as_str()).copied().unwrap_or(0)
                },
            })
            .collect()
    }
}

pub(crate) fn rows(ws: &Workspace, tasks: &[&Task]) -> Vec<TaskRow> {
    RowStats::new(ws).rows(tasks)
}
