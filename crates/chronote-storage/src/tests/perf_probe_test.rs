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
