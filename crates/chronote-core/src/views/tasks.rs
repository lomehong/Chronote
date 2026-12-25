//! 任务页（P-02，技术方案 4.3）：状态、未安排、搜索三个条件取交集；筛选与搜索不改变排序规则。

use serde::{Deserialize, Serialize};

use crate::search;
use crate::sort;
use crate::task::{Task, TaskStatus};
use crate::views::{rows, TaskRow};
use crate::workspace::Workspace;

/// 状态筛选：未完成（默认）/ 全部 / 已完成。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StatusFilter {
    #[default]
    Todo,
    All,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TaskQuery {
    #[serde(default)]
    pub status: StatusFilter,
    /// 只看未安排（planned_date 为空）
    #[serde(default)]
    pub unscheduled: bool,
    /// 关键字：去首尾空白；空则不过滤；否则**标题或描述**包含该串，ASCII 字母不区分大小写
    /// （描述自技术方案 §26.5 起参与，2026-12-25 所有者批准）
    #[serde(default)]
    pub search: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TasksView {
    /// 未在回收站的全部任务里：未完成数、已完成数（工具栏说明用）
    pub open_count: usize,
    pub done_count: usize,
    /// 满足筛选的任务行（未在回收站）。未完成按未完成排序；已完成按完成时间倒序；
    /// “全部”时未完成在前、已完成在后，各自按同一规则排序。
    pub rows: Vec<TaskRow>,
}

pub fn view_tasks(ws: &Workspace, query: &TaskQuery) -> TasksView {
    let live: Vec<&Task> = ws.tasks.iter().filter(|t| !t.is_trashed()).collect();
    let open_count = live.iter().filter(|t| t.status == TaskStatus::Todo).count();
    let done_count = live.iter().filter(|t| t.status == TaskStatus::Done).count();

    let q = search::normalize_query(&query.search);
    let mut open: Vec<&Task> = Vec::new();
    let mut done: Vec<&Task> = Vec::new();
    for t in live {
        if query.unscheduled && t.planned_date.is_some() {
            continue;
        }
        if !q.is_empty()
            && !search::contains_ascii_ci(&t.title, q)
            && !search::contains_ascii_ci(&t.description, q)
        {
            continue;
        }
        match t.status {
            TaskStatus::Todo => open.push(t),
            TaskStatus::Done => done.push(t),
        }
    }
    open.sort_by(|a, b| sort::cmp_open_task(a, b));
    done.sort_by(|a, b| sort::cmp_done_task(a, b));

    let picked: Vec<&Task> = match query.status {
        StatusFilter::Todo => open,
        StatusFilter::Done => done,
        StatusFilter::All => open.into_iter().chain(done).collect(),
    };

    TasksView {
        open_count,
        done_count,
        rows: rows(ws, &picked),
    }
}
