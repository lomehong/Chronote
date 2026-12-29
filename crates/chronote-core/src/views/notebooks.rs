//! 笔记本与标签视图（技术方案 §31）：快照里已经带着活笔记计数，这里只负责排序口径——
//! 都按名字的 Unicode 标量序排（与存储层写入快照时的顺序一致，前端不需要再排）。

use crate::workspace::Workspace;

/// 笔记本视图：按名字排序的摘要（含活笔记计数）。快照为空（不会发生——总有默认笔记本）时为空。
pub fn notebooks_view(ws: &Workspace) -> Vec<crate::notebook::NotebookSummary> {
    let mut notebooks = ws.notebooks.clone();
    notebooks.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    notebooks
}

/// 标签视图：按名字排序的摘要（含活笔记计数）。
pub fn tags_view(ws: &Workspace) -> Vec<crate::tag::TagSummary> {
    let mut tags = ws.tags.clone();
    tags.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    tags
}
