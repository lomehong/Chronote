//! 字段长度上限（产品文档 5.1、5.2）。一律按 Unicode 标量计数（U-01）。

use crate::validate::check_len;

pub const TASK_TITLE_MAX: usize = 200;
pub const TASK_DESCRIPTION_MAX: usize = 2_000;
pub const NOTE_TITLE_MAX: usize = 200;
pub const NOTE_BODY_MAX: usize = 100_000;
/// 每篇笔记保留的历史版本上限（按时间保留最近这些条；更旧的自动淘汰）。
pub const NOTE_REVISIONS_MAX: usize = 50;
/// 笔记本名 / 标签名上限（技术方案 §31）；去首尾空白后按标量计数。
pub const NOTEBOOK_NAME_MAX: usize = 50;
pub const TAG_NAME_MAX: usize = 50;
/// 默认笔记本的名字（§31）：全新库、迁移与恢复时创建；可重命名。
pub const DEFAULT_NOTEBOOK: &str = "笔记";

/// 空标题笔记的展示名（产品文档 5.2）。
pub const UNNAMED_NOTE: &str = "未命名笔记";

/// 校验笔记本 / 标签名：去首尾空白；非空；最多 50 个标量。返回规范化后的名字。
pub fn validate_structure_name(
    field: &str,
    label: &str,
    raw: &str,
) -> Result<String, crate::validate::FieldError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(crate::validate::FieldError {
            field: field.into(),
            rule: "required".into(),
            limit: None,
            actual: Some(0),
            message: format!("{label}不能为空。"),
        });
    }
    check_len(field, label, trimmed, NOTEBOOK_NAME_MAX)
}

/// 按 Unicode 标量计数，与前端 `[...str].length` 一致（U-01）。
pub fn scalar_len(s: &str) -> usize {
    s.chars().count()
}
