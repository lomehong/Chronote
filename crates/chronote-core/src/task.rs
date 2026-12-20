//! 任务实体与状态流转（产品文档 5.1、7.5）。

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::limits;
use crate::validate::{check_len, FieldError};

/// 任务状态：只有未完成与已完成两种（5.1-3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Todo,
    Done,
}

impl TaskStatus {
    /// 存储与契约里的字面量。
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::Done => "done",
        }
    }

    /// 解析存储里的字面量；未知值返回 `None`，由存储层报错而不是猜测。
    pub fn parse(s: &str) -> Option<TaskStatus> {
        match s {
            "todo" => Some(TaskStatus::Todo),
            "done" => Some(TaskStatus::Done),
            _ => None,
        }
    }
}

/// 任务（技术方案 2.3 字段对照）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    /// 保存时去首尾空白；1～200 个 Unicode 标量
    pub title: String,
    /// 可空；最多 2,000 个标量；原样保存
    pub description: String,
    pub status: TaskStatus,
    /// 本地日历日期，可空；一个任务最多一个
    pub planned_date: Option<NaiveDate>,
    /// 完成时间（UTC 统一格式）；`status = done` 当且仅当非空
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// 非空 = 已移入回收站
    pub deleted_at: Option<String>,
}

/// 新建任务的输入（只要求标题；描述可省；计划日期可空）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTask {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub planned_date: Option<NaiveDate>,
}

/// 校验任务标题（5.1-1）：去首尾空白后必须 1～200 个 Unicode 标量。返回规范化后的标题。
pub fn validate_title(raw: &str) -> Result<String, FieldError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FieldError::required("title", "任务标题不能为空"));
    }
    check_len("title", "任务标题", trimmed, limits::TASK_TITLE_MAX)
}

/// 校验任务描述：最多 2,000 个标量，原样保存。
pub fn validate_description(raw: &str) -> Result<String, FieldError> {
    check_len("description", "任务描述", raw, limits::TASK_DESCRIPTION_MAX)
}

impl Task {
    /// 新建任务：`todo`、无完成时间；`created_at = updated_at = now`。校验失败不创建对象。
    pub fn new(id: impl Into<String>, input: &NewTask, now: &str) -> Result<Task, FieldError> {
        let title = validate_title(&input.title)?;
        let description = validate_description(&input.description)?;
        Ok(Task {
            id: id.into(),
            title,
            description,
            status: TaskStatus::Todo,
            planned_date: input.planned_date,
            completed_at: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
            deleted_at: None,
        })
    }

    /// 编辑标题与描述（显式保存）。校验失败时不改任何字段；内容确有变化才更新 `updated_at`。
    /// 返回是否发生了修改。
    pub fn edit(&mut self, title: &str, description: &str, now: &str) -> Result<bool, FieldError> {
        let title = validate_title(title)?;
        let description = validate_description(description)?;
        if self.title == title && self.description == description {
            return Ok(false);
        }
        self.title = title;
        self.description = description;
        self.updated_at = now.to_string();
        Ok(true)
    }

    /// 完成（5.1-4）：只写 `status` 与 `completed_at`，保留计划日期。已完成时不做任何事。
    /// 返回是否发生了修改。
    pub fn complete(&mut self, now: &str) -> bool {
        if self.status == TaskStatus::Done {
            return false;
        }
        self.status = TaskStatus::Done;
        self.completed_at = Some(now.to_string());
        self.updated_at = now.to_string();
        true
    }

    /// 重新打开（5.1-5）：清空完成时间，计划日期不变。未完成时不做任何事。
    /// 返回是否发生了修改。
    pub fn reopen(&mut self, now: &str) -> bool {
        if self.status == TaskStatus::Todo {
            return false;
        }
        self.status = TaskStatus::Todo;
        self.completed_at = None;
        self.updated_at = now.to_string();
        true
    }

    /// 改期（5.1-3）：修改的是同一个任务（同一个 `id`）。日期相同时不做任何事。
    /// 返回是否发生了修改。
    pub fn schedule(&mut self, date: NaiveDate, now: &str) -> bool {
        if self.planned_date == Some(date) {
            return false;
        }
        self.planned_date = Some(date);
        self.updated_at = now.to_string();
        true
    }

    /// 取消安排：清除计划日期。本来就是未安排时不做任何事。返回是否发生了修改。
    pub fn unschedule(&mut self, now: &str) -> bool {
        if self.planned_date.is_none() {
            return false;
        }
        self.planned_date = None;
        self.updated_at = now.to_string();
        true
    }

    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    pub fn is_done(&self) -> bool {
        self.status == TaskStatus::Done
    }
}
