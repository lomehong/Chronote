//! 每日本地快照（技术方案 §25.2）：每天第一次「应当快照」的时刻，在数据目录下留一份完整的备份副本，
//! 只保留最新几份——应用连续迭代、新代码天天碰真实数据，不能只靠人记得去点「完整备份」。
//!
//! - 界面上叫「本地快照」。代码里不用 snapshot 这个词：本仓库里它指内存中的工作区快照（`Workspace`）。
//! - 快照就是普通的备份文件（格式 v2、校验和、先写临时文件再改名），恢复向导与「从备份恢复…」都能直接选它。
//! - `meta.auto_backup_enabled`：只有显式存了 `"0"` 才关（旧库升级后默认开）；`meta.auto_backup_last_day`
//!   记最近一次快照的本地日期；`meta.auto_backup_last_error` 记最近一次失败的原因（空串 = 没有失败）。
//! - 不改 `last_backup_at`：那是手工备份的时间。

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use chrono::Local;
use chronote_core::clock::{Clock, SystemClock};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::error::IpcError;
use crate::state::AppState;
use crate::tools::{db_meta_get, db_meta_set};

const META_ENABLED: &str = "auto_backup_enabled";
const META_LAST_DAY: &str = "auto_backup_last_day";
const META_LAST_ERROR: &str = "auto_backup_last_error";
/// 保留的最新快照份数。
const KEEP: usize = 7;
/// 快照文件名前缀；后面是本地时间 `YYYYMMDD-HHMMSS`（排序见 `list_files`）。
const PREFIX: &str = "chronote-auto-";

/// 本地快照的状态（设置窗口展示用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoBackupStatus {
    pub enabled: bool,
    /// 最近一次快照的本地日期（YYYY-MM-DD）；从未有过时为 None
    pub last_day: Option<String>,
    /// 快照目录
    pub dir: String,
    /// 现有的快照文件名，新的在前
    pub files: Vec<String>,
    /// 最近一次失败的原因；没有失败过为 None
    pub last_error: Option<String>,
}

pub fn backup_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

/// `meta.auto_backup_enabled` 的读取口径：只有显式存了 `"0"` 才是关闭（技术方案 §23.3 的同一口径）。
fn enabled_from_meta(raw: Option<&str>) -> bool {
    raw != Some("0")
}

fn local_day() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn in_recovery(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|state| {
            state
                .recovery
                .lock()
                .ok()
                .map(|recovery| recovery.is_some())
        })
        .unwrap_or(false)
}

/// 目录里的快照文件名，新的在前（按名字里的时间戳与序号排，不看文件时间：拷贝、还原过顺序也不变）。
fn list_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<((String, u32), String)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(PREFIX) && name.ends_with(".json") {
                Some((order_key(&name), name))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, name)| name).collect()
}

/// 排序键：名字里的时间戳与同一秒内的序号（`chronote-auto-20261224-080000.2.json` →
/// (`20261224-080000`, 2)；没有序号的算 1）。不能直接按整串排：`.2.json` 在字典序上反而排在
/// `.json` 前面。
fn order_key(name: &str) -> (String, u32) {
    let stem = name
        .strip_prefix(PREFIX)
        .unwrap_or(name)
        .trim_end_matches(".json");
    match stem.split_once('.') {
        Some((stamp, seq)) => (stamp.to_string(), seq.parse().unwrap_or(1)),
        None => (stem.to_string(), 1),
    }
}

/// 快照文件名：`chronote-auto-<stamp>.json`；同一秒内已经有过快照时接着用最大的序号往下排
/// （`.2.json`、`.3.json`…），既不覆盖已有的，也不复用被清理掉的低序号——否则新快照在名字上会排在
/// 旧快照前面，紧接着的清理就把它自己删掉。
fn unique_target(dir: &Path, stamp: &str) -> PathBuf {
    let mut next: u32 = 1;
    for name in list_files(dir) {
        let (existing, seq) = order_key(&name);
        if existing == stamp {
            next = next.max(seq.saturating_add(1)).max(2);
        }
    }
    loop {
        let name = if next == 1 {
            format!("{PREFIX}{stamp}.json")
        } else {
            format!("{PREFIX}{stamp}.{next}.json")
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
        // 只有别的进程恰好抢先写了同一个名字才会走到这里；序号涨满后退回「进程号 + 纳秒」保证唯一。
        match next.checked_add(1) {
            Some(higher) => next = higher,
            None => {
                return dir.join(format!(
                    "{PREFIX}{stamp}.{}-{}.json",
                    std::process::id(),
                    Local::now().timestamp_subsec_nanos()
                ))
            }
        }
    }
}

/// 只保留最新 `KEEP` 份，删掉更早的；返回删掉的份数。任何一项删除失败都只记日志。
fn prune(dir: &Path) -> usize {
    let names = list_files(dir);
    let mut removed = 0;
    for name in names.iter().skip(KEEP) {
        match std::fs::remove_file(dir.join(name)) {
            Ok(()) => removed += 1,
            Err(error) => crate::logging::warn(&format!("清理旧快照失败（{name}）：{error}")),
        }
    }
    removed
}

fn status(state: &AppState) -> Result<AutoBackupStatus, IpcError> {
    let enabled = enabled_from_meta(db_meta_get(state, META_ENABLED)?.as_deref());
    let last_day = db_meta_get(state, META_LAST_DAY)?;
    let last_error = db_meta_get(state, META_LAST_ERROR)?.filter(|text| !text.trim().is_empty());
    let dir = backup_dir(&state.data_dir);
    Ok(AutoBackupStatus {
        enabled,
        last_day,
        dir: dir.display().to_string(),
        files: list_files(&dir),
        last_error,
    })
}

/// 创建一份快照并修剪旧的。调用方已经判断过「今天该不该做」。
fn create(app: &AppHandle) -> Result<(), IpcError> {
    let state = app.state::<AppState>();
    let now = SystemClock.stamp();
    let epoch = state.backup_epoch.load(Ordering::SeqCst);
    // 锁内只捕获一致数据；序列化、校验和与文件写入在锁外进行（P6，与完整备份相同）。
    let capture = {
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.capture_backup().map_err(IpcError::from)?
    };
    let dir = backup_dir(&state.data_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| IpcError::storage(format!("无法创建快照目录（{}）：{e}", dir.display())))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let target = unique_target(&dir, &stamp);
    let created = capture
        .write(&target, &now, env!("CARGO_PKG_VERSION"))
        .map_err(IpcError::from)?;
    let pruned = prune(&dir);
    // 恢复可能已经发生：旧快照不该把「今天已做」记到恢复后的库上。
    if state.backup_epoch.load(Ordering::SeqCst) == epoch {
        db_meta_set(&state, META_LAST_DAY, &local_day())?;
        db_meta_set(&state, META_LAST_ERROR, "")?;
    }
    crate::logging::info(&format!(
        "本地快照已创建：{}（任务 {}、笔记 {}、历史版本 {}）；清理旧快照 {pruned} 份",
        created.path.display(),
        created.counts.tasks,
        created.counts.notes,
        created.counts.note_revisions,
    ));
    Ok(())
}

fn record_failure(app: &AppHandle, message: &str) {
    crate::logging::error(&format!("本地快照失败：{message}"));
    let state = app.state::<AppState>();
    let _ = db_meta_set(&state, META_LAST_ERROR, message);
}

/// 到了该做快照的时候（开启、不在恢复向导、今天还没做过）就做一份；失败只记录，不影响任何功能。
/// 启动后在后台线程调用一次，之后由更新循环定期调用。
pub fn run_if_due(app: &AppHandle) {
    let due = || -> Result<bool, IpcError> {
        if in_recovery(app) {
            return Ok(false);
        }
        let state = app.state::<AppState>();
        let enabled = enabled_from_meta(db_meta_get(&state, META_ENABLED)?.as_deref());
        let done_today =
            db_meta_get(&state, META_LAST_DAY)?.as_deref() == Some(local_day().as_str());
        Ok(enabled && !done_today)
    };
    match due().and_then(|needed| if needed { create(app) } else { Ok(()) }) {
        Ok(()) => {}
        Err(error) => record_failure(app, &error.message),
    }
}

/// 立即创建一份快照（不看开关与日期）；失败如实返回。
fn run_now(app: &AppHandle) -> Result<(), IpcError> {
    create(app).inspect_err(|error| record_failure(app, &error.message))
}

/// 应用启动后在后台线程做一次当天的快照；不拖慢启动。
pub fn spawn_startup(app: &AppHandle) {
    let handle = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("chronote-auto-backup".to_string())
        .spawn(move || run_if_due(&handle))
    {
        crate::logging::error(&format!("无法启动本地快照线程：{error}"));
    }
}

// ---------- IPC 命令 ----------

#[tauri::command]
pub fn auto_backup_status_get(app: AppHandle) -> Result<AutoBackupStatus, IpcError> {
    status(&app.state::<AppState>())
}

/// 保存开关；打开时顺手检查今天该不该做一份。
#[tauri::command]
pub async fn auto_backup_enabled_set(
    app: AppHandle,
    enabled: bool,
) -> Result<AutoBackupStatus, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        db_meta_set(
            &app.state::<AppState>(),
            META_ENABLED,
            if enabled { "1" } else { "0" },
        )?;
        if enabled {
            run_if_due(&app);
        }
        status(&app.state::<AppState>())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台保存快照设置失败：{e}")))?
}

#[tauri::command]
pub async fn auto_backup_run_now(app: AppHandle) -> Result<AutoBackupStatus, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        run_now(&app)?;
        status(&app.state::<AppState>())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台快照任务失败：{e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时目录下的一个独一文件名（测试用；调用方负责删除）。
    fn temp_test_dir(tag: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "chronote-test-autobackup-{tag}-{}-{unique}",
            std::process::id()
        ))
    }

    #[test]
    fn enabled_unless_explicitly_turned_off() {
        assert!(enabled_from_meta(None));
        assert!(enabled_from_meta(Some("1")));
        assert!(enabled_from_meta(Some("yes")));
        assert!(enabled_from_meta(Some("")));
        assert!(!enabled_from_meta(Some("0")));
    }

    #[test]
    fn files_are_listed_newest_first_and_only_our_prefix() {
        let dir = temp_test_dir("list");
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "chronote-auto-20261201-080000.json",
            "chronote-auto-20261224-080000.json",
            "chronote-auto-20261210-080000.json",
            "chronote-manual-backup.json",
            "chronote-auto-20261202-080000.tmp",
        ] {
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        std::fs::create_dir_all(dir.join("chronote-auto-folder.json")).unwrap();
        assert_eq!(
            list_files(&dir),
            vec![
                "chronote-auto-20261224-080000.json",
                "chronote-auto-20261210-080000.json",
                "chronote-auto-20261201-080000.json",
            ]
        );
        assert!(list_files(&dir.join("missing")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn target_names_do_not_overwrite_and_keep_time_order() {
        let dir = temp_test_dir("target");
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_target(&dir, "20261224-080000");
        assert_eq!(
            first.file_name().unwrap().to_string_lossy(),
            "chronote-auto-20261224-080000.json"
        );
        std::fs::write(&first, "{}").unwrap();
        let second = unique_target(&dir, "20261224-080000");
        std::fs::write(&second, "{}").unwrap();
        let third = unique_target(&dir, "20261224-080000");
        std::fs::write(&third, "{}").unwrap();
        // 三份都在；按「新的在前」排序时先创建的排最后。
        assert_eq!(
            list_files(&dir),
            vec![
                "chronote-auto-20261224-080000.3.json",
                "chronote-auto-20261224-080000.2.json",
                "chronote-auto-20261224-080000.json",
            ]
        );
        // 与更早 / 更晚的快照混在一起：先比时间戳，同一秒内再比序号。
        std::fs::write(dir.join("chronote-auto-20261224-075959.json"), "{}").unwrap();
        std::fs::write(dir.join("chronote-auto-20261224-080001.json"), "{}").unwrap();
        assert_eq!(
            list_files(&dir),
            vec![
                "chronote-auto-20261224-080001.json",
                "chronote-auto-20261224-080000.3.json",
                "chronote-auto-20261224-080000.2.json",
                "chronote-auto-20261224-080000.json",
                "chronote-auto-20261224-075959.json",
            ]
        );
        // 清理掉低序号之后，新快照接着最大序号往下排（不复用空出来的名字），创建后仍排在同一秒的最前。
        std::fs::remove_file(dir.join("chronote-auto-20261224-080000.json")).unwrap();
        std::fs::remove_file(dir.join("chronote-auto-20261224-080000.2.json")).unwrap();
        let fourth = unique_target(&dir, "20261224-080000");
        assert_eq!(
            fourth.file_name().unwrap().to_string_lossy(),
            "chronote-auto-20261224-080000.4.json"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn prune_keeps_the_newest_seven() {
        let dir = temp_test_dir("prune");
        std::fs::create_dir_all(&dir).unwrap();
        for day in 1..=10 {
            let name = format!("chronote-auto-202612{day:02}-080000.json");
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        std::fs::write(dir.join("chronote-manual-backup.json"), "{}").unwrap();
        assert_eq!(prune(&dir), 3);
        let kept = list_files(&dir);
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept[0], "chronote-auto-20261210-080000.json");
        assert_eq!(kept[KEEP - 1], "chronote-auto-20261204-080000.json");
        // 手工备份不受影响；再修剪一次没有可删的。
        assert!(dir.join("chronote-manual-backup.json").exists());
        assert_eq!(prune(&dir), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
