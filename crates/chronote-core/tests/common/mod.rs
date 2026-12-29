#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chronote_core::clock::FixedClock;
use chronote_core::link::Link;
use chronote_core::note::{Note, NoteSummary};
use chronote_core::task::{Task, TaskStatus};
use chronote_core::workspace::Workspace;

/// 测试时区：东八区（UTC+8）。
pub const CST: i32 = 8 * 3600;

pub fn nd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

pub fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).single().unwrap()
}

/// 2026-12-20 10:00（东八区）的固定时钟。
pub fn clock_1220() -> FixedClock {
    FixedClock::from_local(2026, 12, 20, 10, 0, 0, CST).unwrap()
}

/// 构造一个任务；`completed` 与 `status` 由调用方保证一致。
pub fn mk_task(
    id: &str,
    title: &str,
    status: TaskStatus,
    planned: Option<NaiveDate>,
    created: &str,
    completed: Option<&str>,
) -> Task {
    Task {
        id: id.to_string(),
        title: title.to_string(),
        description: String::new(),
        status,
        planned_date: planned,
        completed_at: completed.map(str::to_string),
        created_at: created.to_string(),
        updated_at: created.to_string(),
        deleted_at: None,
    }
}

pub fn mk_open(id: &str, title: &str, planned: Option<NaiveDate>, created: &str) -> Task {
    mk_task(id, title, TaskStatus::Todo, planned, created, None)
}

pub fn mk_done(
    id: &str,
    title: &str,
    planned: Option<NaiveDate>,
    created: &str,
    completed: &str,
) -> Task {
    mk_task(
        id,
        title,
        TaskStatus::Done,
        planned,
        created,
        Some(completed),
    )
}

pub fn mk_note(id: &str, title: &str, created: &str, updated: &str) -> NoteSummary {
    Note {
        id: id.to_string(),
        title: title.to_string(),
        body: String::new(),
        created_at: created.to_string(),
        updated_at: updated.to_string(),
        deleted_at: None,
        notebook_id: String::new(),
        tags: Vec::new(),
    }
    .summary()
}

pub fn mk_link(task_id: &str, note_id: &str, created: &str) -> Link {
    Link {
        task_id: task_id.to_string(),
        note_id: note_id.to_string(),
        created_at: created.to_string(),
    }
}

pub fn ws(tasks: Vec<Task>, notes: Vec<NoteSummary>, links: Vec<Link>) -> Workspace {
    Workspace {
        tasks,
        notes,
        links,
        notebooks: Vec::new(),
        tags: Vec::new(),
    }
}

pub fn ids(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|t| t.id.as_str()).collect()
}

pub fn row_ids(rows: &[chronote_core::views::TaskRow]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

pub fn note_ids(notes: &[NoteSummary]) -> Vec<&str> {
    notes.iter().map(|n| n.id.as_str()).collect()
}
