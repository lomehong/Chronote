//! 回收站视图（技术方案 6）：任务 / 笔记分别按删除时间倒序；空标题笔记显示“未命名笔记”。

use serde::{Deserialize, Serialize};

use crate::sort;
use crate::workspace::Workspace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashTaskRow {
    pub id: String,
    pub title: String,
    pub deleted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashNoteRow {
    pub id: String,
    /// 展示标题（空标题为“未命名笔记”）
    pub title: String,
    pub deleted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashView {
    pub tasks: Vec<TrashTaskRow>,
    pub notes: Vec<TrashNoteRow>,
}

pub fn view_trash(ws: &Workspace) -> TrashView {
    let mut tasks: Vec<TrashTaskRow> = ws
        .tasks
        .iter()
        .filter_map(|t| {
            t.deleted_at.as_ref().map(|d| TrashTaskRow {
                id: t.id.clone(),
                title: t.title.clone(),
                deleted_at: d.clone(),
            })
        })
        .collect();
    tasks.sort_by(|a, b| sort::cmp_trash(&a.deleted_at, &a.id, &b.deleted_at, &b.id));

    let mut notes: Vec<TrashNoteRow> = ws
        .notes
        .iter()
        .filter_map(|n| {
            n.deleted_at.as_ref().map(|d| TrashNoteRow {
                id: n.id.clone(),
                title: n.display_title().to_string(),
                deleted_at: d.clone(),
            })
        })
        .collect();
    notes.sort_by(|a, b| sort::cmp_trash(&a.deleted_at, &a.id, &b.deleted_at, &b.id));

    TrashView { tasks, notes }
}
