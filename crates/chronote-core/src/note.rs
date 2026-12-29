//! 笔记实体（产品文档 5.2）：Markdown 原文 + 标题；正文上限 100,000 标量。
//! 每条笔记恰好属于一个笔记本（技术方案 §31），并可以带任意多个标签。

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
    /// 所属笔记本；代码路径保证必填（serde 缺省是为旧备份文件兼容，见 §31）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notebook_id: String,
    /// 标签名（已排序；serde 缺省同上）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// 笔记摘要（不含正文）：快照、列表、搜索结果用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notebook_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// 笔记的历史版本（保存前的标题与正文）。当前内容始终在 `notes` 表里，不在历史表里重复保存。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRevision {
    pub id: String,
    pub note_id: String,
    pub title: String,
    pub body: String,
    /// 这一版当时写入的时间（UTC RFC 3339 毫秒精度 `Z` 结尾）
    pub created_at: String,
}

/// 历史版本摘要（列表用，不含完整正文）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRevisionSummary {
    pub id: String,
    pub note_id: String,
    pub title: String,
    pub created_at: String,
    /// 正文摘录：空白折叠、最多 40 标量、截断加省略号；空正文为空串
    pub excerpt: String,
    /// 正文长度（Unicode 标量）
    pub chars: u32,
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
        Self::with_stamps(id, title, body, now, now)
    }

    /// 导入的笔记（技术方案 §29）：创建与更新时间取导入来源的原始时间（调用方保证是
    /// `clock.stamp()` 的格式），其余校验同 [`Note::new`]。
    pub fn with_stamps(
        id: impl Into<String>,
        title: &str,
        body: &str,
        created_at: &str,
        updated_at: &str,
    ) -> Result<Note, FieldError> {
        let title = validate_title(title)?;
        let body = validate_body(body)?;
        Ok(Note {
            id: id.into(),
            title,
            body,
            created_at: created_at.to_string(),
            updated_at: updated_at.to_string(),
            deleted_at: None,
            notebook_id: String::new(),
            tags: Vec::new(),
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
            notebook_id: self.notebook_id.clone(),
            tags: self.tags.clone(),
        }
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}
