//! 内存快照（技术方案 4.1）：全部任务、全部笔记摘要（不含正文）、全部关联，含回收站对象。
//! 启动时与每次写事务提交后重建；投影是对它的纯函数。

use serde::{Deserialize, Serialize};

use crate::link::Link;
use crate::note::NoteSummary;
use crate::task::Task;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub tasks: Vec<Task>,
    /// 笔记摘要（不含正文）
    pub notes: Vec<NoteSummary>,
    pub links: Vec<Link>,
}

impl Workspace {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn note(&self, id: &str) -> Option<&NoteSummary> {
        self.notes.iter().find(|n| n.id == id)
    }
}
