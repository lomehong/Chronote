//! 备份与恢复（技术方案 §7、AC-31～34）：格式、规范化校验和、原子写入、恢复前备份、
//! 事务级整体替换、失败矩阵与损坏文件保留。

use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use chronote_core::link::Link;
use chronote_core::task::{NewTask, TaskStatus};

use crate::backup::fault::{arm, disarm, FaultPoint};
use crate::backup::{write_variant_for_test, BackupData};
use crate::notes::NOTE_COLS;
use crate::{inspect_backup, quarantine_database_files, BackupCounts, Db, StorageError};

use super::{new_task_helper, TestDb, LATER, LATER2, NOW};

const BACKUP_NOW: &str = "2026-12-20T05:00:00.000Z";
const RESTORE_NOW: &str = "2026-12-20T06:00:00.000Z";
const VERSION: &str = "0.1.0";

type Mutation = Box<dyn FnOnce(&mut BackupData)>;

fn nd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("合法日期")
}

/// 种子数据集：未完成 / 已完成 / 已安排 / 回收站任务、含正文的笔记、回收站笔记、关联。
fn seed_full(db: &mut Db) {
    let t1 = db
        .create_task(
            &NewTask {
                title: "任务甲".to_string(),
                description: "描述甲\n第二行".to_string(),
                planned_date: Some(nd(2026, 12, 20)),
            },
            NOW,
        )
        .expect("建任务甲");
    let t2 = db
        .create_task(&new_task_helper("任务乙"), NOW)
        .expect("建任务乙");
    db.set_task_status(&t2.id, true, LATER).expect("完成任务乙");
    let t3 = db
        .create_task(&new_task_helper("任务丙（回收站）"), NOW)
        .expect("建任务丙");
    db.trash_task(&t3.id, LATER2).expect("任务丙入回收站");
    let n1 = db
        .create_note("笔记甲", "# 标题\n\n正文内容 **加粗**", NOW)
        .expect("建笔记甲");
    let n2 = db
        .create_note("笔记乙（回收站）", "将被移入回收站的正文", NOW)
        .expect("建笔记乙");
    db.link(&t1.id, &n1.id, NOW).expect("关联 t1-n1");
    db.link(&t2.id, &n2.id, LATER).expect("关联 t2-n2");
    db.trash_note(&n2.id, LATER2).expect("笔记乙入回收站");
    let _ = (t3.id, n1.id);
}

fn all_notes_raw(db: &Db) -> Vec<(String, String, String)> {
    let mut stmt = db
        .conn
        .prepare(&format!("SELECT {NOTE_COLS} FROM notes ORDER BY id"))
        .expect("准备笔记查询");
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .expect("查笔记");
    rows.map(|r| r.expect("读笔记行")).collect()
}

fn tmp_files(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("列目录")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

#[test]
fn backup_roundtrip_restores_exact_data_and_pre_restore_is_restorable() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let original = t.db.load_workspace().expect("原始快照");
    let original_notes = all_notes_raw(&t.db);

    let backup = t.tmp.dir().join("chronote-backup-20261220-130000.json");
    let created =
        t.db.create_backup(&backup, BACKUP_NOW, VERSION)
            .expect("创建备份");
    assert_eq!(
        created.counts,
        BackupCounts {
            tasks: 3,
            notes: 2,
            links: 2,
            trashed_tasks: 1,
            trashed_notes: 1,
            note_revisions: 0,
            notebooks: 1,
            tags: 0,
            note_tags: 0,
            note_links: 0,
        },
        "备份数量：含回收站任务 / 笔记与全部关联；默认笔记本也计入"
    );
    assert_eq!(created.path, backup);
    assert_eq!(created.created_at, BACKUP_NOW);
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("读 meta"),
        Some(BACKUP_NOW.to_string()),
        "备份成功后写入 last_backup_at"
    );
    assert_eq!(inspect_backup(&backup).expect("检查备份"), created.counts);

    let raw = fs::read(&backup).expect("读备份文件");
    assert!(!raw.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 无 BOM");
    let value: serde_json::Value = serde_json::from_slice(&raw).expect("解析备份 JSON");
    assert_eq!(value["format"], "chronote-backup");
    assert_eq!(value["version"], 4);
    assert_eq!(value["counts"]["note_revisions"], 0);
    assert_eq!(value["counts"]["notebooks"], 1, "默认笔记本计入 counts");
    assert_eq!(value["counts"]["tags"], 0);
    assert_eq!(value["counts"]["note_tags"], 0);
    assert!(
        value["data"].get("note_revisions").is_none(),
        "没有历史版本时不写 data.note_revisions（保持旧校验和形状）"
    );
    assert_eq!(
        value["data"]["notebooks"]
            .as_array()
            .expect("notebooks 数组")
            .len(),
        1,
        "版本 3 备份带笔记本段（默认笔记本）"
    );
    assert!(
        value["data"].get("tags").is_none() && value["data"].get("note_tags").is_none(),
        "没有标签时不写 tags / note_tags 段"
    );
    assert_eq!(value["app"]["name"], "chronote");
    assert_eq!(value["app"]["version"], VERSION);
    assert_eq!(value["created_at"], BACKUP_NOW);
    assert_eq!(value["checksum"]["algorithm"], "sha256");
    assert_eq!(
        value["data"]["tasks"]
            .as_array()
            .expect("tasks 数组")
            .iter()
            .map(|x| x["id"].as_str().expect("id").to_string())
            .collect::<Vec<_>>(),
        {
            let mut ids: Vec<String> = original.tasks.iter().map(|x| x.id.clone()).collect();
            ids.sort();
            ids
        },
        "任务按 id 升序规范化"
    );
    assert_eq!(
        value["data"]["notes"]
            .as_array()
            .expect("notes 数组")
            .iter()
            .map(|x| x["id"].as_str().expect("id").to_string())
            .collect::<Vec<_>>(),
        {
            let mut ids: Vec<String> = original.notes.iter().map(|x| x.id.clone()).collect();
            ids.sort();
            ids
        },
        "笔记按 id 升序规范化"
    );
    assert_eq!(
        value["data"]["notes"][0]["body"],
        original_notes[0].2.as_str(),
        "备份包含笔记正文"
    );
    let checksum = value["checksum"]["value"].as_str().expect("校验和");
    assert_eq!(checksum.len(), 64, "SHA-256 小写十六进制");
    assert!(checksum
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

    // 修改当前数据：新建任务、改笔记、移入回收站、解除关联
    let extra =
        t.db.create_task(&new_task_helper("备份后新增的任务"), LATER2)
            .expect("新增任务");
    let first_note = original_notes[0].0.clone();
    t.db.update_note(&first_note, "改过的标题", "改过的正文", LATER2)
        .expect("改笔记");
    let first_task = original.tasks[0].id.clone();
    t.db.trash_task(&first_task, LATER2).expect("移入回收站");
    t.db.unlink(&original.links[0].task_id, &original.links[0].note_id)
        .expect("解除关联");
    let mutated = t.db.load_workspace().expect("修改后的快照");
    let mutated_notes = all_notes_raw(&t.db);
    assert_ne!(mutated, original, "当前数据确实已变化");

    // 恢复：先生成恢复前备份，再整体替换
    let before = t
        .tmp
        .dir()
        .join("chronote-before-restore-20261220-140000.json");
    let outcome =
        t.db.restore_backup(&backup, Some(&before), RESTORE_NOW, VERSION)
            .expect("恢复备份");
    assert_eq!(outcome.counts, created.counts);
    assert_eq!(outcome.restored_at, RESTORE_NOW);
    assert_eq!(
        outcome.pre_restore_backup_path.as_deref(),
        Some(before.as_path())
    );
    assert!(before.exists(), "恢复前备份文件存在");
    assert_eq!(
        t.db.meta_get("last_restore_at").expect("读 meta"),
        Some(RESTORE_NOW.to_string()),
        "恢复成功后写入 last_restore_at"
    );
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("读 meta"),
        Some(BACKUP_NOW.to_string()),
        "恢复前备份不冒充用户手动备份（不改 last_backup_at）"
    );
    assert_eq!(
        t.db.load_workspace().expect("恢复后快照"),
        original,
        "恢复后快照与备份时完全一致"
    );
    assert_eq!(
        all_notes_raw(&t.db),
        original_notes,
        "笔记正文与时间戳完整恢复"
    );
    let restored = t.db.load_workspace().expect("快照");
    assert!(
        restored.task(&extra.id).is_none(),
        "备份后新增的任务被替换掉"
    );

    // 恢复前备份本身是一份有效备份（内容是被替换前的“修改后数据”），可再恢复回修改后的状态
    assert_eq!(
        inspect_backup(&before).expect("检查恢复前备份"),
        BackupCounts {
            tasks: 4,
            notes: 2,
            links: 1,
            trashed_tasks: 2,
            trashed_notes: 1,
            note_revisions: 1,
            notebooks: 1,
            tags: 0,
            note_tags: 0,
            note_links: 0,
        }
    );
    let back =
        t.db.restore_backup(&before, None, LATER2, VERSION)
            .expect("用恢复前备份还原");
    assert_eq!(back.pre_restore_backup_path, None);
    assert_eq!(
        t.db.load_workspace().expect("再次恢复后快照"),
        mutated,
        "恢复前备份可恢复修改后的数据"
    );
    assert_eq!(
        all_notes_raw(&t.db),
        mutated_notes,
        "恢复前备份包含修改后的正文"
    );
}

#[test]
fn backup_empty_dataset_and_restore_empty_overwrites() {
    let mut t = TestDb::new();
    let backup = t.tmp.dir().join("empty.json");
    let created = t.db.create_backup(&backup, NOW, VERSION).expect("空库备份");
    assert_eq!(
        created.counts,
        BackupCounts {
            tasks: 0,
            notes: 0,
            links: 0,
            trashed_tasks: 0,
            trashed_notes: 0,
            note_revisions: 0,
            notebooks: 1,
            tags: 0,
            note_tags: 0,
            note_links: 0,
        }
    );
    assert_eq!(inspect_backup(&backup).expect("检查空备份"), created.counts);

    t.db.create_task(&new_task_helper("会被清掉"), NOW)
        .expect("建任务");
    t.db.create_note("笔记", "正文", NOW).expect("建笔记");
    let outcome =
        t.db.restore_backup(&backup, None, LATER, VERSION)
            .expect("恢复空备份");
    assert_eq!(outcome.counts.tasks, 0);
    let ws = t.db.load_workspace().expect("快照");
    assert!(ws.tasks.is_empty() && ws.notes.is_empty() && ws.links.is_empty());
}

#[test]
fn inspect_checks_format_version_checksum_fields_and_links() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION)
        .expect("建好备份");
    let before_ws = t.db.load_workspace().expect("恢复前快照");
    let before_notes = all_notes_raw(&t.db);

    let dir = t.tmp.dir().to_path_buf();
    let case = |name: &str| dir.join(name);

    // 1) 不可读 / 非法 JSON
    let missing = case("missing.json");
    assert!(matches!(
        inspect_backup(&missing),
        Err(StorageError::InvalidBackup(_))
    ));
    let bad_json = case("bad-json.json");
    fs::write(&bad_json, b"{ not json").expect("写坏 JSON");
    let err = inspect_backup(&bad_json).expect_err("非法 JSON 被拒");
    assert_eq!(err.code(), "invalid_backup");

    // 带 BOM 也拒绝
    let bom = case("bom.json");
    let good_bytes = fs::read(&good).expect("读好备份");
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(&good_bytes);
    fs::write(&bom, with_bom).expect("写 BOM 备份");
    assert!(matches!(
        inspect_backup(&bom),
        Err(StorageError::InvalidBackup(_))
    ));

    // 2) format 不对
    let mut value: serde_json::Value = serde_json::from_slice(&good_bytes).expect("解析");
    value["format"] = serde_json::Value::String("other-tool".to_string());
    let wrong_format = case("wrong-format.json");
    fs::write(&wrong_format, serde_json::to_vec(&value).expect("序列化")).expect("写");
    let err = inspect_backup(&wrong_format).expect_err("format 不对被拒");
    assert!(
        matches!(err, StorageError::InvalidBackup(_)),
        "format 错误 → invalid_backup"
    );

    // 3) version 不支持
    let mut value: serde_json::Value = serde_json::from_slice(&good_bytes).expect("解析");
    value["version"] = serde_json::Value::from(5);
    let version4 = case("version4.json");
    fs::write(&version4, serde_json::to_vec(&value).expect("序列化")).expect("写");
    let err = inspect_backup(&version4).expect_err("版本 5 被拒");
    assert!(
        matches!(err, StorageError::UnsupportedVersion(_)),
        "version 错误 → unsupported_version"
    );
    assert_eq!(err.code(), "unsupported_version");
    assert!(err.to_string().contains("版本是 5"), "消息含版本号：{err}");

    // 4) 校验和不匹配（篡改数据但不改 checksum）
    let corrupt = case("corrupt.json");
    let mut value: serde_json::Value = serde_json::from_slice(&good_bytes).expect("解析");
    let original_title = value["data"]["tasks"][0]["title"]
        .as_str()
        .expect("title")
        .to_string();
    value["data"]["tasks"][0]["title"] = serde_json::Value::String("被篡改的标题".to_string());
    fs::write(&corrupt, serde_json::to_vec(&value).expect("序列化")).expect("写");
    let err = inspect_backup(&corrupt).expect_err("校验和不匹配被拒");
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("校验和不匹配"), "消息：{err}");
    assert_ne!(original_title, "被篡改的标题");

    // 5) 字段 / 语义错误（重算校验和，确保是字段校验被触发）
    let cases: Vec<(&str, Mutation, &str)> = vec![
        (
            "status-time.json",
            Box::new(|d| {
                let task = d
                    .tasks
                    .iter_mut()
                    .find(|x| x.status == TaskStatus::Done)
                    .expect("有完成任务");
                task.completed_at = None;
            }),
            "状态与完成时间不一致",
        ),
        (
            "bad-time.json",
            Box::new(|d| {
                d.tasks[0].updated_at = "2026-12-20 12:00:00".to_string();
            }),
            "格式不正确",
        ),
        (
            "bad-date.json",
            Box::new(|d| {
                d.tasks[0].title = " 带首尾空白 ".to_string();
            }),
            "标题",
        ),
        (
            "too-long.json",
            Box::new(|d| {
                d.notes[0].body = "字".repeat(100_001);
            }),
            "笔记正文不符合要求",
        ),
        (
            "dangling-task.json",
            Box::new(|d| {
                d.links.push(Link {
                    task_id: "no-such-task".to_string(),
                    note_id: d.notes[0].id.clone(),
                    created_at: NOW.to_string(),
                });
            }),
            "指向不存在的任务",
        ),
        (
            "dangling-note.json",
            Box::new(|d| {
                d.links.push(Link {
                    task_id: d.tasks[0].id.clone(),
                    note_id: "no-such-note".to_string(),
                    created_at: NOW.to_string(),
                });
            }),
            "指向不存在的笔记",
        ),
        (
            "dup-id.json",
            Box::new(|d| {
                let clone = d.tasks[0].clone();
                d.tasks.push(clone);
            }),
            "任务标识重复",
        ),
        (
            "dup-link.json",
            Box::new(|d| {
                let clone = d.links[0].clone();
                d.links.push(clone);
            }),
            "重复的关联",
        ),
    ];
    for (name, mutate, expected_part) in cases {
        let path = case(name);
        write_variant_for_test(&good, &path, mutate).expect("生成变体");
        let err = inspect_backup(&path).expect_err("无效备份被拒");
        assert_eq!(err.code(), "invalid_backup", "{name}: 错误代码");
        assert!(
            err.to_string().contains(expected_part),
            "{name}: 期望消息含「{expected_part}」，实际：{err}"
        );
    }

    // 6) 任何被拒的恢复（包括合法文件 + 无效文件混合）都不改当前数据、不生成恢复前备份
    let rejected = [
        "corrupt.json",
        "version4.json",
        "dangling-task.json",
        "dup-link.json",
        "too-long.json",
    ];
    for name in rejected {
        let pre = dir.join("pre-restore-should-not-exist.json");
        let outcome =
            t.db.restore_backup(&case(name), Some(&pre), RESTORE_NOW, VERSION);
        assert!(outcome.is_err(), "{name}: 应拒绝恢复");
        assert!(!pre.exists(), "{name}: 检查失败时不应生成恢复前备份");
        assert_eq!(
            t.db.load_workspace().expect("快照"),
            before_ws,
            "{name}: 当前数据不变"
        );
        assert_eq!(all_notes_raw(&t.db), before_notes, "{name}: 当前笔记不变");
        assert_eq!(
            t.db.meta_get("last_restore_at").expect("meta"),
            None,
            "{name}: 不写 last_restore_at"
        );
    }
}

#[test]
fn inspect_recanonicalizes_reordered_input_before_checksum() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let good = t.tmp.dir().join("good.json");
    let created =
        t.db.create_backup(&good, BACKUP_NOW, VERSION)
            .expect("建备份");

    // 仅打乱数组顺序（不改数据内容与 checksum）：读取时应重新规范化后再校验
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&good).expect("读")).expect("解析");
    for key in ["tasks", "notes", "links"] {
        value["data"][key].as_array_mut().expect("数组").reverse();
    }
    let reordered = t.tmp.dir().join("reordered.json");
    fs::write(&reordered, serde_json::to_vec(&value).expect("序列化")).expect("写");
    assert_eq!(
        inspect_backup(&reordered).expect("打乱顺序仍可通过"),
        created.counts
    );
    let outcome =
        t.db.restore_backup(&reordered, None, RESTORE_NOW, VERSION)
            .expect("恢复打乱顺序的备份");
    assert_eq!(outcome.counts, created.counts);
}

#[test]
fn backup_failure_cleans_temp_keeps_last_backup_at_and_leaves_no_file() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let target = t.tmp.dir().join("chronote-backup-fail.json");

    // 临时文件写完并同步后注入失败：目标文件不出现，临时文件被清理，last_backup_at 不更新
    arm(FaultPoint::BackupAfterTemp);
    let err =
        t.db.create_backup(&target, BACKUP_NOW, VERSION)
            .expect_err("注入失败");
    disarm();
    assert!(
        err.to_string().contains("测试注入的故障"),
        "错误原因：{err}"
    );
    assert!(!target.exists(), "目标位置不留文件");
    assert!(
        tmp_files(t.tmp.dir()).is_empty(),
        "临时文件被删除：{:?}",
        tmp_files(t.tmp.dir())
    );
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("meta"),
        None,
        "失败不更新最近备份时间"
    );

    // 目标其实是目录（真实 IO 失败）：同样不留临时文件，不认可为有效备份
    let dir_target = t.tmp.dir().join("a-directory");
    fs::create_dir(&dir_target).expect("建目录");
    let err =
        t.db.create_backup(&dir_target, BACKUP_NOW, VERSION)
            .expect_err("目标为目录应失败");
    assert_eq!(err.code(), "storage");
    assert!(tmp_files(t.tmp.dir()).is_empty(), "真实失败也清理临时文件");
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("meta"),
        None,
        "失败不更新最近备份时间"
    );

    // 之后成功备份：更新 last_backup_at；再次成功备份可覆盖已有目标文件
    let first =
        t.db.create_backup(&target, BACKUP_NOW, VERSION)
            .expect("成功备份");
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("meta"),
        Some(BACKUP_NOW.to_string())
    );
    let second_now = "2026-12-20T05:30:00.000Z";
    let second =
        t.db.create_backup(&target, second_now, VERSION)
            .expect("覆盖已有备份");
    assert_eq!(first.counts, second.counts);
    assert_eq!(
        inspect_backup(&target).expect("检查覆盖后的备份"),
        second.counts
    );
    assert_eq!(
        t.db.meta_get("last_backup_at").expect("meta"),
        Some(second_now.to_string()),
        "成功备份后才更新最近备份时间"
    );
}

#[test]
fn restore_pre_restore_backup_failure_stops_and_keeps_current_data() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION)
        .expect("建备份");
    // 改一下当前数据，确保恢复若发生会看得出来
    t.db.create_task(&new_task_helper("当前数据里的新任务"), LATER)
        .expect("新增");
    let before = t.db.load_workspace().expect("快照");
    let before_notes = all_notes_raw(&t.db);
    let pre = t.tmp.dir().join("chronote-before-restore-fail.json");

    // 注入：生成恢复前备份前失败
    arm(FaultPoint::PreRestoreBackup);
    let err =
        t.db.restore_backup(&good, Some(&pre), RESTORE_NOW, VERSION)
            .expect_err("恢复前备份失败应停止恢复");
    disarm();
    assert!(err.to_string().contains("测试注入的故障"), "原因：{err}");
    assert!(!pre.exists());
    assert_eq!(
        t.db.load_workspace().expect("快照"),
        before,
        "当前数据完整保留"
    );
    assert_eq!(all_notes_raw(&t.db), before_notes, "当前笔记完整保留");
    assert_eq!(
        t.db.meta_get("last_restore_at").expect("meta"),
        None,
        "不写 last_restore_at"
    );

    // 真实 IO 失败：恢复前备份路径被目录占用 → 停止恢复，当前数据不变
    let pre_is_dir = t.tmp.dir().join("pre-is-dir");
    fs::create_dir(&pre_is_dir).expect("建目录");
    let err =
        t.db.restore_backup(&good, Some(&pre_is_dir), RESTORE_NOW, VERSION)
            .expect_err("恢复前备份无法写入应停止恢复");
    assert_eq!(err.code(), "storage");
    assert!(pre_is_dir.is_dir(), "目录未被破坏");
    assert_eq!(
        t.db.load_workspace().expect("快照"),
        before,
        "真实失败同样不改当前数据"
    );
    assert_eq!(all_notes_raw(&t.db), before_notes);
    assert_eq!(t.db.meta_get("last_restore_at").expect("meta"), None);
    assert!(tmp_files(t.tmp.dir()).is_empty(), "失败不残留临时文件");
}

#[test]
fn restore_transaction_failure_rolls_back_all_changes() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION)
        .expect("建备份");
    t.db.create_task(&new_task_helper("当前任务"), LATER)
        .expect("新增");
    let before = t.db.load_workspace().expect("快照");
    let before_notes = all_notes_raw(&t.db);

    // 事务内已清空三表并写入任务后注入失败：事务回滚，当前数据完整
    arm(FaultPoint::RestoreAfterTasks);
    let err =
        t.db.restore_backup(&good, None, RESTORE_NOW, VERSION)
            .expect_err("事务失败应回滚");
    disarm();
    assert!(err.to_string().contains("测试注入的故障"), "原因：{err}");
    assert_eq!(
        t.db.load_workspace().expect("回滚后快照"),
        before,
        "回滚恢复原任务与关联"
    );
    assert_eq!(all_notes_raw(&t.db), before_notes, "回滚恢复原笔记与正文");
    assert_eq!(t.db.meta_get("last_restore_at").expect("meta"), None);
}

#[test]
fn corrupt_database_is_detected_before_modification_and_quarantined() {
    let tmp = super::TempDir::new();
    let db_path = tmp.db_path();
    // 伪造一个损坏的数据库文件（加 -wal / -shm 占位）
    let garbage = b"this is not a sqlite database";
    fs::write(&db_path, garbage).expect("写损坏文件");
    fs::write(tmp.dir().join("chronote.db-wal"), b"fake-wal").expect("写 wal");
    fs::write(tmp.dir().join("chronote.db-shm"), b"fake-shm").expect("写 shm");

    let err = match Db::open(&db_path) {
        Ok(_) => panic!("损坏的数据库应打开失败"),
        Err(e) => e,
    };
    assert!(
        matches!(err, StorageError::Database(_)),
        "打开失败给出 storage 错误"
    );
    assert_eq!(
        fs::read(&db_path).expect("读原文件"),
        garbage,
        "打开失败不改写原文件"
    );

    let renamed = quarantine_database_files(tmp.dir(), "20261220-150000").expect("改名保留");
    assert_eq!(
        renamed,
        vec![
            "chronote.db.corrupt-20261220-150000".to_string(),
            "chronote.db.corrupt-20261220-150000-wal".to_string(),
            "chronote.db.corrupt-20261220-150000-shm".to_string(),
        ],
        "按 db / wal / shm 顺序改名"
    );
    assert!(!db_path.exists());
    assert_eq!(
        fs::read(tmp.dir().join("chronote.db.corrupt-20261220-150000")).expect("读保留文件"),
        garbage,
        "原内容完整保留"
    );
    assert_eq!(
        fs::read(tmp.dir().join("chronote.db.corrupt-20261220-150000-wal")).expect("读保留 wal"),
        b"fake-wal"
    );
    assert!(quarantine_database_files(tmp.dir(), "20261220-150000")
        .expect("无文件可改名")
        .is_empty());

    // 新库可以正常创建；再次遇到同名时间戳时自动追加序号而不覆盖旧的保留文件
    let fresh = Db::open(&db_path).expect("改名后新建空库");
    assert!(fresh.load_workspace().expect("空快照").tasks.is_empty());
    drop(fresh);
    fs::write(&db_path, b"corrupt again").expect("再次写坏文件");
    let renamed2 = quarantine_database_files(tmp.dir(), "20261220-150000").expect("第二次保留");
    assert_eq!(
        renamed2,
        vec!["chronote.db.corrupt-20261220-150000-2".to_string()]
    );
    assert_eq!(
        fs::read(tmp.dir().join("chronote.db.corrupt-20261220-150000")).expect("旧保留文件仍在"),
        garbage,
        "不覆盖此前保留的文件"
    );
}

#[test]
fn backup_includes_note_revisions_and_restores_them() {
    let mut t = TestDb::new();
    let note = t.db.create_note("初稿", "第一版正文", NOW).unwrap();
    t.db.update_note(&note.id, "二稿", "第二版正文", LATER)
        .unwrap();
    t.db.update_note(&note.id, "三稿", "第三版正文", LATER2)
        .unwrap();
    assert_eq!(t.db.list_note_revisions(&note.id).unwrap().len(), 2);

    let backup = t.tmp.dir().join("with-revisions.json");
    let created = t.db.create_backup(&backup, BACKUP_NOW, VERSION).unwrap();
    assert_eq!(created.counts.note_revisions, 2);
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    assert_eq!(value["version"], 4);
    assert_eq!(value["data"]["note_revisions"].as_array().unwrap().len(), 2);
    assert_eq!(
        value["data"]["note_revisions"][0]["created_at"], NOW,
        "历史版本按 note_id, created_at, id 升序规范化"
    );
    assert_eq!(
        value["data"]["note_revisions"][0]["body"], "第一版正文",
        "备份包含历史版本正文"
    );

    // 继续改当前笔记（多出一条历史），用备份恢复 → 历史回到备份时的状态
    t.db.update_note(&note.id, "四稿", "第四版正文", "2026-12-20T05:10:00.000Z")
        .unwrap();
    assert_eq!(t.db.list_note_revisions(&note.id).unwrap().len(), 3);
    let outcome =
        t.db.restore_backup(&backup, None, RESTORE_NOW, VERSION)
            .unwrap();
    assert_eq!(outcome.counts.note_revisions, 2);
    let restored = t.db.list_note_revisions(&note.id).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[0].excerpt, "第二版正文");
    assert_eq!(restored[1].excerpt, "第一版正文");
    let rev = t.db.get_note_revision(&note.id, &restored[1].id).unwrap();
    assert_eq!(rev.body, "第一版正文");

    // 打乱 note_revisions 顺序后仍可通过检查与恢复
    let mut shuffled: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    shuffled["data"]["note_revisions"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let reordered = t.tmp.dir().join("revisions-reordered.json");
    fs::write(&reordered, serde_json::to_vec(&shuffled).unwrap()).unwrap();
    assert_eq!(
        inspect_backup(&reordered).unwrap(),
        created.counts,
        "历史版本顺序不影响校验和"
    );
}

#[test]
fn backup_v1_without_revisions_restores_and_v1_with_revisions_is_rejected() {
    let mut t = TestDb::new();
    seed_full(&mut t.db);
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();

    // 模拟版本 1 旧备份：version=1、数据与数量统计都不含历史版本 / 笔记本 / 标签段
    // （结构段用 write_variant_for_test 清掉，校验和按 v1 的数据形状重算）
    let v1 = t.tmp.dir().join("v1.json");
    write_variant_for_test(&good, &v1, |d| {
        d.notebooks.clear();
        d.tags.clear();
        d.note_tags.clear();
        // v1 的笔记没有归属字段：清空后 serde 跳过序列化
        for note in &mut d.notes {
            note.notebook_id.clear();
        }
    })
    .unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&v1).unwrap()).unwrap();
    value["version"] = serde_json::Value::from(1);
    {
        let counts = value["counts"].as_object_mut().unwrap();
        for key in ["note_revisions", "notebooks", "tags", "note_tags"] {
            counts.remove(key);
        }
    }
    fs::write(&v1, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let counts = inspect_backup(&v1).expect("版本 1 旧备份仍可检查");
    assert_eq!(counts.note_revisions, 0);

    // 改动当前数据后，用版本 1 旧备份恢复
    let live =
        t.db.list_notes()
            .unwrap()
            .into_iter()
            .find(|n| n.deleted_at.is_none())
            .unwrap();
    t.db.update_note(&live.id, "现在的标题", "现在的正文", LATER)
        .unwrap();
    let outcome =
        t.db.restore_backup(&v1, None, RESTORE_NOW, VERSION)
            .unwrap();
    assert_eq!(outcome.counts, counts);
    let ws = t.db.load_workspace().unwrap();
    assert_eq!(ws.notes.len(), 2);
    let live_after = ws.notes.iter().find(|n| n.deleted_at.is_none()).unwrap();
    assert_eq!(live_after.title, "笔记甲");
    assert!(t.db.list_note_revisions(&live_after.id).unwrap().is_empty());
    // v1 备份的笔记没有归属：全部进默认笔记本
    assert_eq!(ws.notebooks.len(), 1);
    assert_eq!(ws.notebooks[0].name, "笔记");
    assert!(ws.notes.iter().all(|n| n.notebook_id == ws.notebooks[0].id));

    // 版本 1 的数据里出现 note_revisions → 拒绝
    let w = t.db.create_note("带历史", "正文", NOW).unwrap();
    t.db.update_note(&w.id, "带历史2", "正文2", LATER).unwrap();
    let revs_backup = t.tmp.dir().join("revs.json");
    t.db.create_backup(&revs_backup, BACKUP_NOW, VERSION)
        .unwrap();
    // 去掉版本 3 的结构段（重算校验和），只留下不该出现的历史版本
    let bad_path = t.tmp.dir().join("v1-with-revisions.json");
    write_variant_for_test(&revs_backup, &bad_path, |d| {
        d.notebooks.clear();
        d.tags.clear();
        d.note_tags.clear();
    })
    .unwrap();
    let mut bad: serde_json::Value = serde_json::from_slice(&fs::read(&bad_path).unwrap()).unwrap();
    bad["version"] = serde_json::Value::from(1);
    fs::write(&bad_path, serde_json::to_vec_pretty(&bad).unwrap()).unwrap();
    let err = inspect_backup(&bad_path).expect_err("版本 1 里带历史版本应被拒");
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("不应包含历史版本"), "{err}");

    // 版本 2 的数据里出现笔记本段 → 同样拒绝（历史版本段先去掉，只留下不该出现的结构）
    let bad2_path = t.tmp.dir().join("v2-with-notebooks.json");
    write_variant_for_test(&revs_backup, &bad2_path, |d| {
        d.note_revisions.clear();
    })
    .unwrap();
    let mut bad2: serde_json::Value =
        serde_json::from_slice(&fs::read(&bad2_path).unwrap()).unwrap();
    bad2["version"] = serde_json::Value::from(2);
    fs::write(&bad2_path, serde_json::to_vec_pretty(&bad2).unwrap()).unwrap();
    let err = inspect_backup(&bad2_path).expect_err("版本 2 里带笔记本应被拒");
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("不应包含笔记本或标签"), "{err}");
}

#[test]
fn backup_rejects_bad_or_dangling_note_revisions() {
    let mut t = TestDb::new();
    let note = t.db.create_note("标题", "正文", NOW).unwrap();
    t.db.update_note(&note.id, "标题2", "正文2", LATER).unwrap();
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();

    type Mutator = Box<dyn FnOnce(&mut BackupData)>;
    let cases: Vec<(&str, Mutator, &str)> = vec![
        (
            "bad-time.json",
            Box::new(|d| d.note_revisions[0].created_at = "2026-12-20 12:00:00".to_string()),
            "历史版本创建时间的格式不正确",
        ),
        (
            "dangling.json",
            Box::new(|d| d.note_revisions[0].note_id = "no-such-note".to_string()),
            "指向不存在的笔记",
        ),
        (
            "dup.json",
            Box::new(|d| {
                let clone = d.note_revisions[0].clone();
                d.note_revisions.push(clone);
            }),
            "历史版本标识重复",
        ),
        (
            "bad-title.json",
            Box::new(|d| d.note_revisions[0].title = " 带空白 ".to_string()),
            "历史版本标题含有首尾空白",
        ),
    ];
    for (name, mutate, expected) in cases {
        let path = t.tmp.dir().join(name);
        write_variant_for_test(&good, &path, mutate).expect("生成变体");
        let err = inspect_backup(&path).expect_err("无效历史版本被拒");
        assert_eq!(err.code(), "invalid_backup", "{name}");
        assert!(err.to_string().contains(expected), "{name}: {err}");
    }
}

#[test]
fn restoring_v2_backup_migrates_footers_into_structure() {
    // 造一个正文末尾带旧导入页脚的库，导出后改写成版本 2 的形状（无笔记本 / 标签段），
    // 恢复进有其它数据的库：页脚还原成真实的笔记本与标签、正文剥掉页脚、原文链接保留
    let mut t = TestDb::new();
    let link_line = "原文链接：[https://example.com/a](https://example.com/a)";
    t.db.create_note(
        "剪藏",
        &format!("剪藏正文\n{link_line}\n\n---\n*来自印象笔记 · 笔记本：工作 · 标签：甲、乙*"),
        NOW,
    )
    .unwrap();
    t.db.create_note(
        "空正文只有页脚",
        "\n\n---\n*来自印象笔记 · 笔记本：工作 · 标签：乙*",
        NOW,
    )
    .unwrap();
    t.db.create_note("没有页脚的", "普通正文", NOW).unwrap();

    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();
    let v2 = t.tmp.dir().join("v2.json");
    write_variant_for_test(&good, &v2, |d| {
        d.notebooks.clear();
        d.tags.clear();
        d.note_tags.clear();
        for note in &mut d.notes {
            note.notebook_id.clear();
        }
    })
    .unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&v2).unwrap()).unwrap();
    value["version"] = serde_json::Value::from(2);
    fs::write(&v2, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let counts = inspect_backup(&v2).expect("版本 2 备份可检查");
    assert_eq!(counts.notes, 3);

    // 当前库里有别的笔记本与标签：恢复必须整体替换，再按页脚重建结构
    let stale = t.db.notebook_create("会被清掉的笔记本", NOW).unwrap();
    t.db.note_tags_set(
        &t.db.list_notes().unwrap()[0].id,
        &["会被清掉的标签".to_string()],
        NOW,
    )
    .unwrap();
    let outcome =
        t.db.restore_backup(&v2, None, RESTORE_NOW, VERSION)
            .unwrap();
    assert_eq!(outcome.counts.notes, 3);

    let ws = t.db.load_workspace().unwrap();
    // 无页脚（与只有「来自印象笔记」没有笔记本名的页脚）的笔记进重建的默认「笔记」；
    // 页脚迁移出「工作」。stale 笔记本随整体替换消失。
    assert_eq!(ws.notebooks.len(), 2);
    assert_eq!(ws.notebooks[0].name, "工作");
    assert_eq!(ws.notebooks[0].notes, 2);
    assert_eq!(ws.notebooks[1].name, "笔记");
    assert_eq!(ws.notebooks[1].notes, 1, "无页脚的那条留在默认笔记本");
    let work_id = ws.notebooks[0].id.clone();
    let default_id = ws.notebooks[1].id.clone();
    // 标签：乙（2 条）、甲（1 条），stale 标签消失
    let tag_names: Vec<&str> = ws.tags.iter().map(|tg| tg.name.as_str()).collect();
    assert_eq!(tag_names, ["乙", "甲"], "按名字排序：{:?}", ws.tags);
    assert_eq!(ws.tags[0].notes, 2);
    assert_eq!(ws.tags[1].notes, 1);

    // 正文：页脚剥掉、原文链接保留；空正文清空；无页脚的不动
    let notes = t.db.list_notes().unwrap();
    let clipped_id = notes.iter().find(|n| n.title == "剪藏").unwrap().id.clone();
    let clipped = t.db.get_note(&clipped_id).unwrap().unwrap();
    assert_eq!(clipped.body, format!("剪藏正文\n{link_line}"));
    assert_eq!(clipped.notebook_id, work_id);
    assert_eq!(clipped.tags, ["乙", "甲"]);
    let bare_id = notes
        .iter()
        .find(|n| n.title == "空正文只有页脚")
        .unwrap()
        .id
        .clone();
    let bare = t.db.get_note(&bare_id).unwrap().unwrap();
    assert_eq!(bare.body, "", "只有页脚的正文清空");
    assert_eq!(bare.tags, ["乙"]);
    let plain_id = notes
        .iter()
        .find(|n| n.title == "没有页脚的")
        .unwrap()
        .id
        .clone();
    let plain = t.db.get_note(&plain_id).unwrap().unwrap();
    assert_eq!(plain.body, "普通正文");
    assert!(plain.tags.is_empty());
    assert_eq!(plain.notebook_id, default_id, "v2 笔记缺归属 → 默认笔记本");

    // 迁移后的默认笔记本仍是重建的「笔记」
    assert_eq!(t.db.default_notebook_id().unwrap(), default_id);
    assert!(
        !ws.notebooks.iter().any(|nb| nb.id == stale.id),
        "stale 笔记本已随整体替换消失"
    );
}

#[test]
fn backup_rejects_bad_or_dangling_structure() {
    let mut t = TestDb::new();
    let work = t.db.notebook_create("工作", NOW).unwrap();
    let note = t.db.create_note_in(&work.id, "标题", "正文", NOW).unwrap();
    t.db.note_move(&note.id, &work.id).unwrap();
    t.db.note_tags_set(&note.id, &["甲".to_string()], NOW)
        .unwrap();
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();

    type Mutator = Box<dyn FnOnce(&mut BackupData)>;
    let cases: Vec<(&str, Mutator, &str)> = vec![
        (
            "dangling-notebook.json",
            Box::new(|d| d.notes[0].notebook_id = "no-such-notebook".to_string()),
            "指向不存在的笔记本",
        ),
        (
            "bad-notebook-name.json",
            Box::new(|d| d.notebooks[0].name = " 带空白 ".to_string()),
            "笔记本名含有首尾空白",
        ),
        (
            "empty-notebook-name.json",
            Box::new(|d| d.notebooks[0].name = "   ".to_string()),
            "笔记本名不符合要求",
        ),
        (
            "bad-notebook-stamp.json",
            Box::new(|d| d.notebooks[0].created_at = "2026-12-20 05:00:00".to_string()),
            "笔记本创建时间的格式不正确",
        ),
        (
            "dup-notebook-id.json",
            Box::new(|d| {
                let clone = d.notebooks[0].clone();
                d.notebooks.push(clone);
            }),
            "笔记本标识重复",
        ),
        (
            "dup-notebook-name.json",
            Box::new(|d| {
                let clone = d.notebooks[0].clone();
                let mut renamed = clone;
                renamed.id = "another-id".to_string();
                d.notebooks.push(renamed);
            }),
            "笔记本名重复",
        ),
        (
            "dup-tag-name.json",
            Box::new(|d| {
                let clone = d.tags[0].clone();
                let mut renamed = clone;
                renamed.id = "another-tag-id".to_string();
                d.tags.push(renamed);
            }),
            "标签名重复",
        ),
        (
            "bad-tag-name.json",
            Box::new(|d| d.tags[0].name = String::new()),
            "标签名不符合要求",
        ),
        (
            "dangling-note-tag.json",
            Box::new(|d| {
                d.note_tags[0].tag_id = "no-such-tag".to_string();
            }),
            "标签关系指向不存在的标签",
        ),
        (
            "dangling-note-tag-note.json",
            Box::new(|d| {
                d.note_tags[0].note_id = "no-such-note".to_string();
            }),
            "标签关系指向不存在的笔记",
        ),
        (
            "dup-note-tag.json",
            Box::new(|d| {
                let clone = d.note_tags[0].clone();
                d.note_tags.push(clone);
            }),
            "重复的标签关系",
        ),
    ];
    for (name, mutate, expected) in cases {
        let path = t.tmp.dir().join(name);
        write_variant_for_test(&good, &path, mutate).expect("生成变体");
        let err = inspect_backup(&path).expect_err("无效结构被拒");
        assert_eq!(err.code(), "invalid_backup", "{name}");
        assert!(err.to_string().contains(expected), "{name}: {err}");
    }
}

#[test]
fn backup_roundtrip_keeps_notebooks_and_tags_exact() {
    let mut t = TestDb::new();
    let work = t.db.notebook_create("工作", LATER).unwrap();
    let life = t.db.notebook_create("生活", LATER2).unwrap();
    let n1 = t.db.create_note_in(&work.id, "甲", "正文甲", NOW).unwrap();
    let n2 = t.db.create_note_in(&life.id, "乙", "正文乙", NOW).unwrap();
    t.db.note_tags_set(&n1.id, &["核心".to_string(), "待整理".to_string()], NOW)
        .unwrap();
    t.db.note_tags_set(&n2.id, &["核心".to_string()], NOW)
        .unwrap();
    let original = t.db.load_workspace().unwrap();

    let backup = t.tmp.dir().join("with-structure.json");
    let created =
        t.db.create_backup(&backup, BACKUP_NOW, VERSION)
            .expect("创建备份");
    assert_eq!(created.counts.notebooks, 3, "默认「笔记」+ 工作 + 生活");
    assert_eq!(created.counts.tags, 2);
    assert_eq!(created.counts.note_tags, 3);

    // 改乱当前数据后恢复：笔记本 / 标签 / 归属 / 关系全部回到备份时
    t.db.notebook_rename(&work.id, "改名的").unwrap();
    t.db.tag_rename(&original.tags[0].id, "改名标签").unwrap();
    t.db.note_move(&n1.id, &life.id).unwrap();
    t.db.note_tags_set(&n1.id, &[], NOW).unwrap();
    assert_ne!(t.db.load_workspace().unwrap(), original);

    let outcome =
        t.db.restore_backup(&backup, None, RESTORE_NOW, VERSION)
            .expect("恢复");
    assert_eq!(outcome.counts, created.counts);
    assert_eq!(
        t.db.load_workspace().unwrap(),
        original,
        "笔记本 / 标签 / 归属 / 标签关系完整恢复"
    );

    // 打乱结构段顺序后仍可通过检查（读取时重新规范化）
    let mut shuffled: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    for key in ["notebooks", "tags", "note_tags"] {
        shuffled["data"][key]
            .as_array_mut()
            .expect("数组")
            .reverse();
    }
    let reordered = t.tmp.dir().join("structure-reordered.json");
    fs::write(&reordered, serde_json::to_vec(&shuffled).unwrap()).unwrap();
    assert_eq!(
        inspect_backup(&reordered).unwrap(),
        created.counts,
        "笔记本 / 标签顺序不影响校验和"
    );
}

#[test]
fn backup_roundtrip_keeps_note_links_exact() {
    let mut t = TestDb::new();
    let a = t.db.create_note("甲", "甲的正文", NOW).unwrap();
    let b =
        t.db.create_note(
            "乙",
            &format!("看 [《甲》](chronote-note://{}#h=第一章)", a.id),
            NOW,
        )
        .unwrap();
    let backup = t.tmp.dir().join("links.json");
    let created = t.db.create_backup(&backup, BACKUP_NOW, VERSION).unwrap();
    assert_eq!(created.counts.note_links, 1);
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    assert_eq!(value["version"], 4);
    assert_eq!(value["data"]["note_links"].as_array().unwrap().len(), 1);
    assert_eq!(value["data"]["note_links"][0]["anchor"], "h=第一章");

    // 改动索引（解除链接）后恢复 → 精确回到备份时的索引
    let (incoming, _) = t.db.note_links_around(&a.id).unwrap();
    t.db.note_link_remove(&incoming[0].id, LATER).unwrap();
    assert!(t.db.note_links_around(&a.id).unwrap().0.is_empty());
    let outcome =
        t.db.restore_backup(&backup, None, RESTORE_NOW, VERSION)
            .unwrap();
    assert_eq!(outcome.counts.note_links, 1);
    let (incoming, _) = t.db.note_links_around(&a.id).unwrap();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].from_note_id, b.id);
    assert_eq!(incoming[0].anchor, "h=第一章");
}

#[test]
fn restoring_v3_backup_backfills_links_without_footer_migration() {
    // v3 备份没有 note_links 段：恢复后按正文回填索引；
    // 而且 v3 备份恢复**不重跑**页脚迁移（from_v3 必须是字面量 >= 3，不能跟着 VERSION 走）
    let mut t = TestDb::new();
    let a = t.db.create_note("甲", "甲的正文", NOW).unwrap();
    let footer_like = "正文

---
*来自印象笔记 · 笔记本：工作 · 标签：甲*";
    t.db.create_note(
        "乙",
        &format!(
            "[甲](chronote-note://{})

{footer_like}",
            a.id
        ),
        NOW,
    )
    .unwrap();
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();
    let v3 = t.tmp.dir().join("v3.json");
    write_variant_for_test(&good, &v3, |d| d.note_links.clear()).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&v3).unwrap()).unwrap();
    value["version"] = serde_json::Value::from(3);
    fs::write(&v3, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    assert_eq!(
        inspect_backup(&v3).expect("版本 3 备份可检查").note_links,
        0
    );

    let outcome =
        t.db.restore_backup(&v3, None, RESTORE_NOW, VERSION)
            .unwrap();
    assert_eq!(outcome.counts.note_links, 0, "v3 备份本身没有链接段");
    let (incoming, _) = t.db.note_links_around(&a.id).unwrap();
    assert_eq!(incoming.len(), 1, "恢复后按正文回填索引");
    let notes = t.db.list_notes().unwrap();
    let src = notes.iter().find(|n| n.title == "乙").unwrap();
    let full = t.db.get_note(&src.id).unwrap().unwrap();
    assert!(
        full.body.contains("来自印象笔记"),
        "v3 备份恢复不重跑页脚迁移"
    );
    assert!(full.body.contains("chronote-note://"), "链接保留在正文里");
    // 也没有被当成页脚建出「工作」笔记本
    let ws = t.db.load_workspace().unwrap();
    assert_eq!(
        ws.notebooks.len(),
        1,
        "只有备份里的默认笔记本：{:?}",
        ws.notebooks
    );
}

#[test]
fn backup_rejects_bad_note_links_and_version3_with_links() {
    let mut t = TestDb::new();
    let a = t.db.create_note("甲", "正文", NOW).unwrap();
    let _b =
        t.db.create_note("乙", &format!("[甲](chronote-note://{})", a.id), NOW)
            .unwrap();
    let good = t.tmp.dir().join("good.json");
    t.db.create_backup(&good, BACKUP_NOW, VERSION).unwrap();

    // 1) 悬空目标
    let dangling = t.tmp.dir().join("dangling.json");
    write_variant_for_test(&good, &dangling, |d| {
        d.note_links[0].to_note_id = "nope".to_string();
    })
    .unwrap();
    let err = inspect_backup(&dangling).unwrap_err();
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("指向不存在的笔记"), "{err}");

    // 2) 重复的链接对（同来源同目标同锚）
    let dup = t.tmp.dir().join("dup.json");
    write_variant_for_test(&good, &dup, |d| {
        let clone = d.note_links[0].clone();
        let mut dup = clone;
        dup.id = "dup-link".to_string();
        d.note_links.push(dup);
    })
    .unwrap();
    let err = inspect_backup(&dup).unwrap_err();
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("重复的笔记链接"), "{err}");

    // 3) 版本 3 的备份带着链接段 → 拒绝（版本闸）
    let wrong = t.tmp.dir().join("v3-with-links.json");
    write_variant_for_test(&good, &wrong, |_| {}).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&wrong).unwrap()).unwrap();
    value["version"] = serde_json::Value::from(3);
    fs::write(&wrong, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let err = inspect_backup(&wrong).unwrap_err();
    assert_eq!(err.code(), "invalid_backup");
    assert!(err.to_string().contains("不应包含笔记链接"), "{err}");
}
