//! 应用状态（技术方案 5.1）：唯一的写连接 + 最后一次成功提交的快照。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, RwLock};

use chronote_core::workspace::Workspace;
use chronote_storage::Db;
use serde::{Deserialize, Serialize};

/// 「打开设置窗口」请求：首次创建窗口时暂存在状态里，由设置窗口启动后取走；
/// 窗口已存在时改为发 `settings-open` 事件（见 commands::open_settings）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsOpenRequest {
    pub view: Option<String>,
    pub trash_kind: Option<String>,
}

/// 数据无法打开时的恢复信息：原数据库文件已改名保留，当前是新建的空库（技术方案 7.5）。
#[derive(Debug, Clone)]
pub struct RecoveryInfo {
    pub quarantined_files: Vec<String>,
}

pub struct AppState {
    /// 数据目录（`%LOCALAPPDATA%\com.chronote.app`）
    pub data_dir: PathBuf,
    /// 写连接：保持打开即保持独占锁（单实例兜底，5.6-2）。S1 起写命令经它执行事务。
    pub db: Mutex<Db>,
    /// 快照：启动时装载，每次写事务提交成功后整体替换；页面看到的永远是最后一次成功提交。
    pub snapshot: RwLock<Workspace>,
    /// 设置窗口尚未取走的打开请求（首次打开设置窗口时用）。
    pub pending_settings: Mutex<Option<SettingsOpenRequest>>,
    /// 启动时发现数据无法打开并已保留原文件（恢复向导用）；正常启动为 None。
    pub recovery: Mutex<Option<RecoveryInfo>>,
    /// 设置窗口发起备份 / 恢复前的跨窗口保存请求：request_id → 等待主窗口回应的通道。
    pub pending_flush: Mutex<HashMap<u64, Sender<bool>>>,
    pub next_flush_id: AtomicU64,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        db: Db,
        snapshot: Workspace,
        recovery: Option<RecoveryInfo>,
    ) -> AppState {
        AppState {
            data_dir,
            db: Mutex::new(db),
            snapshot: RwLock::new(snapshot),
            pending_settings: Mutex::new(None),
            recovery: Mutex::new(recovery),
            pending_flush: Mutex::new(HashMap::new()),
            next_flush_id: AtomicU64::new(1),
        }
    }
}
