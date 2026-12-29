//! 领域规则单元测试：校验、状态流转、关联可见性、回收站、排序、搜索、时钟。

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use chrono::NaiveDate;
use chronote_core::clock::{format_utc, parse_utc, Clock, FixedClock, SystemClock};
use chronote_core::limits;
use chronote_core::link::{
    hidden_notes_for_task, hidden_tasks_for_note, is_linked, visible_notes_for_task,
    visible_tasks_for_note,
};
use chronote_core::note::Note;
use chronote_core::search::{contains_ascii_ci, normalize_query};
use chronote_core::sort::{self, cmp_done_task, cmp_open_task};
use chronote_core::task::{self, NewTask, Task, TaskStatus};
use chronote_core::trash;
use chronote_core::validate::FieldError;
use common::*;

const NOW: &str = "2026-12-20T02:00:00.000Z";
const LATER: &str = "2026-12-20T03:00:00.000Z";

fn title_err(raw: &str) -> FieldError {
    task::validate_title(raw).unwrap_err()
}

// ---------- 5.1 / 5.2 校验 ----------

#[test]
fn task_title_required_and_trimmed() {
    let e = title_err("");
    assert_eq!(e.field, "title");
    assert_eq!(e.rule, "required");
    assert_eq!(e.message, "任务标题不能为空");
    assert_eq!(title_err("   \t\n ").rule, "required");
    // 去首尾空白后保存
    assert_eq!(task::validate_title("  写周报  ").unwrap(), "写周报");
}

#[test]
fn task_title_limit_counts_unicode_scalars() {
    let ok = "字".repeat(limits::TASK_TITLE_MAX);
    assert_eq!(task::validate_title(&ok).unwrap(), ok);
    assert_eq!(
        task::validate_title(&format!("  {ok}  ")).unwrap(),
        ok,
        "首尾空白不计入长度"
    );

    let too_long = "字".repeat(limits::TASK_TITLE_MAX + 1);
    let e = title_err(&too_long);
    assert_eq!(e.field, "title");
    assert_eq!(e.rule, "too_long");
    assert_eq!(e.limit, Some(200));
    assert_eq!(e.actual, Some(201));
    assert_eq!(e.message, "任务标题最多 200 个字符（当前 201 个）");

    // 增补平面字符按标量计：200 个 emoji 合法（UTF-16 会算成 400）。
    let emoji = "😀".repeat(200);
    assert_eq!(limits::scalar_len(&emoji), 200);
    assert!(task::validate_title(&emoji).is_ok());
    assert_eq!(limits::scalar_len(&"😀".repeat(201)), 201);
    assert!(task::validate_title(&"😀".repeat(201)).is_err());
}

#[test]
fn task_description_limit_and_raw_preservation() {
    let raw = "  第一行\n  第二行  ";
    assert_eq!(
        task::validate_description(raw).unwrap(),
        raw,
        "描述原样保存"
    );
    let ok = "a".repeat(limits::TASK_DESCRIPTION_MAX);
    assert!(task::validate_description(&ok).is_ok());
    let e = task::validate_description(&"a".repeat(limits::TASK_DESCRIPTION_MAX + 1)).unwrap_err();
    assert_eq!(e.field, "description");
    assert_eq!(e.rule, "too_long");
    assert_eq!(e.message, "任务描述最多 2,000 个字符（当前 2001 个）");
}

#[test]
fn task_new_defaults_and_rejects_invalid() {
    let t = Task::new(
        "t1",
        &NewTask {
            title: "  整理桌面  ".to_string(),
            description: String::new(),
            planned_date: Some(nd(2026, 12, 20)),
        },
        NOW,
    )
    .unwrap();
    assert_eq!(t.id, "t1");
    assert_eq!(t.title, "整理桌面");
    assert_eq!(t.description, "");
    assert_eq!(t.status, TaskStatus::Todo);
    assert_eq!(t.planned_date, Some(nd(2026, 12, 20)));
    assert_eq!(t.completed_at, None);
    assert_eq!(t.created_at, NOW);
    assert_eq!(t.updated_at, NOW);
    assert_eq!(t.deleted_at, None);

    // 校验失败不创建对象
    let bad = Task::new(
        "t2",
        &NewTask {
            title: "  ".to_string(),
            ..NewTask::default()
        },
        NOW,
    );
    assert!(bad.is_err());
    // 描述超长同样被拒
    let bad_desc = Task::new(
        "t3",
        &NewTask {
            title: "ok".to_string(),
            description: "x".repeat(2001),
            planned_date: None,
        },
        NOW,
    );
    assert_eq!(bad_desc.unwrap_err().field, "description");
}

// ---------- 5.1 状态流转 ----------

#[test]
fn complete_keeps_planned_date_and_is_idempotent() {
    let mut t = mk_open("t1", "写周报", Some(nd(2026, 12, 20)), NOW);
    assert!(t.complete(LATER));
    assert_eq!(t.status, TaskStatus::Done);
    assert_eq!(t.completed_at.as_deref(), Some(LATER));
    assert_eq!(t.updated_at, LATER, "完成更新 updated_at");
    assert_eq!(
        t.planned_date,
        Some(nd(2026, 12, 20)),
        "完成保留计划日期（5.1-4）"
    );

    // 已完成后再次完成：不做任何事
    let snapshot = t.clone();
    assert!(!t.complete("2026-12-21T00:00:00.000Z"));
    assert_eq!(t, snapshot);
}

#[test]
fn reopen_clears_completed_at_and_keeps_date() {
    let mut t = mk_done(
        "t1",
        "写周报",
        Some(nd(2026, 12, 18)),
        NOW,
        "2026-12-19T01:00:00.000Z",
    );
    assert!(t.reopen(LATER));
    assert_eq!(t.status, TaskStatus::Todo);
    assert_eq!(t.completed_at, None, "重新打开清空完成时间（5.1-5）");
    assert_eq!(t.planned_date, Some(nd(2026, 12, 18)), "日期不变");
    assert_eq!(t.updated_at, LATER);

    let snapshot = t.clone();
    assert!(
        !t.reopen("2026-12-21T00:00:00.000Z"),
        "未完成时重开是空操作"
    );
    assert_eq!(t, snapshot);
    // 不变量：done 当且仅当 completed_at 非空
    assert!(t.completed_at.is_none());
}

#[test]
fn schedule_changes_same_task_in_place() {
    let mut t = mk_open("t1", "改期", Some(nd(2026, 12, 20)), NOW);
    let id = t.id.clone();
    assert!(t.schedule(nd(2026, 12, 24), LATER));
    assert_eq!(t.id, id, "改期作用于同一个 id（5.1-3）");
    assert_eq!(t.planned_date, Some(nd(2026, 12, 24)));
    assert_eq!(t.updated_at, LATER);

    // 同日改期：无变化
    let snapshot = t.clone();
    assert!(!t.schedule(nd(2026, 12, 24), "2026-12-21T00:00:00.000Z"));
    assert_eq!(t, snapshot);

    // 取消安排
    assert!(t.unschedule(LATER));
    assert_eq!(t.planned_date, None);
    let snapshot = t.clone();
    assert!(!t.unschedule("2026-12-21T00:00:00.000Z"));
    assert_eq!(t, snapshot);
}

#[test]
fn edit_task_validates_then_updates() {
    let mut t = mk_open("t1", "旧标题", Some(nd(2026, 12, 20)), NOW);
    assert!(t.edit("  新标题 ", "新的描述", LATER).unwrap());
    assert_eq!(t.title, "新标题");
    assert_eq!(t.description, "新的描述");
    assert_eq!(t.updated_at, LATER);

    // 无变化：不更新 updated_at
    let snapshot = t.clone();
    assert!(!t
        .edit("新标题", "新的描述", "2026-12-21T00:00:00.000Z")
        .unwrap());
    assert_eq!(t, snapshot);

    // 校验失败：任何字段都不变
    let too_long = "x".repeat(201);
    let e = t
        .edit(&too_long, "不应写入", "2026-12-21T00:00:00.000Z")
        .unwrap_err();
    assert_eq!(e.field, "title");
    assert_eq!(t, snapshot);
    let e = t
        .edit("ok", &"x".repeat(2001), "2026-12-21T00:00:00.000Z")
        .unwrap_err();
    assert_eq!(e.field, "description");
    assert_eq!(t, snapshot);
}

// ---------- 5.2 笔记 ----------

#[test]
fn note_title_may_be_empty_and_displays_unnamed() {
    let n = Note::new("n1", "", "正文", NOW).unwrap();
    assert_eq!(n.title, "");
    assert_eq!(n.display_title(), "未命名笔记");
    assert_eq!(n.summary().display_title(), "未命名笔记");

    let n = Note::new("n2", "   ", "正文", NOW).unwrap();
    assert_eq!(n.title, "", "标题去首尾空白");
    assert_eq!(n.display_title(), "未命名笔记");

    let n = Note::new("n3", "  会议纪要 ", "正文", NOW).unwrap();
    assert_eq!(n.title, "会议纪要");
    assert_eq!(n.display_title(), "会议纪要");

    let e = Note::new("n4", &"题".repeat(201), "", NOW).unwrap_err();
    assert_eq!(e.field, "title");
    assert_eq!(e.rule, "too_long");
    assert_eq!(e.message, "笔记标题最多 200 个字符（当前 201 个）");
    assert!(Note::new("n5", &"题".repeat(200), "", NOW).is_ok());
}

#[test]
fn note_with_stamps_keeps_the_original_times_and_validates_the_same() {
    let created = "2018-03-05T09:30:00.000Z";
    let updated = "2020-09-12T08:00:00.000Z";
    let n = Note::with_stamps("n1", " 导入的笔记 ", "正文", created, updated).unwrap();
    assert_eq!(n.title, "导入的笔记");
    assert_eq!(n.created_at, created);
    assert_eq!(n.updated_at, updated);
    assert!(n.deleted_at.is_none());

    let e = Note::with_stamps("n2", &"题".repeat(201), "", created, updated).unwrap_err();
    assert_eq!((e.field.as_str(), e.rule.as_str()), ("title", "too_long"));
    let e = Note::with_stamps("n3", "", &"文".repeat(100_001), created, updated).unwrap_err();
    assert_eq!((e.field.as_str(), e.rule.as_str()), ("body", "too_long"));
}

#[test]
fn note_body_limit_100000_scalars() {
    let ok = "文".repeat(limits::NOTE_BODY_MAX);
    let n = Note::new("n1", "长文", &ok, NOW).unwrap();
    assert_eq!(limits::scalar_len(&n.body), 100_000);

    let e = Note::new("n2", "", &"文".repeat(100_001), NOW).unwrap_err();
    assert_eq!(e.field, "body");
    assert_eq!(e.rule, "too_long");
    assert_eq!(e.limit, Some(100_000));
    assert_eq!(e.actual, Some(100_001));
    assert_eq!(e.message, "笔记正文最多 100,000 个字符（当前 100001 个）");
}

#[test]
fn note_edit_noop_does_not_bump_updated_at() {
    let mut n = Note::new("n1", "标题", "正文", NOW).unwrap();
    // 自动保存空转：内容未变 → false，updated_at 不变（2.5、U-11）
    assert!(!n.edit(" 标题 ", "正文", LATER).unwrap());
    assert_eq!(n.updated_at, NOW);

    // 确有变化 → true，更新 updated_at
    assert!(n.edit("标题", "正文改", LATER).unwrap());
    assert_eq!(n.updated_at, LATER);

    // 超限：拒绝且已保存正文不被截断（AC-17）
    let before = n.clone();
    let too_long = "文".repeat(100_001);
    let e = n
        .edit("标题", &too_long, "2026-12-21T00:00:00.000Z")
        .unwrap_err();
    assert_eq!(e.field, "body");
    assert_eq!(n, before);
    assert_eq!(n.body, "正文改");
}

// ---------- 5.3 / 4.8 关联与隐藏 ----------

#[test]
fn link_visibility_and_hidden_links() {
    let mut t1 = mk_open("t1", "任务一", Some(nd(2026, 12, 20)), NOW);
    let t2 = mk_open("t2", "任务二", None, NOW);
    let n1 = mk_note("n1", "笔记一", NOW, NOW);
    let mut n2 = mk_note("n2", "笔记二", NOW, NOW);
    let links = vec![
        mk_link("t1", "n1", NOW),
        mk_link("t1", "n2", NOW),
        mk_link("t2", "n1", NOW),
    ];
    let notes = vec![n1.clone(), n2.clone()];

    // 全部可见
    assert!(is_linked(&links, "t1", "n2"));
    assert!(!is_linked(&links, "t2", "n2"));
    assert_eq!(
        visible_notes_for_task(&links, &notes, &t1)
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>(),
        vec!["n1", "n2"]
    );
    assert_eq!(hidden_notes_for_task(&links, &notes, &t1), 0);

    // 一端（笔记 n2）进回收站：关系保留但隐藏；另一端不删（AC-28）
    trash::trash_note(&mut n2, LATER);
    let notes = vec![n1.clone(), n2.clone()];
    assert_eq!(
        visible_notes_for_task(&links, &notes, &t1)
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>(),
        vec!["n1"]
    );
    assert_eq!(hidden_notes_for_task(&links, &notes, &t1), 1);
    assert_eq!(links.len(), 3, "关系保留，不删除");

    // 笔记恢复：重新可见（两端都可见）
    trash::restore_note(&mut n2);
    let notes = vec![n1.clone(), n2.clone()];
    assert_eq!(visible_notes_for_task(&links, &notes, &t1).len(), 2);

    // 任务进回收站：该任务没有可见关联；笔记侧看到隐藏任务计数
    trash::trash_task(&mut t1, LATER);
    assert_eq!(visible_notes_for_task(&links, &notes, &t1).len(), 0);
    assert_eq!(hidden_notes_for_task(&links, &notes, &t1), 0);
    let tasks = [t1.clone(), t2.clone()];
    assert_eq!(
        visible_tasks_for_note(&links, &tasks, &n1)
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        vec!["t2"]
    );
    assert_eq!(hidden_tasks_for_note(&links, &tasks, &n1), 1);

    // 单方恢复：关系仍隐藏；双方恢复后重新显示（AC-29）
    trash::restore_task(&mut t1);
    let tasks = [t1.clone(), t2.clone()];
    let mut n1_trashed = n1.clone();
    trash::trash_note(&mut n1_trashed, LATER);
    let notes_with_trashed = vec![n1_trashed.clone(), n2.clone()];
    let t1_restored = tasks[0].clone();
    assert_eq!(
        visible_notes_for_task(&links, &notes_with_trashed, &t1_restored).len(),
        1,
        "n2 仍在但可见；下面验证 n1 仍隐藏"
    );
    let visible_ids: Vec<&str> = visible_notes_for_task(&links, &notes_with_trashed, &t1_restored)
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(visible_ids, vec!["n2"]);
    trash::restore_note(&mut n1_trashed);
    let notes_both = vec![n1_trashed, n2];
    assert_eq!(
        visible_notes_for_task(&links, &notes_both, &t1_restored).len(),
        2
    );
}

// ---------- 7.7 回收站 ----------

#[test]
fn trash_does_not_touch_updated_at() {
    let mut t = mk_open("t1", "任务", Some(nd(2026, 12, 20)), NOW);
    assert!(trash::trash_task(&mut t, LATER));
    assert_eq!(t.deleted_at.as_deref(), Some(LATER));
    assert_eq!(t.updated_at, NOW, "移入回收站不更新 updated_at（2.5）");
    assert!(!trash::trash_task(&mut t, "2026-12-21T00:00:00.000Z"));
    assert_eq!(t.deleted_at.as_deref(), Some(LATER));
    assert!(trash::restore_task(&mut t));
    assert_eq!(t.deleted_at, None);
    assert_eq!(t.updated_at, NOW, "恢复不更新 updated_at");
    assert!(!trash::restore_task(&mut t));
}

#[test]
fn purge_removes_only_target_and_its_links() {
    let mut tasks = vec![
        mk_open("t1", "任务一", None, NOW),
        mk_open("t2", "任务二", None, NOW),
    ];
    let mut notes = vec![mk_note("n1", "笔记一", NOW, NOW)];
    let mut links = vec![mk_link("t1", "n1", NOW), mk_link("t2", "n1", NOW)];

    assert!(trash::purge_task(&mut tasks, &mut links, "t1"));
    assert_eq!(ids(&tasks), vec!["t2"]);
    assert_eq!(links, vec![mk_link("t2", "n1", NOW)], "只删该任务的关系");
    assert_eq!(note_ids(&notes), vec!["n1"], "另一端对象保留（AC-30）");
    assert!(
        !trash::purge_task(&mut tasks, &mut links, "t1"),
        "已删除再删返回 false"
    );

    assert!(trash::purge_note(&mut notes, &mut links, "n1"));
    assert!(notes.is_empty());
    assert!(links.is_empty(), "笔记的关系全部删除");
    assert_eq!(ids(&tasks), vec!["t2"], "任务保留");
    assert!(!trash::purge_note(&mut notes, &mut links, "n1"));
}

// ---------- 4.7 排序 ----------

#[test]
fn open_task_order_date_then_created_then_id() {
    let mut tasks = vec![
        mk_open("t_none", "无日期", None, "2026-12-01T00:00:00.000Z"),
        mk_open(
            "t_late",
            "晚",
            Some(nd(2026, 12, 22)),
            "2026-12-01T00:00:00.000Z",
        ),
        mk_open(
            "t_b",
            "同日较晚创建",
            Some(nd(2026, 12, 20)),
            "2026-12-19T02:00:00.000Z",
        ),
        mk_open(
            "t_a",
            "同日较早创建",
            Some(nd(2026, 12, 20)),
            "2026-12-19T01:00:00.000Z",
        ),
        mk_open(
            "t_x1",
            "同刻 id 小",
            Some(nd(2026, 12, 20)),
            "2026-12-19T01:00:00.000Z",
        ),
    ];
    tasks.sort_by(cmp_open_task);
    let mut got = ids(&tasks);
    // t_a 与 t_x1 同日期同创建时间："t_a" < "t_x1"
    assert_eq!(
        got,
        vec!["t_a", "t_x1", "t_b", "t_late", "t_none"],
        "计划日期升序、无日期置后；同日按创建时间升序；id 兜底"
    );
    got.dedup();
    assert_eq!(got.len(), 5);
}

#[test]
fn done_task_order_completed_desc() {
    let mut tasks = vec![
        mk_done("d1", "早", None, NOW, "2026-12-19T01:00:00.000Z"),
        mk_done("d2", "晚", None, NOW, "2026-12-20T01:00:00.000Z"),
        mk_done("d3", "中", None, NOW, "2026-12-19T05:00:00.000Z"),
    ];
    tasks.sort_by(cmp_done_task);
    assert_eq!(ids(&tasks), vec!["d2", "d3", "d1"]);
}

#[test]
fn note_order_updated_desc() {
    let mut notes = vec![
        mk_note("n1", "旧", NOW, "2026-12-19T01:00:00.000Z"),
        mk_note("n2", "新", NOW, "2026-12-20T01:00:00.000Z"),
        mk_note("n3", "中", NOW, "2026-12-19T08:00:00.000Z"),
    ];
    sort::sort_notes(&mut notes);
    assert_eq!(note_ids(&notes), vec!["n2", "n3", "n1"]);
}

// ---------- 搜索 ----------

#[test]
fn search_is_ascii_case_insensitive_and_trimmed() {
    assert_eq!(normalize_query("  Rust  "), "Rust");
    assert!(contains_ascii_ci("Hello World", "hello"));
    assert!(contains_ascii_ci("hello world", "WORLD"));
    assert!(contains_ascii_ci("中文ABC测试", "abc"));
    assert!(contains_ascii_ci("abc", ""), "空关键字恒匹配");
    assert!(!contains_ascii_ci("abc", "abcd"));
    // 非 ASCII 字母不做大小写折叠
    assert!(!contains_ascii_ci("Äpfel", "äpfel"));
    assert!(contains_ascii_ci("Äpfel", "Äpfel"));
}

// ---------- 5.4 时钟与时间戳 ----------

#[test]
fn timestamp_format_is_fixed_width_utc_millis() {
    let t = utc(2026, 12, 20, 1, 2, 3);
    let s = format_utc(t);
    assert_eq!(s, "2026-12-20T01:02:03.000Z");
    assert_eq!(parse_utc(&s), Some(t));
    let later = format_utc(utc(2026, 12, 20, 1, 2, 3) + chrono::Duration::milliseconds(450));
    assert_eq!(later, "2026-12-20T01:02:03.450Z");
    assert!(s < later, "同格式下字典序即时间序");
    assert_eq!(parse_utc("not a timestamp"), None);
}

#[test]
fn fixed_clock_derives_local_date_from_offset() {
    // UTC 2026-12-19 17:00 = 东八区 2026-12-20 01:00
    let c = FixedClock::from_utc(utc(2026, 12, 19, 17, 0, 0), CST).unwrap();
    assert_eq!(c.today_local(), nd(2026, 12, 20));
    let instant = utc(2026, 12, 19, 15, 30, 0);
    assert_eq!(
        c.local_date(&instant),
        nd(2026, 12, 19),
        "本地 23:30 仍是 19 日"
    );

    let c_utc = FixedClock::from_utc(utc(2026, 12, 19, 17, 0, 0), 0).unwrap();
    assert_eq!(c_utc.today_local(), nd(2026, 12, 19));
    assert_eq!(c_utc.local_date(&instant), nd(2026, 12, 19));

    // 系统时钟可用（不依赖固定时刻）
    let sys = SystemClock;
    assert!(parse_utc(&sys.stamp()).is_some());
    let _today: NaiveDate = sys.today_local();
}

#[test]
fn week_start_is_monday() {
    // 2026-12-20 是周日 → 所在周周一为 2026-12-14
    assert_eq!(
        chronote_core::views::plan::week_start(nd(2026, 12, 20)),
        nd(2026, 12, 14)
    );
    assert_eq!(
        chronote_core::views::plan::week_start(nd(2026, 12, 14)),
        nd(2026, 12, 14)
    );
    assert_eq!(
        chronote_core::views::plan::week_end(nd(2026, 12, 14)),
        nd(2026, 12, 20)
    );
}

#[test]
fn schema_entities_serialize_to_snake_case_contract() {
    let t = mk_open("t1", "标题", Some(nd(2026, 12, 20)), NOW);
    let v = serde_json::to_value(&t).unwrap();
    assert_eq!(v["status"], "todo");
    assert_eq!(v["planned_date"], "2026-12-20");
    assert_eq!(v["completed_at"], serde_json::Value::Null);
    assert_eq!(v["deleted_at"], serde_json::Value::Null);
    let back: Task = serde_json::from_value(v).unwrap();
    assert_eq!(back, t);
}

#[test]
fn notebook_and_tag_names_are_trimmed_bounded_and_required() {
    use chronote_core::limits::{validate_structure_name, NOTEBOOK_NAME_MAX, TAG_NAME_MAX};
    use chronote_core::notebook::validate_name as notebook_name;
    use chronote_core::tag::validate_name as tag_name;

    // 去首尾空白
    assert_eq!(notebook_name("  工作  ").unwrap(), "工作");
    assert_eq!(tag_name("\t重要\n").unwrap(), "重要");
    // 空与纯空白：required
    let err = notebook_name("   ").unwrap_err();
    assert_eq!(
        (err.field.as_str(), err.rule.as_str()),
        ("name", "required")
    );
    assert!(tag_name("").unwrap_err().message.contains("不能为空"));
    // 超长：too_long（50 标量上限，按标量计数）
    let long = "字".repeat(51);
    let err = notebook_name(&long).unwrap_err();
    assert_eq!(err.rule, "too_long");
    assert_eq!(err.limit, Some(NOTEBOOK_NAME_MAX));
    let long_tag = "标".repeat(TAG_NAME_MAX + 1);
    assert_eq!(tag_name(&long_tag).unwrap_err().rule, "too_long");
    // 恰好 50 个标量通过；跨代理字符按标量计数
    assert_eq!(
        validate_structure_name("name", "笔记本名", &"字".repeat(50)).unwrap(),
        "字".repeat(50)
    );
}

#[test]
fn note_serialization_keeps_structure_only_when_present() {
    // 旧备份兼容（技术方案 §31）：没有笔记本与标签的 Note 序列化不含这两个字段
    let plain = Note::new("n1", "标题", "正文", NOW).unwrap();
    let v = serde_json::to_value(&plain).unwrap();
    assert!(v.get("notebook_id").is_none(), "{v}");
    assert!(v.get("tags").is_none(), "{v}");
    let back: Note = serde_json::from_value(v).unwrap();
    assert_eq!(back.notebook_id, "");
    assert!(back.tags.is_empty());
    // 有结构时照常序列化
    let mut with = plain.clone();
    with.notebook_id = "nb1".into();
    with.tags = vec!["工作".into()];
    let v = serde_json::to_value(&with).unwrap();
    assert_eq!(v["notebook_id"], "nb1");
    assert_eq!(v["tags"][0], "工作");
}
