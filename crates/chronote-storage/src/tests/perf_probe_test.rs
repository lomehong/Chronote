//! AC-38 性能探针（手动运行）：在 release 优化构建下测快照重建与纯 SQLite 写事务的耗时分布。
//! 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe -- --ignored --nocapture
//!
//! §36（系统性优化第二轮）的证据探针在同一文件末尾：正文扫描的几种后端、连接 PRAGMA、提及缓存失效、
//! 导出写盘、核心投影、C3 规模的备份 / 恢复。实验实现都在测试代码里，不改生产代码。

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{params_from_iter, Connection};

use chronote_core::clock::{Clock, SystemClock};
use chronote_core::note::NoteSummary;
use chronote_core::views::links::{MentionKind, NoteMention};
use chronote_core::views::notes::NoteSearchHit;
use chronote_core::views::overview::workspace_overview;
use chronote_core::views::plan::{view_plan_day, view_plan_week};
use chronote_core::views::review::{recent_seven_days, view_review};
use chronote_core::views::tasks::{view_tasks, StatusFilter, TaskQuery};
use chronote_core::views::today::view_today;

use super::{TempDir, TestDb, NOW};
use crate::error::StorageError;
use crate::links::{attach_tags_batch, escape_like, make_snippet};
use crate::mentions::excerpt_around;

fn p95(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((values.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(values.len() - 1);
    values[idx]
}

fn stats(samples: &[f64]) -> String {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    format!(
        "n={} min={:.2} median={:.2} p95={:.2} max={:.2}",
        sorted.len(),
        sorted[0],
        sorted[sorted.len() / 2],
        p95(samples.to_vec()),
        sorted[sorted.len() - 1]
    )
}

#[test]
#[ignore = "AC-38 性能探针：需 --ignored 手动运行（release）"]
fn perf_probe_snapshot_and_write() {
    let mut t = TestDb::new();
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    t.db.seed_perf_data(10_000, 1_000, NOW, today)
        .expect("种子");
    let ws = t.db.load_workspace().expect("快照");
    assert_eq!(
        (ws.tasks.len(), ws.notes.len(), ws.links.len()),
        (10_000, 1_000, 500)
    );

    let mut snap = Vec::new();
    for _ in 0..30 {
        let start = std::time::Instant::now();
        let w = t.db.load_workspace().expect("load");
        snap.push(start.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(w);
    }
    let mut writes = Vec::new();
    for i in 0..30 {
        let start = std::time::Instant::now();
        t.db.set_task_status("perf-task-000123", i % 2 == 0, NOW)
            .expect("write");
        writes.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    println!("PERF snapshot_load_ms: {}", stats(&snap));
    println!("PERF sqlite_write_only_ms: {}", stats(&writes));

    // 分解各查询耗时（30 次取中位数）
    let mut tasks_plain = Vec::new();
    let mut tasks_ordered = Vec::new();
    let mut notes_ordered = Vec::new();
    let mut links_q = Vec::new();
    for _ in 0..15 {
        let s0 = std::time::Instant::now();
        {
            let mut stmt = t.db.conn.prepare("SELECT id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at FROM tasks").expect("p");
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).expect("q");
            let n = rows.count();
            std::hint::black_box(n);
        }
        tasks_plain.push(s0.elapsed().as_secs_f64() * 1000.0);
        let s1 = std::time::Instant::now();
        {
            let mut stmt = t.db.conn.prepare("SELECT id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at FROM tasks ORDER BY created_at, id").expect("p");
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).expect("q");
            let n = rows.count();
            std::hint::black_box(n);
        }
        tasks_ordered.push(s1.elapsed().as_secs_f64() * 1000.0);
        let s2 = std::time::Instant::now();
        {
            let mut stmt = t.db.conn.prepare("SELECT id, title, created_at, updated_at, deleted_at FROM notes ORDER BY created_at, id").expect("p");
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).expect("q");
            let n = rows.count();
            std::hint::black_box(n);
        }
        notes_ordered.push(s2.elapsed().as_secs_f64() * 1000.0);
        let s3 = std::time::Instant::now();
        {
            let mut stmt = t.db.conn.prepare("SELECT task_id, note_id, created_at FROM task_note_links ORDER BY task_id, note_id").expect("p");
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).expect("q");
            let n = rows.count();
            std::hint::black_box(n);
        }
        links_q.push(s3.elapsed().as_secs_f64() * 1000.0);
    }
    println!("PERF q_tasks_plain_id_only: {}", stats(&tasks_plain));
    println!("PERF q_tasks_ordered_id_only: {}", stats(&tasks_ordered));
    println!("PERF q_notes_ordered_id_only: {}", stats(&notes_ordered));
    println!("PERF q_links_ordered: {}", stats(&links_q));

    let mut tasks_mapped = Vec::new();
    for _ in 0..15 {
        let s = std::time::Instant::now();
        let mut v = Vec::new();
        {
            let mut stmt = t.db.conn.prepare("SELECT id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at FROM tasks").expect("p");
            let rows = stmt.query_map([], crate::tasks::task_from_row).expect("q");
            for r in rows {
                v.push(r.expect("row"));
            }
        }
        std::hint::black_box(&v);
        tasks_mapped.push(s.elapsed().as_secs_f64() * 1000.0);
    }
    println!("PERF q_tasks_plain_mapped: {}", stats(&tasks_mapped));

    // 任务页内存搜索（core 纯投影）：一万条任务 + 关键字，30 次
    use chronote_core::views::tasks::{view_tasks, StatusFilter, TaskQuery};
    let query = TaskQuery {
        status: StatusFilter::All,
        unscheduled: false,
        search: "性能任务 00100".to_string(),
    };
    let mut searches = Vec::new();
    for _ in 0..30 {
        let s = std::time::Instant::now();
        let view = view_tasks(&ws, &query);
        searches.push(s.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(view.rows.len(), 1);
    }
    println!("PERF core_task_search_ms: {}", stats(&searches));
}

/// S13/P0 扩展探针：默认列表摘录、笔记搜索、长笔记保存、历史摘要与备份/恢复。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_notes -- --ignored --nocapture
#[test]
#[ignore = "P0 性能探针：需 --ignored 手动运行（release）"]
fn perf_probe_notes_history_backup() {
    let mut t = TestDb::new();
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    t.db.seed_perf_data(10_000, 1_000, NOW, today)
        .expect("种子");

    let mut excerpts = Vec::new();
    for _ in 0..30 {
        let s = std::time::Instant::now();
        let rows = t.db.list_note_excerpts().expect("excerpts");
        excerpts.push(s.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(rows);
    }
    println!("PERF note_excerpts_all_ms: {}", stats(&excerpts));

    let mut search_high = Vec::new();
    for _ in 0..15 {
        let s = std::time::Instant::now();
        let hits = t.db.search_notes("性能").expect("search");
        search_high.push(s.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(hits);
    }
    println!("PERF note_search_high_hit_ms: {}", stats(&search_high));

    let mut search_none = Vec::new();
    for _ in 0..15 {
        let s = std::time::Instant::now();
        let hits = t.db.search_notes("绝不存在的检索词").expect("search");
        search_none.push(s.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(hits);
    }
    println!("PERF note_search_no_hit_ms: {}", stats(&search_none));

    let long_note =
        t.db.get_note("perf-note-000000")
            .expect("note")
            .expect("long");
    // 留出追加空间，避免超过 100,000 标量上限；每次保存内容都不同。
    let mut body: String = long_note.body.chars().take(90_000).collect();
    let mut saves = Vec::new();
    for i in 0..20 {
        body.push_str(&format!("\n\n性能保存第 {i} 次追加的内容。"));
        let s = std::time::Instant::now();
        let outcome =
            t.db.update_note("perf-note-000000", "长笔记 100k 性能测试", &body, NOW)
                .expect("save");
        saves.push(s.elapsed().as_secs_f64() * 1000.0);
        assert!(outcome.changed);
    }
    println!("PERF note_save_long_ms: {}", stats(&saves));

    let mut history = Vec::new();
    for _ in 0..30 {
        let s = std::time::Instant::now();
        let rows =
            t.db.list_note_revisions("perf-note-000000")
                .expect("history");
        history.push(s.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(rows);
    }
    println!("PERF note_history_list_ms: {}", stats(&history));

    let backup_path = t.tmp.dir().join("perf-backup.json");
    let app_version = env!("CARGO_PKG_VERSION");
    let mut backups = Vec::new();
    for _ in 0..3 {
        let s = std::time::Instant::now();
        t.db.create_backup(&backup_path, NOW, app_version)
            .expect("backup");
        backups.push(s.elapsed().as_secs_f64() * 1000.0);
    }
    println!("PERF backup_create_ms: {}", stats(&backups));

    let s = std::time::Instant::now();
    t.db.restore_backup(&backup_path, None, NOW, app_version)
        .expect("restore");
    println!(
        "PERF backup_restore_ms: {:.2}",
        s.elapsed().as_secs_f64() * 1000.0
    );
}

/// P7 证据门控探针（技术方案 §25.5）：笔记 `LIKE` 搜索在 1,000 / 3,000 / 5,000 篇下的耗时分布，
/// 给「换成 FTS5」的触发条件一个明确的数字（预算：搜索 SQL p95 ≤ 100 ms，见 perf 报告）。
/// 两条路径都测：界面搜索 `search_notes`（为每个命中构造片段）与助手 `list_notes` 用的
/// `search_notes_limited(q, 50)`；查询取命中全部笔记的「性能」（种子的标题与正文都含）与命不中的词
/// （只剩扫描本身）。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_note_search -- --ignored --nocapture
#[test]
#[ignore = "P7 证据门控探针：需 --ignored 手动运行（release）"]
fn perf_probe_note_search_scaling() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    println!("note_search_scaling（10,000 任务；笔记约 5,000 字符 / 篇；每次查询的毫秒数）");
    for notes in [1_000usize, 3_000, 5_000] {
        let mut t = TestDb::new();
        t.db.seed_perf_data(10_000, notes, NOW, today)
            .expect("种子");
        let seeded = t.db.load_workspace().expect("快照").notes.len();
        for (label, query) in [("hit-all", "性能"), ("miss", "不存在的词组qxz")] {
            let mut full = Vec::new();
            for _ in 0..20 {
                let start = std::time::Instant::now();
                let hits = t.db.search_notes(query).expect("搜索");
                full.push(start.elapsed().as_secs_f64() * 1000.0);
                if label == "hit-all" {
                    assert!(!hits.is_empty());
                } else {
                    assert!(hits.is_empty());
                }
            }
            println!("notes={seeded} {label} search_notes: {}", stats(&full));
            let mut limited = Vec::new();
            for _ in 0..20 {
                let start = std::time::Instant::now();
                let (total, hits) = t.db.search_notes_limited(query, 50).expect("搜索");
                limited.push(start.elapsed().as_secs_f64() * 1000.0);
                assert!(hits.len() <= 50);
                if label == "hit-all" {
                    assert!(total > 0);
                } else {
                    assert_eq!(total, 0);
                }
            }
            println!(
                "notes={seeded} {label} search_notes_limited: {}",
                stats(&limited)
            );
        }
    }
}

/// §35 系统性优化的证据探针（手动运行）：笔记列表读取链路上的几个固定开销。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_notes_list -- --ignored --nocapture
#[test]
#[ignore = "§35 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_notes_list() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    let mut t = TestDb::new();
    t.db.seed_perf_data(1_000, 5_000, NOW, today).expect("种子");
    // 给一半笔记贴上 2 个标签（真实库常见：几百个标签、平均每篇 1–3 个）
    // 只要未在回收站的（note_tags_set 要求笔记不在回收站；种子里每 40 篇有 1 篇在回收站）
    let note_ids: Vec<String> = {
        let mut stmt =
            t.db.conn
                .prepare("SELECT id FROM notes WHERE deleted_at IS NULL")
                .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("rows");
        let mut out = Vec::new();
        for row in rows {
            out.push(row.expect("row"));
        }
        out
    };
    for (i, id) in note_ids.iter().enumerate() {
        if i % 2 != 0 {
            continue;
        }
        t.db.note_tags_set(
            id,
            &[format!("主题/{}", i % 40), format!("来源/{}", i % 12)],
            NOW,
        )
        .expect("打标签");
    }
    let live = note_ids.len();
    let all: usize =
        t.db.conn
            .query_row("SELECT count(*) FROM notes", [], |row| row.get::<_, i64>(0))
            .expect("count") as usize;
    println!("notes_list_overheads（notes={all}（活 {live}），活笔记一半带 2 个标签；毫秒）");

    let mut load = Vec::new();
    for _ in 0..30 {
        let start = std::time::Instant::now();
        let ws = t.db.load_workspace().expect("快照");
        load.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(ws.notes.len(), all);
    }
    println!("load_workspace: {}", stats(&load));

    let mut excerpts = Vec::new();
    for _ in 0..30 {
        let start = std::time::Instant::now();
        let n = t.db.list_note_excerpts().expect("摘录").len();
        excerpts.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(n, all);
    }
    println!("list_note_excerpts（缓存已热）: {}", stats(&excerpts));

    for (label, query, expect_at_least) in [
        ("hit-1", "编号04999", 1usize),
        ("hit-many", "性能测试笔记正文", 4_000),
    ] {
        let mut search = Vec::new();
        for _ in 0..20 {
            let start = std::time::Instant::now();
            let hits = t.db.search_notes(query).expect("搜索");
            search.push(start.elapsed().as_secs_f64() * 1000.0);
            assert!(hits.len() >= expect_at_least, "{label}: {}", hits.len());
            assert!(hits.iter().all(|h| h.note.id.starts_with("perf-note-")));
        }
        println!(
            "search_notes（{label}，命中 ≥ {expect_at_least}）: {}",
            stats(&search)
        );
    }

    // 未链接提及（§33）：笔记面板每次保存后都会重读 view_note_links。§35 前每次保存整表清空缓存，
    // 紧接着就是一次全库 LIKE 扫描；现在改自己（标题不变）时缓存保留。
    let target = &note_ids[0];
    let target_note = t.db.get_note(target).expect("目标").expect("目标存在");
    for id in note_ids.iter().take(201).skip(1) {
        let n = t.db.get_note(id).expect("来源").expect("来源存在");
        t.db.update_note(
            id,
            &n.title,
            &format!("提到「{}」：{}", target_note.title, n.body),
            NOW,
        )
        .expect("改成提及目标");
    }
    let start = std::time::Instant::now();
    let mentions = t.db.note_mentions(target).expect("提及");
    let cold = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(mentions.len(), 200, "200 篇提到目标");
    let mut own_saves = Vec::new();
    for i in 0..20 {
        let body = format!("{} 改第 {i} 次", target_note.body);
        t.db.update_note(target, &target_note.title, &body, NOW)
            .expect("保存目标自己");
        let start = std::time::Instant::now();
        let again = t.db.note_mentions(target).expect("提及");
        own_saves.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(again.len(), 200);
    }
    // 对照：改一篇**提到目标**的笔记（它在目标清单里）→ 目标缓存失效 → 下一次读重扫
    let source =
        t.db.get_note(&note_ids[1])
            .expect("来源")
            .expect("来源存在");
    t.db.update_note(
        &source.id,
        &source.title,
        &format!("{} 再改", source.body),
        NOW,
    )
    .expect("改来源");
    let start = std::time::Instant::now();
    assert_eq!(t.db.note_mentions(target).expect("提及").len(), 200);
    let rescan = start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "note_mentions（200 篇提到目标）: 首次扫描 {cold:.2} ms；改目标自己后再读（缓存保留）: {}；改来源后重扫: {rescan:.2} ms",
        stats(&own_saves)
    );
}

// ───────────────────────────── §36 证据探针 ─────────────────────────────
// 实验实现都在这里（测试代码），生产代码只放开了几个函数的可见性供对照。

/// 与 `perf_probe_notes_list` 同一份种子：`tasks` 任务 / 5,000 篇，活笔记一半带 2 个标签。返回活笔记 id。
fn seed_notes_with_tags(t: &mut TestDb, tasks: usize) -> Vec<String> {
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    t.db.seed_perf_data(tasks, 5_000, NOW, today).expect("种子");
    let note_ids: Vec<String> = {
        let mut stmt =
            t.db.conn
                .prepare("SELECT id FROM notes WHERE deleted_at IS NULL")
                .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("rows");
        let mut out = Vec::new();
        for row in rows {
            out.push(row.expect("row"));
        }
        out
    };
    for (i, id) in note_ids.iter().enumerate() {
        if i % 2 != 0 {
            continue;
        }
        t.db.note_tags_set(
            id,
            &[format!("主题/{}", i % 40), format!("来源/{}", i % 12)],
            NOW,
        )
        .expect("打标签");
    }
    note_ids
}

fn ms(s: std::time::Instant) -> f64 {
    s.elapsed().as_secs_f64() * 1000.0
}

/// 实验用的 Rust 侧匹配：直接用仓库现有的 `find_ascii_ci`（std，无新依赖）。
/// 矩阵探针的结论是匹配器无关成本（地板在把溢出页正文装进内存），所以不值得为它引 memchr。
fn find_ci(text: &str, needle: &str) -> Option<usize> {
    crate::links::find_ascii_ci(text, needle)
}

/// 借用某一列的文本（不拷贝）。
fn text_at<'a>(row: &'a rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<&'a str> {
    row.get_ref(idx)?.as_str().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// 旧实现（§36 前）：`count(*)` 与分页查询各扫一遍 LIKE。留在探针里当「改前」基线（差分预言机在 search_test.rs）。
fn legacy_limited_search(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<(usize, Vec<NoteSearchHit>), StorageError> {
    let q = chronote_core::search::normalize_query(query);
    if q.is_empty() {
        return Ok((0, Vec::new()));
    }
    let pattern = format!("%{}%", escape_like(q));
    let limit = limit.max(1);
    let tx = conn.unchecked_transaction()?;
    let total: i64 = tx.query_row(
        r#"SELECT count(*) FROM notes
         WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')"#,
        rusqlite::params![&pattern],
        |row| row.get(0),
    )?;
    let mut stmt = tx.prepare(
        r#"SELECT id, title, created_at, updated_at, body, notebook_id FROM notes
         WHERE deleted_at IS NULL AND (title LIKE ?1 ESCAPE '\' OR body LIKE ?1 ESCAPE '\')
         ORDER BY updated_at DESC, id DESC LIMIT ?2"#,
    )?;
    let mapped = stmt.query_map(rusqlite::params![&pattern, limit as i64], |row| {
        let summary = NoteSummary {
            id: row.get(0)?,
            title: row.get(1)?,
            created_at: row.get(2)?,
            updated_at: row.get(3)?,
            deleted_at: None,
            notebook_id: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            tags: Vec::new(),
        };
        let body: String = row.get(4)?;
        Ok((summary, body))
    })?;
    let mut hits = Vec::new();
    for row in mapped {
        let (note, body) = row?;
        let snippet = make_snippet(&body, q);
        hits.push(NoteSearchHit { note, snippet });
    }
    drop(stmt);
    attach_tags_batch(&tx, &mut hits)?;
    tx.commit()?;
    Ok((total.max(0) as usize, hits))
}

/// 旧实现（§36 前）：提及的 LIKE 粗筛 + 同一个 `str::find`。留在探针里当「改前」基线。
fn legacy_like_mentions(
    conn: &Connection,
    target_id: &str,
    target_title: &str,
    linked: &HashSet<String>,
) -> Result<Vec<NoteMention>, StorageError> {
    let title = target_title.trim();
    let pattern = format!("%{}%", escape_like(title));
    let mut stmt = conn.prepare(
        "SELECT id, body FROM notes WHERE deleted_at IS NULL AND id != ?2 AND body LIKE ?1 ESCAPE '\\'",
    )?;
    let rows = stmt.query_map(rusqlite::params![pattern, target_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let bracketed = format!("《{title}》");
    let mut out = Vec::new();
    for row in rows {
        let (id, body) = row?;
        if linked.contains(&id) {
            continue;
        }
        let (kind, at, hit_len) = if let Some(at) = body.find(&bracketed) {
            (MentionKind::Bracketed, at, bracketed.chars().count())
        } else if let Some(at) = body.find(title) {
            (MentionKind::Title, at, title.chars().count())
        } else {
            continue;
        };
        out.push(NoteMention {
            note_id: id,
            kind,
            excerpt: excerpt_around(&body, at, hit_len),
        });
    }
    Ok(out)
}

/// 实验实现：流式读全部活笔记、借用正文在 Rust 里匹配，只为命中构造摘要与片段（**被否决的备选**，见
/// `perf_probe_scan_matrix`：成本在把溢出页正文装进内存，匹配器换语言没有收益）。
/// `limit = None` 对应界面搜索（一遍流式、全部命中）；`Some(n)` 对应助手的限量搜索（第一遍只留摘要，
/// 排序取前 n 条后再按 id 取正文造片段，总数精确）。`borrow` = 借用正文而不拷贝。
fn rust_search(
    conn: &Connection,
    query: &str,
    limit: Option<usize>,
    borrow: bool,
) -> Result<(usize, Vec<NoteSearchHit>), StorageError> {
    let q = chronote_core::search::normalize_query(query);
    if q.is_empty() {
        return Ok((0, Vec::new()));
    }
    let single_pass = limit.is_none();
    // (updated_at, summary, snippet)
    let mut matched: Vec<(String, NoteSummary, String)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, title, created_at, updated_at, body, notebook_id FROM notes WHERE deleted_at IS NULL",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let title_owned: String;
            let body_owned: String;
            let (title, body): (&str, &str) = if borrow {
                (text_at(row, 1)?, text_at(row, 4)?)
            } else {
                title_owned = row.get(1)?;
                body_owned = row.get(4)?;
                (&title_owned, &body_owned)
            };
            if find_ci(title, q).is_none() && find_ci(body, q).is_none() {
                continue;
            }
            let summary = NoteSummary {
                id: row.get(0)?,
                title: title.to_owned(),
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                deleted_at: None,
                notebook_id: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                tags: Vec::new(),
            };
            let snippet = if single_pass {
                make_snippet(body, q)
            } else {
                String::new()
            };
            matched.push((summary.updated_at.clone(), summary, snippet));
        }
    }
    // 与 SQL 的 `ORDER BY updated_at DESC, id DESC` 一致（TEXT 的 BINARY 比较即逐字节）
    let cmp_desc = |a: &(String, NoteSummary, String), b: &(String, NoteSummary, String)| {
        b.0.cmp(&a.0).then_with(|| b.1.id.cmp(&a.1.id))
    };
    let total = matched.len();
    let take = limit.unwrap_or(usize::MAX).min(total);
    if take < total {
        matched.select_nth_unstable_by(take, cmp_desc);
        matched.truncate(take);
    }
    matched.sort_by(cmp_desc);
    if !single_pass {
        // 第二遍：只为要返回的这一页取正文造片段
        let mut bodies: HashMap<String, String> = HashMap::new();
        for chunk in matched.chunks(400) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!("SELECT id, body FROM notes WHERE id IN ({placeholders})");
            let mut stmt = conn.prepare(&sql)?;
            let ids: Vec<&str> = chunk.iter().map(|m| m.1.id.as_str()).collect();
            let rows = stmt.query_map(params_from_iter(ids.iter()), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, body) = row?;
                bodies.insert(id, body);
            }
        }
        for m in &mut matched {
            if let Some(body) = bodies.remove(&m.1.id) {
                m.2 = make_snippet(&body, q);
            }
        }
    }
    let mut hits: Vec<NoteSearchHit> = matched
        .into_iter()
        .map(|(_, note, snippet)| NoteSearchHit { note, snippet })
        .collect();
    attach_tags_batch(conn, &mut hits)?;
    Ok((total, hits))
}

/// 对照：`instr()` 代替 LIKE（字节精确）——只在查询不含 ASCII 字母时与现状等价，这里只看代价量级。
fn sql_instr_search(conn: &Connection, query: &str) -> Result<usize, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT count(*) FROM notes WHERE deleted_at IS NULL AND (instr(title, ?1) > 0 OR instr(body, ?1) > 0)",
    )?;
    Ok(stmt.query_row([query], |row| row.get::<_, i64>(0))?.max(0) as usize)
}

/// §36 证据探针：正文扫描的几种后端（搜索 / 限量搜索 / 提及）与提及缓存失效的固定开销。
/// 「旧·…」是 §36 之前的实现（留在本文件里当改前基线），「现状」是生产代码，Rust 流式是被否决的备选。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_scan_backends -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_scan_backends() {
    let mut t = TestDb::new();
    let note_ids = seed_notes_with_tags(&mut t, 1_000);
    println!("scan_backends（notes=5000，活笔记一半带 2 个标签；毫秒）");

    // ── 搜索：三种命中形态 ──
    for (label, q) in [
        ("hit-1", "编号04999"),
        ("hit-all", "性能测试笔记正文"),
        ("miss", "不存在的词组qxz"),
    ] {
        let sql_hits = t.db.search_notes(q).expect("sql");
        let mut sql = Vec::new();
        let mut rust_borrow = Vec::new();
        let mut rust_copy = Vec::new();
        for _ in 0..20 {
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.search_notes(q).expect("sql"));
            sql.push(ms(s));
            let s = std::time::Instant::now();
            let got = rust_search(&t.db.conn, q, None, true).expect("rust").1;
            rust_borrow.push(ms(s));
            assert_eq!(
                got, sql_hits,
                "Rust 流式（借用）与 SQL LIKE 结果不同：{label}"
            );
            let s = std::time::Instant::now();
            let got = rust_search(&t.db.conn, q, None, false).expect("rust").1;
            rust_copy.push(ms(s));
            assert_eq!(
                got, sql_hits,
                "Rust 流式（拷贝）与 SQL LIKE 结果不同：{label}"
            );
        }
        let mut instr = Vec::new();
        for _ in 0..20 {
            let s = std::time::Instant::now();
            let n = sql_instr_search(&t.db.conn, q).expect("instr");
            instr.push(ms(s));
            assert_eq!(n, sql_hits.len(), "instr 命中数");
        }
        println!(
            "search_notes（{label}，命中 {}）: SQL LIKE {} | Rust 流式·借用 {} | Rust 流式·拷贝 {} | instr(count) {}",
            sql_hits.len(),
            stats(&sql),
            stats(&rust_borrow),
            stats(&rust_copy),
            stats(&instr)
        );
    }

    // ── 限量搜索（助手）：旧实现双扫 vs 现状（窗口函数单遍）vs 被否决的 Rust 两遍 ──
    for (label, q) in [("hit-all", "性能测试笔记正文"), ("miss", "不存在的词组qxz")] {
        let expected = t.db.search_notes_limited(q, 50).expect("sql");
        let mut legacy = Vec::new();
        let mut current = Vec::new();
        let mut rust = Vec::new();
        for _ in 0..20 {
            let s = std::time::Instant::now();
            let got = legacy_limited_search(&t.db.conn, q, 50).expect("legacy");
            legacy.push(ms(s));
            assert_eq!(got, expected, "旧实现（双扫）与现状不同：{label}");
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.search_notes_limited(q, 50).expect("sql"));
            current.push(ms(s));
            let s = std::time::Instant::now();
            let got = rust_search(&t.db.conn, q, Some(50), true).expect("rust");
            rust.push(ms(s));
            assert_eq!(got, expected, "Rust 两遍与现状不同：{label}");
        }
        println!(
            "search_notes_limited（{label}，总数 {}）: 旧·双扫 {} | 现状·窗口 {} | Rust 两遍 {}",
            expected.0,
            stats(&legacy),
            stats(&current),
            stats(&rust)
        );
    }

    // ── 提及：200 篇提到目标 ──
    let (target, target_title, linked, expected) = setup_mentions(&mut t, &note_ids);
    let mut legacy = Vec::new();
    let mut current = Vec::new();
    for _ in 0..10 {
        let s = std::time::Instant::now();
        let got =
            legacy_like_mentions(&t.db.conn, &target, &target_title, &linked).expect("legacy");
        legacy.push(ms(s));
        assert_eq!(got, expected, "旧实现（LIKE 粗筛）与现状不同");
        t.db.clear_mentions_cache();
        let s = std::time::Instant::now();
        assert_eq!(t.db.note_mentions(&target).expect("提及"), expected);
        current.push(ms(s));
    }
    // 只看 SQL 这一侧的代价（不取正文、不做 Rust 判定）
    let mut like_sql = Vec::new();
    let mut stream_sql = Vec::new();
    for _ in 0..10 {
        let s = std::time::Instant::now();
        let n: i64 = t
            .db
            .conn
            .query_row(
                "SELECT count(*) FROM notes WHERE deleted_at IS NULL AND id != ?1 AND body LIKE ?2 ESCAPE '\\'",
                rusqlite::params![target.as_str(), format!("%{}%", escape_like(target_title.trim()))],
                |row| row.get(0),
            )
            .expect("like");
        like_sql.push(ms(s));
        std::hint::black_box(n);
        let s = std::time::Instant::now();
        let n: i64 =
            t.db.conn
                .query_row(
                    "SELECT count(*) FROM notes WHERE deleted_at IS NULL AND id != ?1",
                    [target.as_str()],
                    |row| row.get(0),
                )
                .expect("stream");
        stream_sql.push(ms(s));
        std::hint::black_box(n);
    }
    println!(
        "note_mentions（200 篇提到目标，冷）: 旧·LIKE 粗筛 {} | 现状·流式全扫 {}",
        stats(&legacy),
        stats(&current)
    );
    println!(
        "note_mentions 只算 SQL 侧: LIKE count {} | 不带 LIKE count {}",
        stats(&like_sql),
        stats(&stream_sql)
    );

    // ── 提及缓存失效：缓存里有 100 个目标时保存 10 万字笔记 ──
    let long_note =
        t.db.get_note("perf-note-000000")
            .expect("note")
            .expect("long");
    let mut body: String = long_note.body.chars().take(90_000).collect();
    let save = |t: &mut TestDb, body: &str| -> f64 {
        let s = std::time::Instant::now();
        t.db.update_note("perf-note-000000", &long_note.title, body, NOW)
            .expect("save");
        ms(s)
    };
    let mut empty_cache = Vec::new();
    for i in 0..10 {
        body.push_str(&format!("\n\n第 {i} 次。"));
        empty_cache.push(save(&mut t, &body));
    }
    for id in note_ids.iter().take(100) {
        t.db.note_mentions(id).expect("填缓存");
    }
    assert!(t.db.mentions_cache_len() >= 100);
    let mut full_cache = Vec::new();
    for i in 0..10 {
        body.push_str(&format!("\n\n第二轮 {i} 次。"));
        full_cache.push(save(&mut t, &body));
    }
    println!(
        "update_note（10 万字）: 缓存为空 {} | 提及缓存 100 个目标 {}",
        stats(&empty_cache),
        stats(&full_cache)
    );
}

/// 提及探针的数据：让 200 篇活笔记提到第一篇（裸标题），返回 (目标 id, 目标标题, 已链接来源, 预期结果)。
fn setup_mentions(
    t: &mut TestDb,
    note_ids: &[String],
) -> (String, String, HashSet<String>, Vec<NoteMention>) {
    let target = note_ids[0].clone();
    let target_note = t.db.get_note(&target).expect("目标").expect("目标存在");
    for id in note_ids.iter().take(201).skip(1) {
        let n = t.db.get_note(id).expect("来源").expect("来源存在");
        t.db.update_note(
            id,
            &n.title,
            &format!("提到「{}」：{}", target_note.title, n.body),
            NOW,
        )
        .expect("改成提及目标");
    }
    let linked: HashSet<String> = {
        let mut stmt =
            t.db.conn
                .prepare("SELECT from_note_id FROM note_links WHERE to_note_id = ?1")
                .expect("prepare");
        let rows = stmt
            .query_map([target.as_str()], |row| row.get::<_, String>(0))
            .expect("rows");
        let mut set = HashSet::new();
        for row in rows {
            set.insert(row.expect("row"));
        }
        set
    };
    t.db.clear_mentions_cache();
    let expected = t.db.note_mentions(&target).expect("提及");
    assert_eq!(expected.len(), 200);
    (target, target_note.title, linked, expected)
}

/// 只读地板：把全部活笔记正文从 SQLite 取出来（不做任何匹配），返回总字节数。
fn stream_bodies(conn: &Connection) -> Result<usize, StorageError> {
    let mut stmt = conn.prepare("SELECT body FROM notes WHERE deleted_at IS NULL")?;
    let mut rows = stmt.query([])?;
    let mut total = 0usize;
    while let Some(row) = rows.next()? {
        total += text_at(row, 0)?.len();
    }
    Ok(total)
}

/// 只打中位数与最小值（矩阵探针用，一行放得下）。
fn med(samples: &[f64]) -> String {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    format!("{:.1}/min {:.1}", sorted[sorted.len() / 2], sorted[0])
}

/// §36 证据探针：把 I/O 变量固定住（PRAGMA）之后再比正文扫描的后端——分开「读页」与「匹配」两项成本。
/// 每种配置先用 `stream_bodies` 扫一遍预热（OS 页缓存本就热；大页缓存靠这一遍把页装进 SQLite 页缓存）。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_scan_matrix -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_scan_matrix() {
    let mut t = TestDb::new();
    let note_ids = seed_notes_with_tags(&mut t, 1_000);
    let (target, target_title, linked, expected_mentions) = setup_mentions(&mut t, &note_ids);
    let configs: [(&str, i64, i64); 4] = [
        ("默认", -2_000, 0),
        ("mmap=256MB", -2_000, 268_435_456),
        ("cache=256MB", -262_144, 0),
        ("mmap+cache=256MB", -262_144, 268_435_456),
    ];
    let hit_1 = "编号04999";
    let miss = "不存在的词组qxz";
    let hit_all = "性能测试笔记正文";
    for (label, cache, mmap) in configs {
        t.db.conn
            .pragma_update(None, "cache_size", cache)
            .expect("cache");
        t.db.conn
            .pragma_update(None, "mmap_size", mmap)
            .expect("mmap");
        t.db.conn
            .execute_batch("PRAGMA shrink_memory")
            .expect("shrink");
        let bytes = stream_bodies(&t.db.conn).expect("warm");
        let mut line = format!("matrix[{label}] 正文 {:.0} MB:", bytes as f64 / 1e6);
        let mut v = Vec::new();
        for _ in 0..10 {
            let s = std::time::Instant::now();
            std::hint::black_box(stream_bodies(&t.db.conn).expect("stream"));
            v.push(ms(s));
        }
        line.push_str(&format!(" 只读正文 {}", med(&v)));
        for (kind, q) in [("hit-1", hit_1), ("miss", miss), ("hit-all", hit_all)] {
            let sql_hits = t.db.search_notes(q).expect("sql");
            let mut sql = Vec::new();
            let mut rust = Vec::new();
            for _ in 0..10 {
                let s = std::time::Instant::now();
                std::hint::black_box(t.db.search_notes(q).expect("sql"));
                sql.push(ms(s));
                let s = std::time::Instant::now();
                let got = rust_search(&t.db.conn, q, None, true).expect("rust").1;
                rust.push(ms(s));
                assert_eq!(got, sql_hits, "Rust 流式与 SQL LIKE 结果不同：{kind}");
            }
            line.push_str(&format!(" | {kind} SQL {} Rust {}", med(&sql), med(&rust)));
        }
        let expected = t.db.search_notes_limited(miss, 50).expect("sql");
        let mut legacy = Vec::new();
        let mut current = Vec::new();
        let mut rust = Vec::new();
        for _ in 0..10 {
            let s = std::time::Instant::now();
            assert_eq!(
                legacy_limited_search(&t.db.conn, miss, 50).expect("legacy"),
                expected
            );
            legacy.push(ms(s));
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.search_notes_limited(miss, 50).expect("sql"));
            current.push(ms(s));
            let s = std::time::Instant::now();
            assert_eq!(
                rust_search(&t.db.conn, miss, Some(50), true).expect("rust"),
                expected
            );
            rust.push(ms(s));
        }
        line.push_str(&format!(
            " | limited-miss 旧·双扫 {} 现状·窗口 {} Rust 两遍 {}",
            med(&legacy),
            med(&current),
            med(&rust)
        ));
        let mut legacy = Vec::new();
        let mut current = Vec::new();
        for _ in 0..5 {
            let s = std::time::Instant::now();
            assert_eq!(
                legacy_like_mentions(&t.db.conn, &target, &target_title, &linked).expect("legacy"),
                expected_mentions
            );
            legacy.push(ms(s));
            t.db.clear_mentions_cache();
            let s = std::time::Instant::now();
            assert_eq!(
                t.db.note_mentions(&target).expect("提及"),
                expected_mentions
            );
            current.push(ms(s));
        }
        line.push_str(&format!(
            " | mentions-cold 旧·LIKE {} 现状·流式 {}",
            med(&legacy),
            med(&current)
        ));
        println!("{line}");
    }
}

/// §36 证据探针：连接 PRAGMA（`cache_size` / `mmap_size`）对快照重建与搜索的影响。
/// 「冷页缓存」= 每次先 `PRAGMA shrink_memory` 丢掉 SQLite 页缓存再测，模拟「搜索刚扫过 25 MB 正文、
/// 把页缓存冲掉」之后的重建；「热」= 连续重建。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_pragmas -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_pragmas() {
    let mut t = TestDb::new();
    seed_notes_with_tags(&mut t, 1_000);
    println!("pragmas（notes=5000；毫秒）");
    let configs: [(&str, Option<i64>, Option<i64>); 5] = [
        ("打开时(生产)", None, None),
        ("默认", Some(-2_000), Some(0)),
        ("cache=64MB", Some(-65_536), Some(0)),
        ("mmap=256MB", Some(-2_000), Some(268_435_456)),
        ("两者", Some(-65_536), Some(268_435_456)),
    ];
    for (label, cache, mmap) in configs {
        if let Some(v) = cache {
            t.db.conn
                .pragma_update(None, "cache_size", v)
                .expect("cache");
        }
        if let Some(v) = mmap {
            t.db.conn.pragma_update(None, "mmap_size", v).expect("mmap");
        }
        let cache_now: i64 =
            t.db.conn
                .query_row("PRAGMA cache_size", [], |row| row.get(0))
                .expect("cache");
        let mmap_now: i64 =
            t.db.conn
                .query_row("PRAGMA mmap_size", [], |row| row.get(0))
                .expect("mmap");
        for _ in 0..5 {
            std::hint::black_box(t.db.load_workspace().expect("load"));
        }
        let mut hot = Vec::new();
        for _ in 0..30 {
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.load_workspace().expect("load"));
            hot.push(ms(s));
        }
        let mut cold = Vec::new();
        for _ in 0..15 {
            t.db.conn
                .execute_batch("PRAGMA shrink_memory")
                .expect("shrink");
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.load_workspace().expect("load"));
            cold.push(ms(s));
        }
        let mut search = Vec::new();
        for _ in 0..5 {
            t.db.conn
                .execute_batch("PRAGMA shrink_memory")
                .expect("shrink");
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.search_notes("编号04999").expect("search"));
            search.push(ms(s));
        }
        // 连续搜索（不清页缓存）：与 perf_probe_notes_list 的搜索循环同一口径
        let mut search_hot = Vec::new();
        for _ in 0..10 {
            let s = std::time::Instant::now();
            std::hint::black_box(t.db.search_notes("编号04999").expect("search"));
            search_hot.push(ms(s));
        }
        println!(
            "PRAGMA {label}（cache_size={cache_now} mmap_size={mmap_now}）: load_workspace 热 {} | 冷页缓存 {} | search hit-1 冷页缓存 {} | search hit-1 连续 {}",
            stats(&hot),
            stats(&cold),
            stats(&search),
            stats(&search_hot)
        );
    }
    // mmap 的上限：请求一个超大值，看 SQLite 夹到多少（编译期 SQLITE_MAX_MMAP_SIZE）
    t.db.conn
        .pragma_update(None, "cache_size", -2_000i64)
        .expect("cache");
    t.db.conn
        .pragma_update(None, "mmap_size", 4_294_967_296i64)
        .expect("mmap");
    let max_mmap: i64 =
        t.db.conn
            .query_row("PRAGMA mmap_size", [], |row| row.get(0))
            .expect("mmap");
    println!("PRAGMA mmap_size 请求 4294967296 → 实际 {max_mmap}");
    // 启动自检 `PRAGMA quick_check` 读遍每一页：默认读 vs mmap（主连接上切，独占锁下开不了第二条连接）
    for (label, mmap) in [("默认", 0i64), ("mmap", max_mmap)] {
        t.db.conn
            .pragma_update(None, "mmap_size", mmap)
            .expect("mmap");
        t.db.conn
            .execute_batch("PRAGMA shrink_memory")
            .expect("shrink");
        let mut v = Vec::new();
        for _ in 0..5 {
            let s = std::time::Instant::now();
            let mut stmt = t.db.conn.prepare("PRAGMA quick_check").expect("prepare");
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .expect("rows");
            for row in rows {
                assert_eq!(row.expect("row"), "ok");
            }
            v.push(ms(s));
        }
        let db_mb = std::fs::metadata(t.path()).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;
        println!("PRAGMA quick_check（{db_mb:.0} MB，{label}）: {}", med(&v));
    }
}

fn write_text_no_sync(target: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut out = std::fs::File::create(target)?;
    out.write_all(text.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

/// §36 证据探针：Markdown 导出每个文件一次 `sync_all` 的代价（导出全部笔记）。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_export_write -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_export_write() {
    let dir = TempDir::new();
    let text =
        "# 标题\n\n".to_string() + &"这是一段导出的正文，包含中文与 English 混排。\n\n".repeat(150);
    let n = 300;
    println!(
        "export_write（{n} 个约 {} 字节的文件；每文件毫秒）",
        text.len()
    );
    let mut with_sync = Vec::new();
    for i in 0..n {
        let path = dir.dir().join(format!("sync-{i:04}.md"));
        let s = std::time::Instant::now();
        crate::backup::write_text_atomic(&path, &text, "导出").expect("写");
        with_sync.push(ms(s));
    }
    let mut no_sync = Vec::new();
    for i in 0..n {
        let path = dir.dir().join(format!("nosync-{i:04}.md"));
        let s = std::time::Instant::now();
        write_text_no_sync(&path, &text).expect("写");
        no_sync.push(ms(s));
    }
    println!(
        "export_write: 现状（temp + sync_all + rename）合计 {:.0} ms {} | 不 sync 合计 {:.0} ms {}",
        with_sync.iter().sum::<f64>(),
        stats(&with_sync),
        no_sync.iter().sum::<f64>(),
        stats(&no_sync)
    );
}

/// §36 证据探针：核心投影在 1 万任务 / 5,000 篇快照上的耗时（此前从未单独量过）。
/// 放在存储 crate 的测试里是因为要用它的种子；被测函数都在 `chronote-core`。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_core_views -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_core_views() {
    let mut t = TestDb::new();
    seed_notes_with_tags(&mut t, 10_000);
    let ws = t.db.load_workspace().expect("快照");
    let clock = SystemClock;
    let today = clock.today_local();
    let (from, to) = recent_seven_days(today);
    let query = TaskQuery {
        status: StatusFilter::All,
        unscheduled: false,
        search: String::new(),
    };
    println!(
        "core_views（tasks={} notes={} links={}；系统时钟，毫秒）",
        ws.tasks.len(),
        ws.notes.len(),
        ws.links.len()
    );
    let run = |label: &str, f: &dyn Fn() -> usize| {
        for _ in 0..5 {
            std::hint::black_box(f());
        }
        let mut v = Vec::new();
        for _ in 0..30 {
            let s = std::time::Instant::now();
            std::hint::black_box(f());
            v.push(ms(s));
        }
        println!("core_views {label}: {}", stats(&v));
    };
    run("view_today", &|| view_today(&ws, &clock).done.len());
    run("view_review(7 天)", &|| {
        view_review(&ws, from, to, &clock).completed_tasks.len()
    });
    run("view_plan_day", &|| view_plan_day(&ws, today).open.len());
    run("view_plan_week", &|| view_plan_week(&ws, today).days.len());
    run("workspace_overview", &|| {
        workspace_overview(&ws, &clock).recent_notes.len()
    });
    run("view_tasks(全部)", &|| view_tasks(&ws, &query).rows.len());
}

/// §36 证据探针：C3 规模的备份与恢复；此前「未验」。
/// Plan 定义的 C3 是 1,000 篇 × 50 版，但按种子的正文长度（约 14 KB/篇）那是约 750 MB 的备份文件——
/// 超过 `MAX_BACKUP_BYTES`（256 MB，技术方案 7.3），**能写出却不能检查 / 恢复**（探针第一次跑就是这样失败的，
/// 见验收记录）。这里用能往返的最大规模：1,000 篇 × 15 版（约 220 MB）。历史版本在一个事务里批量写入
/// （Plan §4.2：C3 历史必须批量种子，不走几万次 `update_note`）。
/// 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe_c3_backup -- --ignored --nocapture
#[test]
#[ignore = "§36 证据探针：需 --ignored 手动运行（release）"]
fn perf_probe_c3_backup() {
    const REVISIONS_PER_NOTE: i64 = 15;
    let mut t = TestDb::new();
    let today = NaiveDate::from_ymd_opt(2026, 12, 20).expect("日期");
    t.db.seed_perf_data(1_000, 1_000, NOW, today).expect("种子");
    let notes: Vec<(String, String, String)> = {
        let mut stmt =
            t.db.conn
                .prepare("SELECT id, title, body FROM notes")
                .expect("prepare");
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("rows");
        let mut out = Vec::new();
        for row in rows {
            out.push(row.expect("row"));
        }
        out
    };
    let base = chrono::DateTime::parse_from_rfc3339(NOW).expect("时间");
    {
        let tx = t.db.conn.transaction().expect("tx");
        {
            let mut stmt = tx
                .prepare("INSERT INTO note_revisions (id, note_id, title, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)")
                .expect("prepare");
            for (id, title, body) in &notes {
                for k in 0..REVISIONS_PER_NOTE {
                    let created = (base - chrono::Duration::minutes(k))
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    stmt.execute(rusqlite::params![
                        format!("perf-rev-{id}-{k}"),
                        id,
                        title,
                        body,
                        created
                    ])
                    .expect("rev");
                }
            }
        }
        tx.commit().expect("commit");
    }
    let revisions: i64 =
        t.db.conn
            .query_row("SELECT count(*) FROM note_revisions", [], |row| row.get(0))
            .expect("count");
    let db_bytes = std::fs::metadata(t.path()).map(|m| m.len()).unwrap_or(0);
    let path = t.tmp.dir().join("c3-backup.json");
    let app_version = env!("CARGO_PKG_VERSION");
    let mut creates = Vec::new();
    for _ in 0..3 {
        let s = std::time::Instant::now();
        t.db.create_backup(&path, NOW, app_version).expect("backup");
        creates.push(ms(s));
    }
    let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    assert!(
        file_bytes <= crate::backup::MAX_BACKUP_BYTES,
        "探针规模超出可恢复上限（{} MB），调小 REVISIONS_PER_NOTE",
        file_bytes / 1_000_000
    );
    let s = std::time::Instant::now();
    let counts = crate::backup::inspect_backup(&path).expect("inspect");
    let inspect = ms(s);
    let s = std::time::Instant::now();
    t.db.restore_backup(&path, None, NOW, app_version)
        .expect("restore");
    let restore = ms(s);
    let restored: i64 =
        t.db.conn
            .query_row("SELECT count(*) FROM note_revisions", [], |row| row.get(0))
            .expect("count");
    assert_eq!(restored, revisions);
    println!(
        "c3_backup（notes={} revisions={}，db {:.1} MB，备份文件 {:.1} MB）: create {} | inspect {:.0} | restore {:.0}",
        notes.len(),
        revisions,
        db_bytes as f64 / 1e6,
        file_bytes as f64 / 1e6,
        stats(&creates),
        inspect,
        restore
    );
    std::hint::black_box(counts);
}
