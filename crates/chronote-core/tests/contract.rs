//! 契约夹具（技术方案 9.3）：Rust 侧的 serde 类型是唯一来源；这里把样例序列化到
//! `fixtures/contract/*.json`，前端 `ui/tests/unit/contract.test.mjs` 比对镜像类型。
//!
//! 修改了契约类型后：`UPDATE_FIXTURES=1 cargo test -p chronote-core --jobs 2 --test contract`。

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs;
use std::path::PathBuf;

use chronote_core::note::{Note, NoteRevision, NoteRevisionSummary};
use chronote_core::task::TaskStatus;
use chronote_core::trash;
use chronote_core::views::links::{view_note_links, view_task_links};
use chronote_core::views::notes::{excerpt_of, live_notes, NoteListRow, NoteSearchHit, NotesView};
use chronote_core::views::plan::{view_plan_day, view_plan_week};
use chronote_core::views::review::view_review;
use chronote_core::views::tasks::{view_tasks, StatusFilter, TaskQuery};
use chronote_core::views::today::view_today;
use chronote_core::views::trash::view_trash;
use chronote_core::workspace::Workspace;
use common::*;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("contract")
}

fn assert_fixture(name: &str, value: &serde_json::Value) {
    let dir = fixtures_dir();
    let path = dir.join(name);
    let actual = format!(
        "{}\n",
        serde_json::to_string_pretty(value).expect("序列化夹具")
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some() || !path.exists() {
        fs::create_dir_all(&dir).expect("创建 fixtures/contract");
        fs::write(&path, &actual).expect("写夹具");
        return;
    }
    let expected = fs::read_to_string(&path)
        .expect("读夹具")
        .replace("\r\n", "\n");
    assert_eq!(
        actual, expected,
        "契约夹具 {name} 与 Rust 类型不一致：改了契约类型就更新夹具（UPDATE_FIXTURES=1），并同步 ui/src/shared/contract.ts"
    );
}

/// 契约样例：覆盖今日三组、可见关联计数、回收站排除、无日期任务。
fn sample_workspace() -> Workspace {
    let mut n2 = mk_note(
        "n2",
        "在回收站的笔记",
        "2026-12-18T02:00:00.000Z",
        "2026-12-18T02:00:00.000Z",
    );
    trash::trash_note(&mut n2, "2026-12-20T04:00:00.000Z");
    let mut trashed = mk_open(
        "t_trashed",
        "已删的任务",
        Some(nd(2026, 12, 20)),
        "2026-12-18T02:00:00.000Z",
    );
    trash::trash_task(&mut trashed, "2026-12-20T04:00:00.000Z");
    ws(
        vec![
            mk_open(
                "t_due_1",
                "整理本周读书笔记",
                Some(nd(2026, 12, 20)),
                "2026-12-19T22:00:00.000Z",
            ),
            mk_open(
                "t_due_2",
                "给评审会准备提纲",
                Some(nd(2026, 12, 20)),
                "2026-12-20T00:00:00.000Z",
            ),
            mk_open(
                "t_carried",
                "续借图书馆的书",
                Some(nd(2026, 12, 18)),
                "2026-12-18T02:00:00.000Z",
            ),
            mk_done(
                "t_done_2",
                "回复邮件",
                Some(nd(2026, 12, 18)),
                "2026-12-18T02:00:00.000Z",
                "2026-12-20T00:15:00.000Z",
            ),
            mk_done(
                "t_done_1",
                "晨间散步",
                Some(nd(2026, 12, 20)),
                "2026-12-18T02:00:00.000Z",
                "2026-12-20T01:30:00.000Z",
            ),
            mk_open(
                "t_future",
                "下周的计划",
                Some(nd(2026, 12, 21)),
                "2026-12-20T00:00:00.000Z",
            ),
            mk_open("t_someday", "以后再说", None, "2026-12-20T00:00:00.000Z"),
            mk_done(
                "t_done_yesterday",
                "昨天完成的",
                Some(nd(2026, 12, 20)),
                "2026-12-18T02:00:00.000Z",
                "2026-12-19T15:30:00.000Z",
            ),
            trashed,
        ],
        vec![
            mk_note(
                "n1",
                "读书笔记",
                "2026-12-18T02:00:00.000Z",
                "2026-12-18T02:00:00.000Z",
            ),
            n2,
        ],
        vec![
            mk_link("t_due_1", "n1", "2026-12-19T22:00:00.000Z"),
            mk_link("t_carried", "n1", "2026-12-18T02:00:00.000Z"),
            mk_link("t_carried", "n2", "2026-12-18T02:00:00.000Z"),
        ],
    )
}

#[test]
fn contract_today_view() {
    let w = sample_workspace();
    let view = view_today(&w, &clock_1220());
    assert_eq!(row_ids(&view.due), vec!["t_due_1", "t_due_2"]);
    assert_eq!(row_ids(&view.carried), vec!["t_carried"]);
    assert_eq!(row_ids(&view.done), vec!["t_done_1", "t_done_2"]);
    assert_eq!(view.due[0].linked_notes, 1);
    assert_eq!(view.carried[0].linked_notes, 1, "回收站里的关联笔记不计入");
    assert_eq!(view.due[1].status, TaskStatus::Todo);
    assert!(view.due[1].completed_at.is_none());

    let value = serde_json::to_value(&view).expect("TodayView → JSON");
    assert_fixture("today_view.json", &value);
}

#[test]
fn contract_today_view_empty() {
    let view = view_today(&Workspace::default(), &clock_1220());
    let value = serde_json::to_value(&view).expect("TodayView → JSON");
    assert_fixture("today_view_empty.json", &value);
}

#[test]
fn contract_task() {
    let mut task = mk_open(
        "t_sample",
        "整理本周读书笔记",
        Some(nd(2026, 12, 20)),
        "2026-12-19T22:00:00.000Z",
    );
    task.description = "把第三章的要点抄下来\n并标注页码".to_string();
    let value = serde_json::to_value(&task).expect("Task → JSON");
    assert_fixture("task.json", &value);
}

#[test]
fn contract_workspace() {
    let workspace = sample_workspace();
    let value = serde_json::to_value(&workspace).expect("Workspace → JSON");
    assert_fixture("workspace.json", &value);
}

#[test]
fn contract_tasks_view() {
    let workspace = sample_workspace();
    let query = TaskQuery {
        status: StatusFilter::All,
        unscheduled: false,
        search: String::new(),
    };
    let view = view_tasks(&workspace, &query);
    assert_eq!((view.open_count, view.done_count), (5, 3));
    assert_eq!(
        row_ids(&view.rows),
        vec![
            "t_carried",
            "t_due_1",
            "t_due_2",
            "t_future",
            "t_someday",
            "t_done_1",
            "t_done_2",
            "t_done_yesterday",
        ],
        "全部：未完成在前（计划日期升序、无日期置后），已完成在后（完成时间倒序）"
    );
    let value = serde_json::to_value(&view).expect("TasksView → JSON");
    assert_fixture("tasks_view.json", &value);
}

#[test]
fn contract_task_query() {
    let query = TaskQuery {
        status: StatusFilter::Todo,
        unscheduled: true,
        search: " 读书 ".to_string(),
    };
    let value = serde_json::to_value(&query).expect("TaskQuery → JSON");
    assert_fixture("task_query.json", &value);
}

#[test]
fn contract_plan_day() {
    let workspace = sample_workspace();
    let view = view_plan_day(&workspace, nd(2026, 12, 20));
    assert_eq!(view.date, nd(2026, 12, 20));
    assert_eq!(row_ids(&view.open), vec!["t_due_1", "t_due_2"]);
    assert_eq!(
        row_ids(&view.done),
        vec!["t_done_1", "t_done_yesterday"],
        "已完成按完成时间倒序；完成于昨天但计划在 12-20 的任务仍留原计划日期（AC-11）"
    );
    assert_eq!(view.done[0].planned_date, Some(nd(2026, 12, 20)));
    let value = serde_json::to_value(&view).expect("PlanDay → JSON");
    assert_fixture("plan_day.json", &value);
}

#[test]
fn contract_plan_week() {
    let workspace = sample_workspace();
    let view = view_plan_week(&workspace, nd(2026, 12, 20));
    assert_eq!((view.start, view.end), (nd(2026, 12, 14), nd(2026, 12, 20)));
    assert_eq!(view.days.len(), 7);
    // 2026-12-14（周一）起：… 12-18（周五）、12-20（周日）
    assert_eq!(row_ids(&view.days[4].open), vec!["t_carried"]);
    assert_eq!(row_ids(&view.days[4].done), vec!["t_done_2"]);
    assert!(view.days[0].open.is_empty() && view.days[0].done.is_empty());
    assert_eq!(row_ids(&view.days[6].open), vec!["t_due_1", "t_due_2"]);
    assert_eq!(
        row_ids(&view.days[6].done),
        vec!["t_done_1", "t_done_yesterday"]
    );
    let value = serde_json::to_value(&view).expect("PlanWeek → JSON");
    assert_fixture("plan_week.json", &value);
}

#[test]
fn contract_note() {
    let note = Note::new(
        "n_sample",
        " 读书笔记 ",
        "# 第三章\n\n- 要点一\n- 要点二\n\n> 摘录：慢即是快。",
        "2026-12-18T02:00:00.000Z",
    )
    .expect("构造样例笔记");
    assert_eq!(note.title, "读书笔记", "标题保存时去首尾空白");
    assert_eq!(note.deleted_at, None);
    let value = serde_json::to_value(&note).expect("Note → JSON");
    assert_fixture("note.json", &value);
}

#[test]
fn contract_notes_view() {
    let workspace = sample_workspace();
    let ordered = live_notes(&workspace);
    assert_eq!(
        ordered.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec!["n1"],
        "只列未在回收站的笔记；回收站里的 n2 不进列表"
    );
    let rows: Vec<NoteListRow> = ordered
        .iter()
        .map(|n| {
            NoteListRow::from_parts(
                n,
                excerpt_of("把第三章的要点抄下来，并标注页码；周末前整理成一篇短评，发给读书会的朋友一起看看，顺便听听大家的意见。"),
            )
        })
        .collect();
    assert!(
        rows[0].excerpt.ends_with('…'),
        "超过 40 标量的摘录截断并加省略号"
    );
    let view = NotesView { rows };
    let value = serde_json::to_value(&view).expect("NotesView → JSON");
    assert_fixture("notes_view.json", &value);
}

#[test]
fn contract_note_search_hit() {
    let workspace = sample_workspace();
    let note = workspace
        .notes
        .iter()
        .find(|n| n.id == "n1")
        .expect("样例笔记 n1");
    let hit = NoteSearchHit {
        note: note.clone(),
        snippet: "…把第三章的要点抄下来，并标注页码…".to_string(),
    };
    let value = serde_json::to_value(&hit).expect("NoteSearchHit → JSON");
    assert_fixture("note_search_hit.json", &value);
}

#[test]
fn contract_trash_view() {
    let workspace = sample_workspace();
    let view = view_trash(&workspace);
    assert_eq!(
        view.tasks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["t_trashed"],
        "回收站任务：只列已移入回收站的任务"
    );
    assert_eq!(
        view.notes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec!["n2"],
        "回收站笔记：只列已移入回收站的笔记"
    );
    let value = serde_json::to_value(&view).expect("TrashView → JSON");
    assert_fixture("trash_view.json", &value);
}

#[test]
fn contract_review_view() {
    let workspace = sample_workspace();
    let view = view_review(
        &workspace,
        nd(2026, 12, 14),
        nd(2026, 12, 20),
        &clock_1220(),
    );
    assert_eq!(
        row_ids(&view.completed_tasks),
        vec!["t_done_1", "t_done_2", "t_done_yesterday"],
        "完成任务：完成日期倒序，组内完成时间倒序；回收站任务与已重新打开的不计入"
    );
    assert_eq!(
        note_ids(&view.created_notes),
        vec!["n1"],
        "新建笔记：范围内创建且不在回收站"
    );
    assert_eq!(
        row_ids(&view.pending_plans),
        vec!["t_carried", "t_due_1", "t_due_2"],
        "待继续计划：未完成、计划日期在范围内，按默认任务序"
    );
    assert_eq!(
        (
            view.summary.completed_tasks,
            view.summary.created_notes,
            view.summary.pending_plans
        ),
        (3, 1, 3),
        "摘要数字 = 三个列表条数"
    );
    let value = serde_json::to_value(&view).expect("ReviewView → JSON");
    assert_fixture("review_view.json", &value);
}

#[test]
fn contract_task_links_view() {
    let workspace = sample_workspace();
    let view = view_task_links(&workspace, "t_carried");
    assert_eq!(
        note_ids(&view.notes),
        vec!["n1"],
        "只列未在回收站的关联笔记"
    );
    assert_eq!(view.hidden_notes, 1, "n2 在回收站：隐藏关联计数 1");
    let value = serde_json::to_value(&view).expect("TaskLinksView → JSON");
    assert_fixture("task_links_view.json", &value);
}

#[test]
fn contract_note_links_view() {
    let workspace = sample_workspace();
    let view = view_note_links(&workspace, "n1");
    assert_eq!(
        view.tasks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["t_carried", "t_due_1"],
        "笔记关联条：未完成在前，按默认任务序（计划日期升序）"
    );
    assert_eq!(view.hidden_tasks, 0);
    let value = serde_json::to_value(&view).expect("NoteLinksView → JSON");
    assert_fixture("note_links_view.json", &value);
}

#[test]
fn contract_note_revision() {
    let revision = NoteRevision {
        id: "r_sample".to_string(),
        note_id: "n_sample".to_string(),
        title: "读书笔记".to_string(),
        body: "# 第三章\n\n- 要点一\n- 要点二".to_string(),
        created_at: "2026-12-18T02:00:00.000Z".to_string(),
    };
    let value = serde_json::to_value(&revision).expect("NoteRevision → JSON");
    assert_fixture("note_revision.json", &value);
}

#[test]
fn contract_note_revision_summary() {
    let summary = NoteRevisionSummary {
        id: "r_sample".to_string(),
        note_id: "n_sample".to_string(),
        title: "读书笔记".to_string(),
        created_at: "2026-12-18T02:00:00.000Z".to_string(),
        excerpt: excerpt_of("把第三章的要点抄下来，并标注页码；周末前整理成一篇短评，发给读书会的朋友一起看看，顺便听听大家的意见。"),
        chars: 1234,
    };
    assert!(
        summary.excerpt.ends_with('…'),
        "摘录超过 40 标量时截断并加省略号"
    );
    let value = serde_json::to_value(&summary).expect("NoteRevisionSummary → JSON");
    assert_fixture("note_revision_summary.json", &value);
}
