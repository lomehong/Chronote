//! 内存快照（技术方案 4.1）：全部任务、全部笔记摘要（不含正文）、全部关联、笔记本与标签（含活笔记
//! 计数），含回收站对象。启动时与每次写事务提交后重建；投影是对它的纯函数。

use serde::{Deserialize, Serialize};

use crate::link::Link;
use crate::note::NoteSummary;
use crate::notebook::NotebookSummary;
use crate::tag::TagSummary;
use crate::task::Task;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub tasks: Vec<Task>,
    /// 笔记摘要（不含正文）
    pub notes: Vec<NoteSummary>,
    pub links: Vec<Link>,
    /// 笔记本（按名字排序；`notes` 为活笔记计数）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notebooks: Vec<NotebookSummary>,
    /// 标签（按名字排序；`notes` 为活笔记计数）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagSummary>,
}

impl Workspace {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn note(&self, id: &str) -> Option<&NoteSummary> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn notebook(&self, id: &str) -> Option<&NotebookSummary> {
        self.notebooks.iter().find(|nb| nb.id == id)
    }
}
