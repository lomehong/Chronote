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

/// 分层标签（§33）：标签名里的 `/` 表示层级（`主题/子主题`）。返回由外向内的祖先名：
/// `"AI/硬件/GPU"` → `["AI", "AI/硬件"]`；顶层标签返回空。
pub fn tag_ancestors(name: &str) -> Vec<String> {
    let parts: Vec<&str> = name.split('/').collect();
    let mut out = Vec::new();
    for i in 1..parts.len() {
        out.push(parts[..i].join("/"));
    }
    out
}

/// 挑选标签 `name` 时是否应包含 `tag`（§33 前缀匹配）：`tag == name` 或 `tag` 以 `name/` 开头。
/// 选父标签 `AI` 命中 `AI/硬件`；选 `AI/硬` 不命中 `AI/硬件`（按段匹配，不做字符串前缀）。
pub fn tag_in_scope(tag: &str, scope_name: &str) -> bool {
    tag == scope_name
        || tag
            .strip_prefix(scope_name)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors_are_each_prefix_by_segment() {
        assert!(tag_ancestors("AI").is_empty());
        assert_eq!(tag_ancestors("AI/硬件"), vec!["AI".to_string()]);
        assert_eq!(
            tag_ancestors("AI/硬件/GPU"),
            vec!["AI".to_string(), "AI/硬件".to_string()]
        );
    }

    #[test]
    fn scope_matches_self_and_descendants_by_segment() {
        assert!(tag_in_scope("AI", "AI"));
        assert!(tag_in_scope("AI/硬件", "AI"));
        assert!(tag_in_scope("AI/硬件/GPU", "AI"));
        assert!(tag_in_scope("AI/硬件", "AI/硬件"));
        assert!(
            !tag_in_scope("AI/硬件", "AI/硬"),
            "按段匹配，不做字符串前缀"
        );
        assert!(!tag_in_scope("AIO", "AI"));
        assert!(!tag_in_scope("AI", "AI/硬件"));
    }
}
