//! 笔记实体（产品文档 5.2）：Markdown 原文 + 标题；正文上限 100,000 标量。

use serde::{Deserialize, Serialize};

use crate::limits;
use crate::validate::{check_len, FieldError};

/// 笔记全文（含正文）。正文按需加载，不进快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    /// 空 = 展示为“未命名笔记”；保存时去首尾空白；最多 200 个标量
    pub title: String,
    /// Markdown 原文；最多 100,000 个标量；原样保存
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    /// 非空 = 已移入回收站
    pub deleted_at: Option<String>,
}

/// 笔记摘要（不含正文）：快照、列表、搜索结果用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// 校验笔记标题：去首尾空白；可空；最多 200 个标量。返回规范化后的标题。
pub fn validate_title(raw: &str) -> Result<String, FieldError> {
    let trimmed = raw.trim();
    check_len("title", "笔记标题", trimmed, limits::NOTE_TITLE_MAX)
}

/// 校验笔记正文：最多 100,000 个标量，原样保存。
pub fn validate_body(raw: &str) -> Result<String, FieldError> {
    check_len("body", "笔记正文", raw, limits::NOTE_BODY_MAX)
}

fn shown_title(title: &str) -> &str {
    if title.trim().is_empty() {
        limits::UNNAMED_NOTE
    } else {
        title
    }
}

impl NoteSummary {
    /// 展示标题：空标题显示为“未命名笔记”（5.2）。
    pub fn display_title(&self) -> &str {
        shown_title(&self.title)
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

impl Note {
    /// 新建笔记：`created_at = updated_at = now`。校验失败不创建对象。
    pub fn new(
        id: impl Into<String>,
        title: &str,
        body: &str,
        now: &str,
    ) -> Result<Note, FieldError> {
        let title = validate_title(title)?;
        let body = validate_body(body)?;
        Ok(Note {
            id: id.into(),
            title,
            body,
            created_at: now.to_string(),
            updated_at: now.to_string(),
            deleted_at: None,
        })
    }

    /// 保存标题与正文（5.3、2.5）：校验失败不改任何字段；内容未变（自动保存空转）返回
    /// `Ok(false)` 且不动 `updated_at`；确有变化才更新 `updated_at`。
    pub fn edit(&mut self, title: &str, body: &str, now: &str) -> Result<bool, FieldError> {
        let title = validate_title(title)?;
        let body = validate_body(body)?;
        if self.title == title && self.body == body {
            return Ok(false);
        }
        self.title = title;
        self.body = body;
        self.updated_at = now.to_string();
        Ok(true)
    }

    /// 展示标题：空标题显示为“未命名笔记”（5.2）。
    pub fn display_title(&self) -> &str {
        shown_title(&self.title)
    }

    pub fn summary(&self) -> NoteSummary {
        NoteSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            deleted_at: self.deleted_at.clone(),
        }
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}
