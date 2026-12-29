//! 标签实体（技术方案 §31）：标签与笔记是多对多；名字规则同笔记本。
//! 删除标签只把它从所有笔记上摘除，不动笔记本身。

use serde::{Deserialize, Serialize};

use crate::limits;
use crate::validate::FieldError;

/// 标签全文（备份用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

/// 标签摘要（快照 / 列表用）：`notes` 是贴着它的未回收笔记条数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSummary {
    pub id: String,
    pub name: String,
    pub notes: u32,
}

/// 校验标签名：去首尾空白；非空；最多 50 个标量。返回规范化后的名字。
pub fn validate_name(raw: &str) -> Result<String, FieldError> {
    limits::validate_structure_name("name", "标签名", raw)
}
