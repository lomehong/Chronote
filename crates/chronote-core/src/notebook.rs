//! 笔记本实体（技术方案 §31）：笔记的一级组织单位，每条笔记恰好属于一个笔记本。
//! 无层级（不做笔记本组）；名字去首尾空白、非空、最多 50 个标量、同名唯一（唯一性由数据库约束）。

use serde::{Deserialize, Serialize};

use crate::limits;
use crate::validate::FieldError;

/// 笔记本全文（备份用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notebook {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

/// 笔记本摘要（快照 / 列表用）：`notes` 是其中未进回收站的笔记条数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookSummary {
    pub id: String,
    pub name: String,
    pub notes: u32,
}

/// 校验笔记本名：去首尾空白；非空；最多 50 个标量。返回规范化后的名字。
pub fn validate_name(raw: &str) -> Result<String, FieldError> {
    limits::validate_structure_name("name", "笔记本名", raw)
}
