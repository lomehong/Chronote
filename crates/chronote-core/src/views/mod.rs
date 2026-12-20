//! 五个页面的投影（技术方案 4）：对快照的纯函数，每次现算、不缓存。

pub mod links;
pub mod notes;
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

pub(crate) fn rows(ws: &Workspace, tasks: &[&Task]) -> Vec<TaskRow> {
    // 一次遍历统计每条任务的可见关联笔记数（原来是每行重扫全部关联与笔记）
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
                visible_counts.get(t.id.as_str()).copied().unwrap_or(0)
            },
        })
        .collect()
}
