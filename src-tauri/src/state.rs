//! 应用状态（技术方案 5.1）：唯一的写连接 + 最后一次成功提交的快照。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;

use chronote_core::workspace::Workspace;
use chronote_storage::Db;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_process::AgentRuntime;
use crate::updater::UpdateStatus;
use crate::web::WebRuntime;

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

/// 高风险操作确认请求（移入回收站 / 永久删除等）：后端等待用户在主窗口点「允许」或「拒绝」。
#[derive(Debug, Clone, Serialize)]
pub struct ConfirmationInfo {
    pub id: String,
    /// 来源："assistant"（内置助手）| "mcp"（本地 MCP 客户端）
    pub source: String,
    pub tool: String,
    pub title: String,
    pub detail: String,
    pub created_at: String,
}

/// 等待中的确认：信息 + 唤醒等待线程的通道。
pub struct PendingConfirmation {
    pub info: ConfirmationInfo,
    pub sender: Sender<bool>,
}

/// 本地 MCP HTTP 服务运行时句柄（仅监听 127.0.0.1）。
pub struct McpRuntime {
    pub shutdown: Arc<AtomicBool>,
    pub join: Option<JoinHandle<()>>,
}

/// 一次助手工具执行的完整记录（第四批 §27）：完整结果只在本壳网关处出现，
/// 记下来随回合结果回填到展示条目，工具行才能展开看参数与结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolTrace {
    pub name: String,
    pub args: Value,
    /// 结果文本（成功为 JSON 的紧凑串，失败为错误信息）；截到 8 KiB。
    pub result: String,
    pub ok: bool,
}

/// 一回合内工具执行的顺序日志：网关写入，`send_message` 取走并按顺序拼到工具条目上。
#[derive(Default)]
pub struct ToolTraceLog {
    traces: Vec<ToolTrace>,
}

pub const TOOL_TRACE_LIMIT: usize = 50;
/// 结果文本上限（字节）。
pub const TOOL_TRACE_RESULT_MAX: usize = 8 * 1024;

impl ToolTraceLog {
    pub fn push(&mut self, trace: ToolTrace) {
        if self.traces.len() >= TOOL_TRACE_LIMIT {
            self.traces.remove(0);
        }
        self.traces.push(trace);
    }

    /// 取走全部记录（清空）。
    pub fn take(&mut self) -> Vec<ToolTrace> {
        std::mem::take(&mut self.traces)
    }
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
    /// 等待用户决定的高风险 Agent 操作（内置助手与 MCP 共用）。
    pub pending_confirmations: Mutex<HashMap<String, PendingConfirmation>>,
    pub next_confirm_id: AtomicU64,
    /// 备份/恢复操作代次：恢复会递增，旧备份不得覆盖恢复后的 `last_backup_at`（P6）。
    pub backup_epoch: AtomicU64,
    /// 本地 MCP 服务句柄（未启用 / 未运行为 None）。
    pub mcp: Mutex<Option<McpRuntime>>,
    /// 在线升级状态（设置窗口与主窗口经事件 / 命令读取）。
    pub update: Mutex<UpdateStatus>,
    /// 是否已有一次更新检查 / 安装流程在进行（防止并发触发）。
    pub update_running: AtomicBool,
    /// 内置助手的工具网关与 rig-harness 助手进程运行态。
    pub agent: Mutex<AgentRuntime>,
    /// 本回合助手工具执行的顺序日志（第四批 §27）：网关写入，回合结束时取走回填展示条目。
    pub agent_tool_log: Mutex<ToolTraceLog>,
    /// 助手专用本机浏览器运行态（按需启动；退出 / 关闭开关时回收）。
    pub web: Mutex<WebRuntime>,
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
            pending_confirmations: Mutex::new(HashMap::new()),
            next_confirm_id: AtomicU64::new(1),
            backup_epoch: AtomicU64::new(0),
            mcp: Mutex::new(None),
            update: Mutex::new(UpdateStatus::default()),
            update_running: AtomicBool::new(false),
            agent: Mutex::new(AgentRuntime::default()),
            agent_tool_log: Mutex::new(ToolTraceLog::default()),
            web: Mutex::new(WebRuntime::default()),
        }
    }
}
