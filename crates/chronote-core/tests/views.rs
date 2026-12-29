//! 五个投影的口径测试（技术方案 4.2～4.8、AC-03、05、08、11、12、24～29）。

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use chronote_core::note::NoteSummary;
use chronote_core::task::{Task, TaskStatus};
use chronote_core::trash;
use chronote_core::views::links::{view_note_links, view_task_links};
use chronote_core::views::notes::{excerpt_of, live_notes, NOTE_EXCERPT_MAX};
use chronote_core::views::plan::{view_plan_day, view_plan_week};
use chronote_core::views::review::{natural_week, recent_seven_days, view_review};
use chronote_core::views::tasks::{view_tasks, StatusFilter, TaskQuery};
use chronote_core::views::today::view_today;
use chronote_core::views::trash::{view_trash, TrashNoteRow, TrashTaskRow};
use chronote_core::views::TaskRow;
use chronote_core::workspace::Workspace;
use common::*;

// 东八区（UTC+8）下的本地时刻 ↔ UTC 文本。
const C_1219_0900: &str = "2026-12-19T01:00:00.000Z"; // 本地 12-19 09:00
const C_1218_1000: &str = "2026-12-18T02:00:00.000Z"; // 本地 12-18 10:00
const C_1220_0800: &str = "2026-12-20T00:00:00.000Z"; // 本地 12-20 08:00
const DONE_1220_0815: &str = "2026-12-20T00:15:00.000Z"; // 本地 12-20 08:15
const DONE_1220_0930: &str = "2026-12-20T01:30:00.000Z"; // 本地 12-20 09:30
const DONE_1219_2330: &str = "2026-12-19T15:30:00.000Z"; // 本地 12-19 23:30
const DONE_1214_0030: &str = "2026-12-13T16:30:00.000Z"; // 本地 12-14 00:30
const DONE_1213_2330: &str = "2026-12-13T15:30:00.000Z"; // 本地 12-13 23:30
const LATER: &str = "2026-12-20T04:00:00.000Z";

fn row_by<'a>(rows: &'a [TaskRow], id: &str) -> &'a TaskRow {
    rows.iter().find(|r| r.id == id).unwrap()
}

// ---------- 4.2 今日 ----------

fn today_workspace() -> Workspace {
    let mut n2 = mk_note("n2", "在回收站的笔记", C_1218_1000, C_1218_1000);
    trash::trash_note(&mut n2, LATER);
    let mut trashed_task = mk_open(
        "trashed_today",
        "已删任务",
        Some(nd(2026, 12, 20)),
        C_1218_1000,
    );
    trash::trash_task(&mut trashed_task, LATER);

    let tasks = vec![
        mk_open("due_a", "今日待办 A", Some(nd(2026, 12, 20)), C_1219_0900),
        mk_open("due_b", "今日待办 B", Some(nd(2026, 12, 20)), C_1220_0800),
        mk_open(
            "carried_2",
            "待续：12-10",
            Some(nd(2026, 12, 10)),
            C_1218_1000,
        ),
        mk_open(
            "carried_1",
            "待续：12-18",
            Some(nd(2026, 12, 18)),
            C_1219_0900,
        ),
        mk_open(
            "reopened",
            "重开的任务",
            Some(nd(2026, 12, 17)),
            C_1218_1000,
        ),
        mk_open("future", "明天", Some(nd(2026, 12, 21)), C_1220_0800),
        mk_open("someday", "未安排", None, C_1220_0800),
        mk_done(
            "done_today_early",
            "今日完成（早）",
            Some(nd(2026, 12, 20)),
            C_1219_0900,
            DONE_1220_0815,
        ),
        mk_done(
            "done_today_late",
            "今日完成（晚）",
            Some(nd(2026, 12, 19)),
            C_1218_1000,
            DONE_1220_0930,
        ),
        mk_done(
            "done_yesterday",
            "昨天完成的",
            Some(nd(2026, 12, 20)),
            C_1219_0900,
            DONE_1219_2330,
        ),
        trashed_task,
    ];
    let notes = vec![mk_note("n1", "笔记一", C_1218_1000, C_1218_1000), n2];
    let links = vec![
        mk_link("due_a", "n1", C_1219_0900),
        mk_link("due_a", "n2", C_1219_0900), // n2 在回收站 → 隐藏，不计入 linked_notes
        mk_link("carried_1", "n1", C_1219_0900),
        mk_link("done_today_late", "n1", C_1219_0900),
    ];
    ws(tasks, notes, links)
}

#[test]
fn today_three_groups_are_exclusive_and_exclude_trash() {
    let w = today_workspace();
    let v = view_today(&w, &clock_1220());
    assert_eq!(v.date, nd(2026, 12, 20));

    // 今日待办：未完成且日期 = 今天；同日按创建时间升序
    assert_eq!(row_ids(&v.due), vec!["due_a", "due_b"]);
    // 待续任务：未完成且日期 < 今天；计划日期升序（日期字段保持原样）
    assert_eq!(
        row_ids(&v.carried),
        vec!["carried_2", "reopened", "carried_1"]
    );
    assert_eq!(
        row_by(&v.carried, "carried_2").planned_date,
        Some(nd(2026, 12, 10))
    );
    // 今日已完成：完成时间的本地日期 = 今天；完成时间倒序
    assert_eq!(
        row_ids(&v.done),
        vec!["done_today_late", "done_today_early"]
    );

    // 无日期、明天、已删、昨天完成（即使计划日期是今天）都不进今日三组
    let all: Vec<&str> = v
        .due
        .iter()
        .chain(&v.carried)
        .chain(&v.done)
        .map(|r| r.id.as_str())
        .collect();
    for absent in ["future", "someday", "trashed_today", "done_yesterday"] {
        assert!(!all.contains(&absent), "{absent} 不应出现在今日三组");
    }
    // 三组互斥
    let mut sorted = all.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len());

    // 列表行带可见关联笔记数（不含回收站内的笔记）
    assert_eq!(row_by(&v.due, "due_a").linked_notes, 1);
    assert_eq!(row_by(&v.due, "due_b").linked_notes, 0);
    assert_eq!(row_by(&v.carried, "carried_1").linked_notes, 1);
    assert_eq!(row_by(&v.done, "done_today_late").linked_notes, 1);
}

#[test]
fn today_follows_injected_clock_not_wall_clock() {
    let w = today_workspace();
    // 同样的数据，换一个“今天”（2026-12-21）：昨日待办与待续都变成待续
    let c = chronote_core::clock::FixedClock::from_local(2026, 12, 21, 9, 0, 0, CST).unwrap();
    let v = view_today(&w, &c);
    assert_eq!(v.date, nd(2026, 12, 21));
    // 原“明天”的任务（12-21）成为今日待办
    assert_eq!(row_ids(&v.due), vec!["future"]);
    assert!(v.done.is_empty());
    assert_eq!(
        row_ids(&v.carried),
        vec!["carried_2", "reopened", "carried_1", "due_a", "due_b"]
    );
    assert!(
        !row_ids(&v.carried).contains(&"done_yesterday"),
        "已完成任务不进待续"
    );
}

#[test]
fn reopen_moves_task_from_done_to_carried_without_changing_date() {
    // AC-12 / 5.1-5：重新打开后 completed_at 为空，日期不变，日期早于今天则进待续任务
    let w = today_workspace();
    let mut tasks: Vec<Task> = w.tasks.clone();
    let mut reopened = tasks.iter().find(|t| t.id == "reopened").unwrap().clone();
    reopened.complete(DONE_1220_0930);
    // 先完成后：在今日已完成里
    let v1 = view_today(
        &Workspace {
            tasks: vec![reopened.clone()],
            ..Workspace::default()
        },
        &clock_1220(),
    );
    assert_eq!(row_ids(&v1.done), vec!["reopened"]);

    reopened.reopen(DONE_1220_0930);
    let v2 = view_today(
        &Workspace {
            tasks: vec![reopened.clone()],
            ..Workspace::default()
        },
        &clock_1220(),
    );
    assert!(v2.done.is_empty(), "重新打开后不再计入今日已完成");
    assert_eq!(row_ids(&v2.carried), vec!["reopened"]);
    assert_eq!(
        v2.carried[0].planned_date,
        Some(nd(2026, 12, 17)),
        "重新打开后计划日期不变"
    );
    assert_eq!(v2.carried[0].completed_at, None);
    // 原数据未被投影修改
    assert_eq!(tasks.iter().position(|t| t.id == "reopened"), Some(4));
    tasks.clear();
}

// ---------- 4.3 任务页 ----------

fn tasks_workspace() -> Workspace {
    let mut trashed = mk_open("trashed", "回收站里的", None, C_1218_1000);
    trash::trash_task(&mut trashed, LATER);
    let mut with_desc = mk_open(
        "o_desc",
        "标题里没有关键字",
        Some(nd(2026, 12, 22)),
        C_1220_0800,
    );
    with_desc.description = "描述里才有 rust 这个词".to_string();
    let mut unsched = mk_open("o_unscheduled", "未安排的事", None, C_1220_0800);
    unsched.description = "rust".to_string(); // 描述也参与搜索（§26.5）
    ws(
        vec![
            mk_open("o_today", "今天的任务", Some(nd(2026, 12, 20)), C_1219_0900),
            mk_open(
                "o_named",
                "写 Rust 周报",
                Some(nd(2026, 12, 21)),
                C_1218_1000,
            ),
            with_desc,
            unsched,
            mk_done("d_late", "晚完成", None, C_1218_1000, DONE_1220_0930),
            mk_done(
                "d_early",
                "早完成",
                Some(nd(2026, 12, 20)),
                C_1218_1000,
                DONE_1220_0815,
            ),
            trashed,
        ],
        vec![],
        vec![],
    )
}

#[test]
fn tasks_default_is_todo_sorted_and_counts_are_over_all_live() {
    let w = tasks_workspace();
    let v = view_tasks(&w, &TaskQuery::default());
    assert_eq!(v.open_count, 4, "未完成计数不含回收站");
    assert_eq!(v.done_count, 2, "已完成计数不含回收站");
    // 未完成：计划日期升序、无日期置后；同日按创建时间升序
    assert_eq!(
        row_ids(&v.rows),
        vec!["o_today", "o_named", "o_desc", "o_unscheduled"]
    );
    assert!(v.rows.iter().all(|r| r.status == TaskStatus::Todo));
}

#[test]
fn tasks_status_filters() {
    let w = tasks_workspace();
    let done = view_tasks(
        &w,
        &TaskQuery {
            status: StatusFilter::Done,
            ..TaskQuery::default()
        },
    );
    assert_eq!(
        row_ids(&done.rows),
        vec!["d_late", "d_early"],
        "已完成按完成时间倒序"
    );
    assert_eq!((done.open_count, done.done_count), (4, 2));

    let all = view_tasks(
        &w,
        &TaskQuery {
            status: StatusFilter::All,
            ..TaskQuery::default()
        },
    );
    assert_eq!(
        row_ids(&all.rows),
        vec![
            "o_today",
            "o_named",
            "o_desc",
            "o_unscheduled",
            "d_late",
            "d_early"
        ],
        "全部：未完成在前，已完成在后，各自按自己的顺序"
    );
    assert_eq!((all.open_count, all.done_count), (4, 2));
}

#[test]
fn tasks_unscheduled_and_search_intersect() {
    let w = tasks_workspace();
    let unsched = view_tasks(
        &w,
        &TaskQuery {
            unscheduled: true,
            ..TaskQuery::default()
        },
    );
    let ids: Vec<&str> = row_ids(&unsched.rows);
    assert_eq!(ids, vec!["o_unscheduled"], "默认未完成 ∩ 未安排");
    assert!(!ids.contains(&"o_today"));
    // 未安排 ∩ 全部：含无日期的已完成任务
    let unsched_all = view_tasks(
        &w,
        &TaskQuery {
            status: StatusFilter::All,
            unscheduled: true,
            ..TaskQuery::default()
        },
    );
    let all_ids = row_ids(&unsched_all.rows);
    assert!(all_ids.contains(&"o_unscheduled"));
    assert!(all_ids.contains(&"d_late"));
    assert_eq!(all_ids.len(), 2);

    // 搜索：标题或描述包含关键字（技术方案 §26.5），ASCII 不区分大小写；首尾空白归一
    let search = view_tasks(
        &w,
        &TaskQuery {
            search: "  rust ".to_string(),
            ..TaskQuery::default()
        },
    );
    let mut ids = row_ids(&search.rows);
    ids.sort_unstable();
    assert_eq!(
        ids,
        vec!["o_desc", "o_named", "o_unscheduled"],
        "标题命中（o_named）与描述命中（o_desc、o_unscheduled）都算"
    );
    assert_eq!(
        (search.open_count, search.done_count),
        (4, 2),
        "搜索不改变计数"
    );
    // 只出现在描述里的词也能搜到
    let only_desc = view_tasks(
        &w,
        &TaskQuery {
            search: "描述里".to_string(),
            ..TaskQuery::default()
        },
    );
    assert_eq!(row_ids(&only_desc.rows), vec!["o_desc"], "描述里的词");

    // 三个条件取交集：未安排 ∩ 搜索 rust → 只剩 o_unscheduled（它的命中来自描述）
    let both = view_tasks(
        &w,
        &TaskQuery {
            unscheduled: true,
            search: "rust".to_string(),
            ..TaskQuery::default()
        },
    );
    assert_eq!(row_ids(&both.rows), vec!["o_unscheduled"]);

    // 已完成 ∩ 搜索 rust → 空
    let done_search = view_tasks(
        &w,
        &TaskQuery {
            status: StatusFilter::Done,
            search: "RUST".to_string(),
            ..TaskQuery::default()
        },
    );
    assert!(done_search.rows.is_empty());

    // AC-05：清空条件后列表与数据不变
    let before = w.clone();
    let again = view_tasks(&w, &TaskQuery::default());
    assert_eq!(again, view_tasks(&w, &TaskQuery::default()));
    assert_eq!(w, before, "筛选与搜索不修改快照");
    assert_eq!(again.rows.len(), 4);
}

// ---------- 4.4 计划 ----------

fn plan_workspace() -> Workspace {
    let mut trashed = mk_open("p_trashed", "已删", Some(nd(2026, 12, 20)), C_1218_1000);
    trash::trash_task(&mut trashed, LATER);
    ws(
        vec![
            mk_open("p1", "周日待办", Some(nd(2026, 12, 20)), C_1219_0900),
            mk_open(
                "p4",
                "周日待办（晚建）",
                Some(nd(2026, 12, 20)),
                C_1220_0800,
            ),
            // 计划 12-15、在 12-16 完成：仍留在 12-15（6.4）
            mk_done(
                "p2",
                "跨日完成",
                Some(nd(2026, 12, 15)),
                C_1218_1000,
                "2026-12-16T02:00:00.000Z",
            ),
            mk_open("p3", "下周一", Some(nd(2026, 12, 21)), C_1218_1000),
            mk_open("p_none", "未安排", None, C_1218_1000),
            trashed,
        ],
        vec![],
        vec![],
    )
}

#[test]
fn plan_day_groups_by_planned_date_and_status() {
    let w = plan_workspace();
    let d20 = view_plan_day(&w, nd(2026, 12, 20));
    assert_eq!(d20.date, nd(2026, 12, 20));
    assert_eq!(
        row_ids(&d20.open),
        vec!["p1", "p4"],
        "未完成：同日按创建时间升序"
    );
    assert!(d20.done.is_empty());

    // 12-15：p2 虽在 12-16 完成，仍按原计划日期展示在已完成组（AC-11）
    let d15 = view_plan_day(&w, nd(2026, 12, 15));
    assert!(d15.open.is_empty());
    assert_eq!(row_ids(&d15.done), vec!["p2"]);
    assert_eq!(d15.done[0].planned_date, Some(nd(2026, 12, 15)));
    assert_eq!(
        d15.done[0].completed_at.as_deref(),
        Some("2026-12-16T02:00:00.000Z")
    );

    // 12-16：p2 不改期、不复制，不出现在完成那天
    assert!(view_plan_day(&w, nd(2026, 12, 16)).done.is_empty());

    // 空的一天
    let d17 = view_plan_day(&w, nd(2026, 12, 17));
    assert!(d17.open.is_empty() && d17.done.is_empty());
}

#[test]
fn plan_week_is_monday_through_sunday_and_keeps_original_dates() {
    let w = plan_workspace();
    // 2026-12-20 是周日 → 所在周 12-14（周一）～12-20（周日）
    let week = view_plan_week(&w, nd(2026, 12, 20));
    assert_eq!(week.start, nd(2026, 12, 14));
    assert_eq!(week.end, nd(2026, 12, 20));
    assert_eq!(week.days.len(), 7);
    let dates: Vec<_> = week.days.iter().map(|d| d.date).collect();
    assert_eq!(
        dates,
        (14..=20).map(|d| nd(2026, 12, d)).collect::<Vec<_>>()
    );

    let day = |d: u32| {
        week.days
            .iter()
            .find(|x| x.date == nd(2026, 12, d))
            .unwrap()
    };
    assert_eq!(row_ids(&day(20).open), vec!["p1", "p4"]);
    assert_eq!(
        row_ids(&day(15).done),
        vec!["p2"],
        "跨日完成仍归原计划日期（AC-11）"
    );
    assert!(day(16).done.is_empty());
    // 下周的、未安排的、回收站的都不进本周
    let all: Vec<&str> = week
        .days
        .iter()
        .flat_map(|d| d.open.iter().chain(&d.done))
        .map(|r| r.id.as_str())
        .collect();
    for absent in ["p3", "p_none", "p_trashed"] {
        assert!(!all.contains(&absent), "{absent} 不应出现在本周");
    }

    // 同一天作为周内任一日期进入，结果一致
    let week2 = view_plan_week(&w, nd(2026, 12, 16));
    assert_eq!(week2, week);

    // 下一周从 12-21（周一）开始
    let next = view_plan_week(&w, nd(2026, 12, 21));
    assert_eq!(next.start, nd(2026, 12, 21));
    assert_eq!(next.end, nd(2026, 12, 27));
    assert_eq!(row_ids(&next.days[0].open), vec!["p3"]);
}

// ---------- 4.5 回顾 ----------

fn review_workspace() -> Workspace {
    let mut reopened = mk_task(
        "reopened_in_range",
        "重新打开的",
        TaskStatus::Done,
        Some(nd(2026, 12, 16)),
        C_1218_1000,
        Some(DONE_1220_0930),
    );
    assert!(reopened.reopen(LATER));
    let mut trashed_done = mk_done(
        "trashed_done",
        "已删的完成",
        Some(nd(2026, 12, 18)),
        C_1218_1000,
        C_1220_0800,
    );
    trash::trash_task(&mut trashed_done, LATER);
    let mut trashed_note = mk_note("n_trashed", "已删笔记", C_1220_0800, C_1220_0800);
    trash::trash_note(&mut trashed_note, LATER);

    ws(
        vec![
            mk_done(
                "r1",
                "今天 09:30 完成",
                Some(nd(2026, 12, 18)),
                C_1218_1000,
                DONE_1220_0930,
            ),
            mk_done(
                "r2",
                "今天 08:15 完成",
                Some(nd(2026, 12, 20)),
                C_1218_1000,
                DONE_1220_0815,
            ),
            mk_done(
                "r3",
                "昨天 23:30 完成",
                Some(nd(2026, 12, 19)),
                C_1218_1000,
                DONE_1219_2330,
            ),
            mk_done(
                "r4",
                "14 日 00:30 完成",
                Some(nd(2026, 12, 14)),
                C_1218_1000,
                DONE_1214_0030,
            ),
            mk_done(
                "r5",
                "13 日 23:30 完成（范围外）",
                Some(nd(2026, 12, 13)),
                C_1218_1000,
                DONE_1213_2330,
            ),
            reopened,
            mk_open(
                "p_1220",
                "待继续 12-20",
                Some(nd(2026, 12, 20)),
                C_1219_0900,
            ),
            mk_open(
                "p_1215",
                "待继续 12-15",
                Some(nd(2026, 12, 15)),
                C_1218_1000,
            ),
            mk_open(
                "p_1218",
                "待继续 12-18",
                Some(nd(2026, 12, 18)),
                C_1219_0900,
            ),
            mk_open(
                "p_1221",
                "待继续 12-21（范围外）",
                Some(nd(2026, 12, 21)),
                C_1219_0900,
            ),
            mk_open("p_none", "无日期", None, C_1219_0900),
            trashed_done,
        ],
        vec![
            mk_note("n_in", "范围内新建", DONE_1220_0815, DONE_1220_0815),
            mk_note(
                "n_in2",
                "15 日新建",
                "2026-12-14T16:30:00.000Z",
                "2026-12-14T16:30:00.000Z",
            ),
            // 范围外创建、范围内修改：不计入新建（AC-26）
            mk_note("n_old_edited", "旧的", DONE_1213_2330, C_1220_0800),
            trashed_note,
        ],
        vec![],
    )
}

#[test]
fn review_lists_and_summary_agree() {
    let w = review_workspace();
    let (from, to) = (nd(2026, 12, 14), nd(2026, 12, 20));
    let v = view_review(&w, from, to, &clock_1220());
    assert_eq!((v.from, v.to), (from, to));

    // 完成任务：本地完成日期在范围内；按完成日期分组倒序，组内完成时间倒序
    assert_eq!(row_ids(&v.completed_tasks), vec!["r1", "r2", "r3", "r4"]);
    // 新建笔记：创建时间在范围内；创建时间倒序
    assert_eq!(note_ids(&v.created_notes), vec!["n_in", "n_in2"]);
    // 待继续计划：未完成且计划日期在范围内；计划日期升序。
    // 重新打开的任务回到未完成、计划日期 12-16 未变 → 计入待继续计划，但不再计入完成（AC-25）。
    assert_eq!(
        row_ids(&v.pending_plans),
        vec!["p_1215", "reopened_in_range", "p_1218", "p_1220"]
    );

    // 三个数字 = 三个列表长度（同一函数产出）
    assert_eq!(v.summary.completed_tasks, v.completed_tasks.len());
    assert_eq!(v.summary.created_notes, v.created_notes.len());
    assert_eq!(v.summary.pending_plans, v.pending_plans.len());
    assert_eq!(
        v.summary,
        chronote_core::views::review::ReviewSummary {
            completed_tasks: 4,
            created_notes: 2,
            pending_plans: 4,
        }
    );

    // 范围外、已删、重新打开、范围外创建范围内修改的都不计入
    let completed_ids = row_ids(&v.completed_tasks);
    for absent in ["r5", "reopened_in_range", "trashed_done", "p_1220"] {
        assert!(!completed_ids.contains(&absent), "{absent} 不应计入完成");
    }
    let created_ids = note_ids(&v.created_notes);
    for absent in ["n_old_edited", "n_trashed"] {
        assert!(!created_ids.contains(&absent), "{absent} 不应计入新建");
    }
    let pending_ids = row_ids(&v.pending_plans);
    for absent in ["p_1221", "p_none", "trashed_done", "r1"] {
        assert!(!pending_ids.contains(&absent), "{absent} 不应计入待继续");
    }
}

#[test]
fn review_reschedule_out_of_range_removes_without_copy() {
    // AC-27：改期到范围外 → 移出待继续计划，无副本、任务总数不变
    let w = review_workspace();
    let mut tasks = w.tasks.clone();
    let idx = tasks.iter().position(|t| t.id == "p_1220").unwrap();
    assert!(tasks[idx].schedule(nd(2026, 12, 24), LATER));
    let w2 = Workspace { tasks, ..w.clone() };
    let v = view_review(&w2, nd(2026, 12, 14), nd(2026, 12, 20), &clock_1220());
    assert_eq!(
        row_ids(&v.pending_plans),
        vec!["p_1215", "reopened_in_range", "p_1218"]
    );
    assert_eq!(v.summary.pending_plans, 3);
    assert_eq!(w2.tasks.len(), w.tasks.len(), "改期不复制任务");
    assert_eq!(w2.tasks.iter().filter(|t| t.id == "p_1220").count(), 1);
    assert_eq!(w2.tasks[idx].planned_date, Some(nd(2026, 12, 24)));
}

#[test]
fn review_ranges() {
    let today = nd(2026, 12, 20);
    assert_eq!(
        recent_seven_days(today),
        (nd(2026, 12, 14), nd(2026, 12, 20))
    );
    assert_eq!(
        recent_seven_days(nd(2026, 12, 16)),
        (nd(2026, 12, 10), nd(2026, 12, 16))
    );
    assert_eq!(natural_week(today), (nd(2026, 12, 14), nd(2026, 12, 20)));
    assert_eq!(
        natural_week(nd(2026, 12, 16)),
        (nd(2026, 12, 14), nd(2026, 12, 20))
    );
    assert_eq!(
        natural_week(nd(2026, 12, 14)),
        (nd(2026, 12, 14), nd(2026, 12, 20))
    );
    assert_eq!(
        natural_week(nd(2026, 12, 21)),
        (nd(2026, 12, 21), nd(2026, 12, 27))
    );

    // from > to：范围为空
    let w = review_workspace();
    let empty = view_review(&w, nd(2026, 12, 20), nd(2026, 12, 14), &clock_1220());
    assert!(empty.completed_tasks.is_empty());
    assert!(empty.created_notes.is_empty());
    assert!(empty.pending_plans.is_empty());
    assert_eq!(empty.summary.pending_plans, 0);
}

// ---------- 4.8 / 回收站视图 ----------

#[test]
fn trash_view_lists_trashed_objects_newest_first() {
    let mut t1 = mk_open("t1", "先删的任务", None, C_1218_1000);
    let mut t2 = mk_open("t2", "后删的任务", None, C_1218_1000);
    let mut n1 = NoteSummary {
        id: "n1".to_string(),
        title: String::new(),
        created_at: C_1218_1000.to_string(),
        updated_at: C_1218_1000.to_string(),
        deleted_at: None,
        notebook_id: String::new(),
        tags: Vec::new(),
    };
    trash::trash_task(&mut t1, "2026-12-20T01:00:00.000Z");
    trash::trash_task(&mut t2, "2026-12-20T03:00:00.000Z");
    trash::trash_note(&mut n1, "2026-12-20T02:00:00.000Z");
    let w = ws(
        vec![t1, t2, mk_open("live", "还在的", None, C_1218_1000)],
        vec![
            n1,
            mk_note("n_live", "还在的笔记", C_1218_1000, C_1218_1000),
        ],
        vec![],
    );
    let v = view_trash(&w);
    assert_eq!(
        v.tasks,
        vec![
            TrashTaskRow {
                id: "t2".to_string(),
                title: "后删的任务".to_string(),
                deleted_at: "2026-12-20T03:00:00.000Z".to_string(),
            },
            TrashTaskRow {
                id: "t1".to_string(),
                title: "先删的任务".to_string(),
                deleted_at: "2026-12-20T01:00:00.000Z".to_string(),
            },
        ]
    );
    assert_eq!(
        v.notes,
        vec![TrashNoteRow {
            id: "n1".to_string(),
            title: "未命名笔记".to_string(),
            deleted_at: "2026-12-20T02:00:00.000Z".to_string(),
        }],
        "空标题笔记在回收站里显示“未命名笔记”"
    );
}

// ---------- 笔记列表（4.6、4.7） ----------

#[test]
fn live_notes_excludes_trash_and_orders_by_updated_desc() {
    let mut trashed = mk_note("n_trash", "已删", C_1218_1000, LATER);
    trashed.deleted_at = Some(LATER.to_string());
    let same_a = mk_note("n_a", "早建晚改", C_1218_1000, LATER);
    let same_b = mk_note("n_z", "同时间", C_1218_1000, LATER);
    let older = mk_note("n_old", "更早更新", C_1219_0900, C_1219_0900);
    let w = ws(vec![], vec![older, same_a, trashed, same_b], vec![]);
    let ordered = live_notes(&w);
    assert_eq!(
        note_ids(&ordered),
        vec!["n_z", "n_a", "n_old"],
        "更新时间倒序，同时间 id 倒序兜底；回收站不进列表"
    );
}

#[test]
fn excerpt_collapses_whitespace_and_truncates_by_scalars() {
    assert_eq!(excerpt_of(""), "");
    assert_eq!(excerpt_of("  \n\t  "), "");
    assert_eq!(excerpt_of("  第一行\n\n- 列表   项  "), "第一行 - 列表 项");
    // 40 个标量整不截断
    let exact = "字".repeat(NOTE_EXCERPT_MAX);
    assert_eq!(excerpt_of(&exact), exact);
    // 41 个截断并加省略号
    let long = format!("{}尾", "字".repeat(NOTE_EXCERPT_MAX));
    let got = excerpt_of(&long);
    assert_eq!(got.chars().count(), NOTE_EXCERPT_MAX + 1);
    assert!(got.ends_with('…'));
    // 增补平面字符按 1 个标量计
    let emoji = "😀".repeat(NOTE_EXCERPT_MAX + 1);
    assert_eq!(excerpt_of(&emoji).chars().count(), NOTE_EXCERPT_MAX + 1);
    // 40 个标量后只有空白：不截断；空白后再有内容：截断
    let exact_then_space = format!("{exact}   \n\t");
    assert_eq!(excerpt_of(&exact_then_space), exact);
    let exact_then_more = format!("{exact}   尾");
    assert_eq!(
        excerpt_of(&exact_then_more).chars().count(),
        NOTE_EXCERPT_MAX + 1
    );
    // 超长空白段不应导致额外输出
    let long_blank = format!("开头{}结尾", " ".repeat(10_000));
    assert_eq!(excerpt_of(&long_blank), "开头 结尾");
}

// ---------- 关联区（4.8、AC-20、AC-21、AC-28） ----------

#[test]
fn task_links_view_lists_live_notes_sorted_and_counts_hidden() {
    let mut trashed_note = mk_note("n_trash", "已删笔记", C_1218_1000, C_1218_1000);
    trash::trash_note(&mut trashed_note, LATER);
    let mut trashed_task = mk_open("t_trash", "已删任务", None, C_1218_1000);
    let mut trashed_note_for_trashed_task = mk_note("n_trash2", "已删笔记 2", C_1218_1000, LATER);
    trash::trash_note(&mut trashed_note_for_trashed_task, LATER);
    trash::trash_task(&mut trashed_task, LATER);
    let w = ws(
        vec![
            mk_open("t1", "任务", Some(nd(2026, 12, 20)), C_1218_1000),
            trashed_task,
        ],
        vec![
            mk_note("n_old", "早更新", C_1218_1000, C_1219_0900),
            mk_note("n_new", "晚更新", C_1218_1000, LATER),
            trashed_note,
            trashed_note_for_trashed_task,
        ],
        vec![
            mk_link("t1", "n_old", LATER),
            mk_link("t1", "n_new", LATER),
            mk_link("t1", "n_trash", LATER),
            mk_link("t_trash", "n_old", LATER),
            mk_link("t_trash", "n_trash2", LATER),
        ],
    );
    let view = view_task_links(&w, "t1");
    assert_eq!(
        note_ids(&view.notes),
        vec!["n_new", "n_old"],
        "只列未在回收站的笔记，按更新时间倒序"
    );
    assert_eq!(view.hidden_notes, 1, "回收站里的关联笔记只计数、不列出");
    let missing = view_task_links(&w, "missing");
    assert!(missing.notes.is_empty() && missing.hidden_notes == 0);
    let trashed = view_task_links(&w, "t_trash");
    assert!(
        trashed.notes.is_empty() && trashed.hidden_notes == 0,
        "回收站任务没有可见关联，也不提示隐藏关联"
    );
}

#[test]
fn note_links_view_orders_open_then_done_and_counts_hidden() {
    let mut trashed_task = mk_open("t_trash", "已删任务", Some(nd(2026, 12, 20)), C_1218_1000);
    trash::trash_task(&mut trashed_task, LATER);
    let w = ws(
        vec![
            mk_open("t_future", "明天", Some(nd(2026, 12, 21)), C_1220_0800),
            mk_done(
                "t_done_early",
                "早完成",
                Some(nd(2026, 12, 20)),
                C_1218_1000,
                DONE_1220_0815,
            ),
            mk_open("t_someday", "未安排", None, C_1219_0900),
            mk_open("t_past", "待续", Some(nd(2026, 12, 18)), C_1219_0900),
            mk_done("t_done_late", "晚完成", None, C_1218_1000, DONE_1220_0930),
            trashed_task,
        ],
        vec![mk_note("n1", "笔记", C_1218_1000, LATER)],
        vec![
            mk_link("t_done_early", "n1", LATER),
            mk_link("t_future", "n1", LATER),
            mk_link("t_someday", "n1", LATER),
            mk_link("t_done_late", "n1", LATER),
            mk_link("t_past", "n1", LATER),
            mk_link("t_trash", "n1", LATER),
        ],
    );
    let view = view_note_links(&w, "n1");
    assert_eq!(
        ids(&view.tasks),
        vec![
            "t_past",
            "t_future",
            "t_someday",
            "t_done_late",
            "t_done_early"
        ],
        "未完成在前（默认任务序：计划日期升序、无日期置后），已完成在后（完成时间倒序）；回收站任务不列出"
    );
    assert_eq!(view.hidden_tasks, 1);
    let missing = view_note_links(&w, "missing");
    assert!(missing.tasks.is_empty() && missing.hidden_tasks == 0);
}

// ---------- 工作区概览（第四批 §27） ----------

#[test]
fn overview_counts_match_the_views_in_one_pass() {
    let w = today_workspace();
    let v = chronote_core::views::overview::workspace_overview(&w, &clock_1220());
    assert_eq!(v.today, nd(2026, 12, 20));
    assert_eq!(v.due_today, 2); // due_a、due_b
    assert_eq!(v.carried, 3); // carried_2、reopened、carried_1
    assert_eq!(v.done_today, 2); // done_today_early、done_today_late
    assert_eq!(v.upcoming_3_days, 1); // 明天（12-21）落在三天窗口
    assert_eq!(v.unscheduled, 1); // someday
    assert_eq!(v.done_last_7_days, 3); // 12-14..=12-20：今日两件 + 昨日一件
    assert_eq!(v.notes_total, 1); // n1（n2 在回收站）
    assert_eq!(v.recent_notes.len(), 1);
    assert_eq!(v.recent_notes[0].id, "n1");
    assert_eq!(v.trash_count, 2); // 已删任务 + n2
}
