//! 性能测试种子数据（仅调试构建，技术方案 §10）：10,000 个任务、1,000 篇平均 5,000 字符的笔记。
//! 不进入发布构建（`#[cfg(debug_assertions)]`）；写入单事务，确定性生成便于复现测量。

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rusqlite::params;

use crate::db::in_tx;
use crate::error::StorageError;
use crate::Db;

const TASK_THEMES: [&str; 16] = [
    "整理项目文档",
    "回复客户邮件",
    "准备周会材料",
    "修复登录问题",
    "阅读设计规范",
    "采购办公用品",
    "撰写发布说明",
    "核对账单",
    "梳理需求清单",
    "跟进合作进度",
    "更新知识库",
    "复查测试用例",
    "安排下周计划",
    "整理会议纪要",
    "处理报销单据",
    "复盘发布流程",
];

const NOTE_THEMES: [&str; 12] = [
    "项目笔记",
    "会议纪要",
    "设计草稿",
    "阅读摘录",
    "灵感随记",
    "复盘记录",
    "需求整理",
    "流程说明",
    "问题排查",
    "学习笔记",
    "计划草稿",
    "资料汇编",
];

const NOTE_FILLER: &str =
    "这是一段用于性能测试的正文内容，包含搜索关键词：项目、会议、设计、复盘、计划。\n";

fn stamp(base: DateTime<Utc>, days_ago: i64, offset_secs: i64) -> String {
    (base - Duration::days(days_ago) - Duration::seconds(offset_secs))
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

fn offset_date(today: NaiveDate, delta_days: i64) -> NaiveDate {
    today
        .checked_add_signed(Duration::days(delta_days))
        .unwrap_or(today)
}

fn body_of(prefix: &str, target_chars: usize) -> String {
    let mut body = String::with_capacity(target_chars * 3);
    body.push_str(prefix);
    let mut remaining = target_chars.saturating_sub(prefix.chars().count());
    let filler_chars = NOTE_FILLER.chars().count();
    while remaining >= filler_chars {
        body.push_str(NOTE_FILLER);
        remaining -= filler_chars;
    }
    if remaining > 0 {
        body.extend(NOTE_FILLER.chars().take(remaining));
    }
    body
}

/// 种子结果的规模（调试命令返回给前端核对）。
pub struct SeedReport {
    pub tasks: usize,
    pub notes: usize,
    pub links: usize,
}

impl Db {
    /// 清空现有任务 / 笔记 / 关联后写入性能测试集（单事务）。仅调试构建提供。
    pub fn seed_perf_data(
        &mut self,
        task_count: usize,
        note_count: usize,
        now: &str,
        today: NaiveDate,
    ) -> Result<SeedReport, StorageError> {
        let base = DateTime::parse_from_rfc3339(now)
            .map(|d| d.with_timezone(&Utc))
            .map_err(|e| StorageError::Database(format!("种子数据基准时间无效：{e}")))?;
        let link_count = task_count.min(500);
        in_tx(&mut self.conn, |tx| {
            tx.execute("DELETE FROM task_note_links", [])?;
            tx.execute("DELETE FROM notes", [])?;
            tx.execute("DELETE FROM tasks", [])?;

            {
                let mut stmt = tx.prepare(
                    "INSERT INTO tasks (id, title, description, status, planned_date, completed_at, \
                     created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )?;
                for i in 0..task_count {
                    let id = format!("perf-task-{i:06}");
                    let title = format!("性能任务 {i:05} · {}", TASK_THEMES[i % TASK_THEMES.len()]);
                    let description = if i % 11 == 0 {
                        format!(
                            "第 {i} 个性能测试任务的说明，用于验证大量数据下的筛选、排序与显示。"
                        )
                    } else {
                        String::new()
                    };
                    let done = i % 5 == 0;
                    let status = if done { "done" } else { "todo" };
                    let completed_at = if done {
                        Some(stamp(base, (i % 8) as i64, (i % 3600) as i64))
                    } else {
                        None
                    };
                    let r = i % 100;
                    let planned_date: Option<String> = if r < 2 {
                        Some(today.format("%Y-%m-%d").to_string())
                    } else if r < 4 {
                        Some(
                            offset_date(today, -(1 + (i % 7) as i64))
                                .format("%Y-%m-%d")
                                .to_string(),
                        )
                    } else if r < 80 {
                        Some(
                            offset_date(today, 1 + (i % 120) as i64)
                                .format("%Y-%m-%d")
                                .to_string(),
                        )
                    } else {
                        None
                    };
                    let created_at = stamp(base, (i % 30) as i64, (i % 86400) as i64);
                    let updated_at = created_at.clone();
                    let deleted_at = if i % 37 == 0 {
                        Some(stamp(base, 1, (i % 600) as i64))
                    } else {
                        None
                    };
                    stmt.execute(params![
                        id,
                        title,
                        description,
                        status,
                        planned_date,
                        completed_at,
                        created_at,
                        updated_at,
                        deleted_at,
                    ])?;
                }
            }

            {
                let mut stmt = tx.prepare(
                    "INSERT INTO notes (id, title, body, created_at, updated_at, deleted_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;
                for i in 0..note_count {
                    let id = format!("perf-note-{i:06}");
                    let (title, body) = if i == 0 {
                        (
                            "长笔记 100k 性能测试".to_string(),
                            body_of("性能测试长笔记正文，包含检索词：长笔记检索词。\n", 100_000),
                        )
                    } else {
                        (
                            format!("性能笔记 {i:04} · {}", NOTE_THEMES[i % NOTE_THEMES.len()]),
                            body_of(&format!("性能测试笔记正文 编号{i:05}。\n"), 4_905),
                        )
                    };
                    let days_ago = (i % 90) as i64;
                    let created_at = stamp(base, days_ago, (i % 3600) as i64);
                    let updated_at = created_at.clone();
                    let deleted_at = if i > 0 && i % 40 == 0 {
                        Some(stamp(base, 0, (i % 300) as i64))
                    } else {
                        None
                    };
                    stmt.execute(params![id, title, body, created_at, updated_at, deleted_at])?;
                }
            }

            if task_count > 0 && note_count > 0 {
                let mut stmt = tx.prepare(
                    "INSERT INTO task_note_links (task_id, note_id, created_at) VALUES (?1, ?2, ?3)",
                )?;
                let link_time = base.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
                for i in 0..link_count {
                    let task_id = format!("perf-task-{i:06}");
                    let note_id = format!("perf-note-{:06}", (i * 3) % note_count);
                    stmt.execute(params![task_id, note_id, link_time])?;
                }
            }
            Ok(())
        })?;
        self.clear_note_excerpt_cache();
        self.clear_mentions_cache();
        self.clear_revision_summary_cache();

        Ok(SeedReport {
            tasks: task_count,
            notes: note_count,
            links: if task_count > 0 && note_count > 0 {
                link_count
            } else {
                0
            },
        })
    }
}
