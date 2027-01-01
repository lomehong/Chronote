//! AC-38 性能探针（手动运行）：在 release 优化构建下测快照重建与纯 SQLite 写事务的耗时分布。
//! 运行：cargo test --release -p chronote-storage --jobs 2 perf_probe -- --ignored --nocapture

use chrono::NaiveDate;

use super::{TestDb, NOW};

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
    let mut backups = Vec::new();
    for _ in 0..3 {
        let s = std::time::Instant::now();
        t.db.create_backup(&backup_path, NOW, "0.2.2")
            .expect("backup");
        backups.push(s.elapsed().as_secs_f64() * 1000.0);
    }
    println!("PERF backup_create_ms: {}", stats(&backups));

    let s = std::time::Instant::now();
    t.db.restore_backup(&backup_path, None, NOW, "0.2.2")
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
