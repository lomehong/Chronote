//! 字段级校验错误（产品文档 5.1-1：返回哪个字段、什么要求）。

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::limits;

/// 字段级校验错误。`field` 为字段名，`rule` 为规则代号，`message` 为可直接展示的中文说明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    /// 任务："title" / "description"；笔记："title" / "body"
    pub field: String,
    /// "required"（必填）或 "too_long"（超长）
    pub rule: String,
    /// 超长时的上限（Unicode 标量数）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// 超长时的实际长度（Unicode 标量数）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<usize>,
    /// 中文提示
    pub message: String,
}

impl FieldError {
    pub(crate) fn required(field: &str, message: impl Into<String>) -> FieldError {
        FieldError {
            field: field.to_string(),
            rule: "required".to_string(),
            limit: None,
            actual: None,
            message: message.into(),
        }
    }

    pub(crate) fn too_long(field: &str, label: &str, limit: usize, actual: usize) -> FieldError {
        FieldError {
            field: field.to_string(),
            rule: "too_long".to_string(),
            limit: Some(limit),
            actual: Some(actual),
            message: format!(
                "{label}最多 {} 个字符（当前 {actual} 个）",
                with_commas(limit)
            ),
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FieldError {}

/// 校验长度上限；`value` 原样返回（是否去首尾空白由调用方决定）。
pub(crate) fn check_len(
    field: &str,
    label: &str,
    value: &str,
    max: usize,
) -> Result<String, FieldError> {
    let actual = limits::scalar_len(value);
    if actual > max {
        return Err(FieldError::too_long(field, label, max, actual));
    }
    Ok(value.to_string())
}

fn with_commas(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
