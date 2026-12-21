//! 任务的存储操作（技术方案 5.2 事务边界）。每个写方法一个事务；失败不改任何行。

use chrono::NaiveDate;
use chronote_core::ids::new_id;
use chronote_core::task::{NewTask, Task, TaskStatus};
use chronote_core::trash;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::db::{in_tx, Db};
use crate::error::StorageError;

pub(crate) const TASK_COLS: &str =
    "id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at";

pub(crate) fn bad_column(msg: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, msg.into().into())
}

pub(crate) fn task_from_row(row: &Row<'_>) -> rusqlite::Result<Task> {
    let status_raw: String = row.get(3)?;
    let status = TaskStatus::parse(&status_raw)
        .ok_or_else(|| bad_column(format!("未知的任务状态：{status_raw}")))?;
    let planned_raw: Option<String> = row.get(4)?;
    let planned_date = match planned_raw {
        Some(s) => {
            Some(parse_iso_date(&s).ok_or_else(|| bad_column(format!("非法的计划日期 {s}")))?)
        }
        None => None,
    };
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        status,
        planned_date,
        completed_at: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        deleted_at: row.get(8)?,
    })
}

fn fmt_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// 严格解析 `YYYY-MM-DD`；用 `from_ymd_opt` 代替 `NaiveDate::parse_from_str`，
/// 避免每次装载快照时一万行都走通用格式解析（性能预算：快照重建 ≤ 20 ms）。
fn parse_iso_date(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let mut year = 0i32;
    for &c in &b[0..4] {
        if !c.is_ascii_digit() {
            return None;
        }
        year = year * 10 + i32::from(c - b'0');
    }
    let mut month = 0u32;
    for &c in &b[5..7] {
        if !c.is_ascii_digit() {
            return None;
        }
        month = month * 10 + u32::from(c - b'0');
    }
    let mut day = 0u32;
    for &c in &b[8..10] {
        if !c.is_ascii_digit() {
            return None;
        }
        day = day * 10 + u32::from(c - b'0');
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

pub(crate) fn find_task(conn: &Connection, id: &str) -> Result<Option<Task>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {TASK_COLS} FROM tasks WHERE id = ?1"),
            [id],
            task_from_row,
        )
        .optional()?)
}

/// 任务必须存在且不在回收站（编辑、完成、改期等正常操作只作用于工作区里的对象）。
pub(crate) fn require_live_task(conn: &Connection, id: &str) -> Result<Task, StorageError> {
    let task = find_task(conn, id)?.ok_or(StorageError::NotFound)?;
    if task.is_trashed() {
        return Err(StorageError::NotFound);
    }
    Ok(task)
}

/// 任务必须存在（回收站操作也允许：移入可重复调用，恢复 / 永久删除作用于回收站对象）。
pub(crate) fn require_task(conn: &Connection, id: &str) -> Result<Task, StorageError> {
    find_task(conn, id)?.ok_or(StorageError::NotFound)
}

pub(crate) fn insert_task_row(conn: &Connection, task: &Task) -> Result<(), StorageError> {
    let planned = task.planned_date.map(fmt_date);
    conn.execute(
        "INSERT INTO tasks (id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task.id.as_str(),
            task.title.as_str(),
            task.description.as_str(),
            task.status.as_str(),
            planned.as_deref(),
            task.completed_at.as_deref(),
            task.created_at.as_str(),
            task.updated_at.as_str(),
            task.deleted_at.as_deref(),
        ],
    )?;
    Ok(())
}

fn write_task_row(conn: &Connection, task: &Task) -> Result<(), StorageError> {
    let planned = task.planned_date.map(fmt_date);
    conn.execute(
        "UPDATE tasks SET title = ?2, description = ?3, status = ?4, planned_date = ?5, \
         completed_at = ?6, updated_at = ?7, deleted_at = ?8 WHERE id = ?1",
        params![
            task.id.as_str(),
            task.title.as_str(),
            task.description.as_str(),
            task.status.as_str(),
            planned.as_deref(),
            task.completed_at.as_deref(),
            task.updated_at.as_str(),
            task.deleted_at.as_deref(),
        ],
    )?;
    Ok(())
}

/// 任务写结果：任务对象 + 是否真的发生数据变化（P4：空转不重建快照）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSaveOutcome {
    pub task: Task,
    pub changed: bool,
}

impl Db {
    /// 新建任务：一行 INSERT；校验失败不创建对象（5.1-1）。
    pub fn create_task(&mut self, input: &NewTask, now: &str) -> Result<Task, StorageError> {
        let task = Task::new(new_id(), input, now)?;
        in_tx(&mut self.conn, |tx| {
            insert_task_row(tx, &task)?;
            Ok(task)
        })
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>, StorageError> {
        find_task(&self.conn, id)
    }

    /// 全部任务（含回收站），按创建时间、id 升序；快照装载用。
    pub fn list_tasks(&self) -> Result<Vec<Task>, StorageError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TASK_COLS} FROM tasks ORDER BY created_at, id"
        ))?;
        let mapped = stmt.query_map([], task_from_row)?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        Ok(out)
    }

    /// 改任务标题与描述：一行 UPDATE（确有变化时）。
    pub fn update_task(
        &mut self,
        id: &str,
        title: &str,
        description: &str,
        now: &str,
    ) -> Result<Task, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            if task.edit(title, description, now)? {
                write_task_row(tx, &task)?;
            }
            Ok(task)
        })
    }

    /// 完成（`done = true`）或重新打开（`done = false`）：一行 UPDATE。
    pub fn set_task_status(
        &mut self,
        id: &str,
        done: bool,
        now: &str,
    ) -> Result<Task, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            let changed = if done {
                task.complete(now)
            } else {
                task.reopen(now)
            };
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(task)
        })
    }

    /// 改期（`Some`）或取消安排（`None`）：一行 UPDATE，作用于同一个 `id`（5.1-3）。
    pub fn set_task_date(
        &mut self,
        id: &str,
        date: Option<NaiveDate>,
        now: &str,
    ) -> Result<Task, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            let changed = match date {
                Some(d) => task.schedule(d, now),
                None => task.unschedule(now),
            };
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(task)
        })
    }

    /// 移入回收站：只写 `deleted_at`，不删关系、不动 `updated_at`（技术方案 6）。
    pub fn trash_task(&mut self, id: &str, now: &str) -> Result<Task, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_task(tx, id)?;
            if trash::trash_task(&mut task, now) {
                write_task_row(tx, &task)?;
            }
            Ok(task)
        })
    }

    /// 从回收站恢复：只清 `deleted_at`。
    pub fn restore_task(&mut self, id: &str) -> Result<Task, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_task(tx, id)?;
            if trash::restore_task(&mut task) {
                write_task_row(tx, &task)?;
            }
            Ok(task)
        })
    }

    pub fn update_task_outcome(
        &mut self,
        id: &str,
        title: &str,
        description: &str,
        now: &str,
    ) -> Result<TaskSaveOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            let changed = task.edit(title, description, now)?;
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(TaskSaveOutcome { task, changed })
        })
    }

    pub fn set_task_status_outcome(
        &mut self,
        id: &str,
        done: bool,
        now: &str,
    ) -> Result<TaskSaveOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            let changed = if done {
                task.complete(now)
            } else {
                task.reopen(now)
            };
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(TaskSaveOutcome { task, changed })
        })
    }

    pub fn set_task_date_outcome(
        &mut self,
        id: &str,
        date: Option<NaiveDate>,
        now: &str,
    ) -> Result<TaskSaveOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_live_task(tx, id)?;
            let changed = match date {
                Some(d) => task.schedule(d, now),
                None => task.unschedule(now),
            };
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(TaskSaveOutcome { task, changed })
        })
    }

    pub fn trash_task_outcome(
        &mut self,
        id: &str,
        now: &str,
    ) -> Result<TaskSaveOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_task(tx, id)?;
            let changed = trash::trash_task(&mut task, now);
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(TaskSaveOutcome { task, changed })
        })
    }

    pub fn restore_task_outcome(&mut self, id: &str) -> Result<TaskSaveOutcome, StorageError> {
        in_tx(&mut self.conn, |tx| {
            let mut task = require_task(tx, id)?;
            let changed = trash::restore_task(&mut task);
            if changed {
                write_task_row(tx, &task)?;
            }
            Ok(TaskSaveOutcome { task, changed })
        })
    }

    /// 永久删除任务：只删该行；它的关联由外键级联删除，笔记保留（7.7）。
    pub fn purge_task(&mut self, id: &str) -> Result<(), StorageError> {
        in_tx(&mut self.conn, |tx| {
            let removed = tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
            if removed == 0 {
                return Err(StorageError::NotFound);
            }
            Ok(())
        })
    }
}
