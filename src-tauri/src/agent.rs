//! 内置 AI 助手：模型配置（OpenAI 兼容 / Anthropic）、展示会话持久化与确认命令。
//!
//! 模型调用循环、会话恢复与上下文压缩由独立进程 `chronote-agent`（rig-harness）负责；
//! 这里只保存界面展示记录、管理配置，并经 `agent_process` 把用户消息转发给助手进程。
//! 前端不直接联网；API Key 只存本机 `meta`（不进备份、不返回前端明文）。

use std::time::Duration;

use chronote_core::clock::{Clock, SystemClock};
use chronote_core::ids::new_id;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::IpcError;
use crate::mcp;
use crate::state::{AppState, ConfirmationInfo, ToolTrace};
use crate::tools::{self, db_meta_get, db_meta_set, list_pending_confirmations, tool_defs};

const META_PROVIDER: &str = "agent_provider";
const META_BASE_URL: &str = "agent_base_url";
const META_MODEL: &str = "agent_model";
const META_API_KEY: &str = "agent_api_key";
const META_SESSION: &str = "agent_session";
/// 多会话存储（第四批 §27）：`{active, sessions: [...]}`；旧键 META_SESSION 只用于迁移。
const META_SESSIONS: &str = "agent_sessions";
/// 自定义模型的上下文窗口（tokens，第四批 §27）：设置后 rig 侧长对话自动压缩才有时机。
const META_CONTEXT_WINDOW: &str = "agent_context_window";
pub const META_WEB_ENABLED: &str = "agent_web_enabled";
pub const META_BROWSER_ENABLED: &str = "agent_browser_enabled";
const MAX_MESSAGE_CHARS: usize = 8000;
const MAX_DISPLAY_MESSAGES: usize = 200;
/// 上下文窗口的合法范围：低于 1024 没有意义，超过 200 万超出常见端点。
const CONTEXT_WINDOW_MIN: u32 = 1024;
const CONTEXT_WINDOW_MAX: u32 = 2_000_000;

pub(crate) fn parse_context_window(raw: &str) -> Result<Option<u32>, IpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: u32 = trimmed
        .parse()
        .map_err(|_| validation_err("上下文窗口需为整数（tokens）"))?;
    if !(CONTEXT_WINDOW_MIN..=CONTEXT_WINDOW_MAX).contains(&value) {
        return Err(validation_err(
            "上下文窗口需在 1024 - 2,000,000 tokens 之间",
        ));
    }
    Ok(Some(value))
}

fn default_base_url(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "https://api.anthropic.com/v1",
        _ => "https://api.openai.com/v1",
    }
}

fn default_model(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "claude-sonnet-4-5",
        _ => "gpt-4o-mini",
    }
}

/// 联网检索与网页读取工具是否启用（默认启用；设置里关掉写 "0"）。
pub(crate) fn web_tools_enabled(state: &AppState) -> bool {
    let raw = db_meta_get(state, META_WEB_ENABLED).ok().flatten();
    raw.as_deref() != Some("0")
}

/// 本机浏览器操作工具是否启用（默认启用；设置里关掉写 "0"）。
pub(crate) fn browser_tools_enabled(state: &AppState) -> bool {
    let raw = db_meta_get(state, META_BROWSER_ENABLED).ok().flatten();
    raw.as_deref() != Some("0")
}

fn normalize_provider(raw: Option<&str>) -> String {
    match raw {
        Some("anthropic") => "anthropic".to_string(),
        _ => "openai".to_string(),
    }
}

fn agent_err(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "agent_error",
        message: message.into(),
        field: None,
        rule: None,
    }
}

fn validation_err(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "validation",
        message: message.into(),
        field: None,
        rule: None,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ProviderSettings {
    pub(crate) provider: String,
    pub(crate) base_url: String,
    pub(crate) model: String,
    pub(crate) api_key: String,
    /// 自定义模型的上下文窗口（tokens）；None = 未设置（长对话不自动压缩）。
    pub(crate) context_window: Option<u32>,
}

impl ProviderSettings {
    pub(crate) fn configured(&self) -> bool {
        !self.api_key.trim().is_empty()
            && !self.model.trim().is_empty()
            && !self.base_url.trim().is_empty()
    }
}

pub(crate) fn load_provider_settings(state: &AppState) -> Result<ProviderSettings, IpcError> {
    let provider = normalize_provider(db_meta_get(state, META_PROVIDER)?.as_deref());
    let base_url = db_meta_get(state, META_BASE_URL)?
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_base_url(&provider).to_string());
    let model = db_meta_get(state, META_MODEL)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_model(&provider).to_string());
    let api_key = db_meta_get(state, META_API_KEY)?.unwrap_or_default();
    // 存进 meta 前已经过校验；这里读出越界或非数字的值按「未设置」处理，不让手改的数据挡住启动。
    let context_window = db_meta_get(state, META_CONTEXT_WINDOW)?
        .and_then(|raw| parse_context_window(&raw).ok())
        .flatten();
    Ok(ProviderSettings {
        provider,
        base_url,
        model,
        api_key,
        context_window,
    })
}

/// 常用模型预设（第四批 §27）：都是 OpenAI 兼容端点；URL 放在壳侧（ui/src 不出现 URL 字面量）。
#[derive(Debug, Clone, Serialize)]
pub struct AgentPreset {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
}

pub fn agent_presets() -> Vec<AgentPreset> {
    vec![
        AgentPreset {
            id: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            model: "deepseek-chat".to_string(),
        },
        AgentPreset {
            id: "kimi".to_string(),
            name: "Kimi".to_string(),
            base_url: "https://api.moonshot.cn/v1".to_string(),
            model: "kimi-k3.1-pro".to_string(),
        },
        AgentPreset {
            id: "zhipu".to_string(),
            name: "智谱 GLM".to_string(),
            base_url: "https://open.bigmodel.cn/api/paas/v4".to_string(),
            model: "glm-4.6".to_string(),
        },
        AgentPreset {
            id: "ollama".to_string(),
            name: "Ollama 本地".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            model: String::new(),
        },
    ]
}

/// 返回给设置窗口的视图：API Key 只给是否已保存与尾号提示，绝不返回明文。
#[derive(Debug, Clone, Serialize)]
pub struct AgentSettingsView {
    pub provider: String,
    pub base_url: String,
    pub default_base_url: String,
    pub model: String,
    pub default_model: String,
    pub has_api_key: bool,
    pub api_key_hint: Option<String>,
    pub configured: bool,
    pub mcp_enabled: bool,
    pub mcp_running: bool,
    pub mcp_port: u16,
    pub mcp_token: String,
    pub mcp_url: String,
    pub bridge_exe: String,
    pub bridge_command: String,
    pub web_enabled: bool,
    pub browser_enabled: bool,
    /// 自定义模型的上下文窗口（tokens）；None = 未设置。
    pub context_window: Option<u32>,
    /// 常用模型预设（第四批 §27）：点一下填 Base URL 与示例模型名。
    pub presets: Vec<AgentPreset>,
    /// 检测到的本机浏览器名称（Microsoft Edge / Google Chrome）；未找到为 null
    pub browser_available: Option<String>,
}

fn build_settings_view(state: &AppState) -> Result<AgentSettingsView, IpcError> {
    let settings = load_provider_settings(state)?;
    let has_api_key = !settings.api_key.trim().is_empty();
    let api_key_hint = if has_api_key {
        let chars: Vec<char> = settings.api_key.chars().collect();
        let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
        Some(format!("••••{tail}"))
    } else {
        None
    };
    let mcp_enabled = db_meta_get(state, mcp::META_MCP_ENABLED)?.as_deref() == Some("1");
    let mcp_port = db_meta_get(state, mcp::META_MCP_PORT)?
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p >= 1024)
        .unwrap_or(mcp::DEFAULT_PORT);
    let mcp_token = db_meta_get(state, mcp::META_MCP_TOKEN)?.unwrap_or_default();
    let mcp_running = state
        .mcp
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    let bridge_exe = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "chronote.exe".to_string());
    let bridge_command = format!("\"{bridge_exe}\" --mcp-bridge");
    let web_enabled = web_tools_enabled(state);
    let browser_enabled = browser_tools_enabled(state);
    let browser_available = crate::web::browser_availability();
    Ok(AgentSettingsView {
        default_base_url: default_base_url(&settings.provider).to_string(),
        default_model: default_model(&settings.provider).to_string(),
        configured: settings.configured(),
        provider: settings.provider,
        base_url: settings.base_url,
        model: settings.model,
        has_api_key,
        api_key_hint,
        mcp_enabled,
        mcp_running,
        mcp_port,
        mcp_url: format!("http://127.0.0.1:{mcp_port}/mcp"),
        mcp_token,
        bridge_exe,
        bridge_command,
        web_enabled,
        browser_enabled,
        context_window: settings.context_window,
        presets: agent_presets(),
        browser_available,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayMessage {
    pub id: String,
    /// "user" | "assistant" | "tool" | "error"
    pub role: String,
    pub text: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    /// 工具行的执行明细（第四批 §27）：完整参数与结果，随会话持久化，历史回合也能展开。
    #[serde(default)]
    pub detail: Option<ToolTrace>,
    pub created_at: String,
}

/// 一个助手会话的展示记录（第四批 §27 多会话）：id 也是 rig 会话子目录名。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConversation {
    pub id: String,
    /// 列表里显示的名字：本会话第一条用户消息的前 20 个字符。
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub display: Vec<DisplayMessage>,
    /// 展示记录是否被裁剪过（超过 200 条的旧消息不再显示）。
    #[serde(default)]
    pub display_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredSessions {
    #[serde(default)]
    active: String,
    #[serde(default)]
    sessions: Vec<StoredConversation>,
}

/// 会话列表的界面摘要（不含消息）。
#[derive(Debug, Clone, Serialize)]
pub struct AgentSessionSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentUiState {
    pub configured: bool,
    pub provider: String,
    pub model: String,
    pub messages: Vec<DisplayMessage>,
    /// 展示记录被裁剪过（较早的消息不再显示）。
    pub display_truncated: bool,
    /// 全部会话（第四批 §27），按创建时间升序。
    pub sessions: Vec<AgentSessionSummary>,
    pub active_session: String,
    pub pending: Vec<ConfirmationInfo>,
}

/// 旧版单会话（meta.agent_session，v0.2.x 的存储形态）：只用于迁移到多会话存储。
#[derive(Debug, Clone, serde::Deserialize, Default)]
struct LegacySession {
    #[serde(default)]
    display: Vec<DisplayMessage>,
    #[serde(default)]
    display_truncated: bool,
}

fn conversation_title(display: &[DisplayMessage]) -> String {
    let first_user = display
        .iter()
        .find(|message| message.role == "user")
        .map(|message| message.text.clone())
        .unwrap_or_default();
    let title: String = first_user.chars().take(20).collect();
    if title.is_empty() {
        "新对话".to_string()
    } else {
        title
    }
}

fn load_sessions(state: &AppState) -> Result<StoredSessions, IpcError> {
    let raw = db_meta_get(state, META_SESSIONS)?.unwrap_or_default();
    if !raw.trim().is_empty() {
        if let Ok(sessions) = serde_json::from_str::<StoredSessions>(&raw) {
            return Ok(sessions);
        }
    }
    // 旧版单会话（meta.agent_session）迁移为一个会话；迁走后旧键清空。
    let old = db_meta_get(state, META_SESSION)?.unwrap_or_default();
    if let Ok(old_session) = serde_json::from_str::<LegacySession>(&old) {
        if !old_session.display.is_empty() {
            let id = new_id();
            let now = SystemClock.stamp();
            let sessions = StoredSessions {
                active: id.clone(),
                sessions: vec![StoredConversation {
                    id,
                    title: conversation_title(&old_session.display),
                    created_at: now.clone(),
                    updated_at: now,
                    display: old_session.display,
                    display_truncated: old_session.display_truncated,
                }],
            };
            save_sessions(state, &sessions)?;
            db_meta_set(state, META_SESSION, "")?;
            return Ok(sessions);
        }
    }
    Ok(StoredSessions::default())
}

fn save_sessions(state: &AppState, sessions: &StoredSessions) -> Result<(), IpcError> {
    let text =
        serde_json::to_string(sessions).map_err(|e| agent_err(format!("保存会话失败：{e}")))?;
    db_meta_set(state, META_SESSIONS, &text)
}

/// 取当前会话的下标；列表为空或指针失效时新建一个空会话并设为当前（只在要写的时候调用）。
fn ensure_active(sessions: &mut StoredSessions) -> usize {
    if let Some(index) = sessions
        .sessions
        .iter()
        .position(|session| session.id == sessions.active)
    {
        return index;
    }
    let id = new_id();
    let now = SystemClock.stamp();
    sessions.sessions.push(StoredConversation {
        id: id.clone(),
        title: "新对话".to_string(),
        created_at: now.clone(),
        updated_at: now,
        display: Vec::new(),
        display_truncated: false,
    });
    sessions.active = id;
    sessions.sessions.len() - 1
}

fn trim_display(session: &mut StoredConversation) {
    if session.display.len() > MAX_DISPLAY_MESSAGES {
        let excess = session.display.len() - MAX_DISPLAY_MESSAGES;
        session.display.drain(0..excess);
        session.display_truncated = true;
    }
}

fn push_display(
    session: &mut StoredConversation,
    role: &str,
    text: String,
    tool_name: Option<String>,
    detail: Option<ToolTrace>,
) {
    session.display.push(DisplayMessage {
        id: new_id(),
        role: role.to_string(),
        text,
        tool_name,
        detail,
        created_at: SystemClock.stamp(),
    });
    session.updated_at = SystemClock.stamp();
    session.title = conversation_title(&session.display);
    trim_display(session);
}

/// 对话列表给界面的摘要：最近用过的排在最前（时间戳是 UTC RFC 3339，按字符串比较即按时间；
/// 同一时刻按创建先后）。排序口径在这里定，前端照此展示。
fn session_summaries(sessions: &StoredSessions) -> Vec<AgentSessionSummary> {
    let mut list: Vec<AgentSessionSummary> = sessions
        .sessions
        .iter()
        .map(|session| AgentSessionSummary {
            id: session.id.clone(),
            title: session.title.clone(),
            created_at: session.created_at.clone(),
            updated_at: session.updated_at.clone(),
            message_count: session.display.len(),
        })
        .collect();
    list.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(a.created_at.cmp(&b.created_at))
    });
    list
}

fn ui_state(
    state: &AppState,
    settings: &ProviderSettings,
    sessions: &StoredSessions,
) -> AgentUiState {
    let active = sessions
        .sessions
        .iter()
        .find(|session| session.id == sessions.active);
    AgentUiState {
        configured: settings.configured(),
        provider: settings.provider.clone(),
        model: settings.model.clone(),
        messages: active.map(|s| s.display.clone()).unwrap_or_default(),
        display_truncated: active.map(|s| s.display_truncated).unwrap_or(false),
        sessions: session_summaries(sessions),
        active_session: sessions.active.clone(),
        pending: list_pending_confirmations(state),
    }
}

// ---------- 设置命令 ----------

#[tauri::command]
pub fn agent_settings_get(state: State<'_, AppState>) -> Result<AgentSettingsView, IpcError> {
    build_settings_view(&state)
}

#[tauri::command]
pub async fn agent_settings_set(
    app: AppHandle,
    provider: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    clear_api_key: bool,
    // 上下文窗口（tokens）；None = 不修改，Some("") = 清除，Some(n) = 设置。
    context_window: Option<String>,
) -> Result<AgentSettingsView, IpcError> {
    let provider = provider.trim().to_string();
    if !matches!(provider.as_str(), "openai" | "anthropic") {
        return Err(validation_err(
            "模型提供方只能是 openai（OpenAI 兼容）或 anthropic",
        ));
    }
    let raw_base = base_url.trim().trim_end_matches('/').to_string();
    let base_url = if raw_base.is_empty() {
        default_base_url(&provider).to_string()
    } else {
        let lower = raw_base.to_ascii_lowercase();
        let scheme_ok = (lower.starts_with("http://") && raw_base.len() > "http://".len())
            || (lower.starts_with("https://") && raw_base.len() > "https://".len());
        if !scheme_ok
            || raw_base
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(validation_err(
                "Base URL 需以 http:// 或 https:// 开头，且不含空白",
            ));
        }
        raw_base
    };
    let raw_model = model.trim().to_string();
    let model = if raw_model.is_empty() {
        default_model(&provider).to_string()
    } else {
        if raw_model.chars().count() > 200 {
            return Err(validation_err("模型名称过长（最多 200 字）"));
        }
        raw_model
    };
    let new_key = api_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // None = 保持不变；Some 走统一校验（空串 = 清除）。
    let new_window = match context_window {
        None => None,
        Some(raw) => Some(parse_context_window(&raw)?),
    };

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        {
            let mut db = state
                .db
                .lock()
                .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
            db.meta_set(META_PROVIDER, &provider)
                .map_err(IpcError::from)?;
            db.meta_set(META_BASE_URL, &base_url)
                .map_err(IpcError::from)?;
            db.meta_set(META_MODEL, &model).map_err(IpcError::from)?;
            if clear_api_key {
                db.meta_set(META_API_KEY, "").map_err(IpcError::from)?;
            } else if let Some(key) = new_key {
                db.meta_set(META_API_KEY, &key).map_err(IpcError::from)?;
            }
            if let Some(window) = new_window {
                let text = window.map(|value| value.to_string()).unwrap_or_default();
                db.meta_set(META_CONTEXT_WINDOW, &text)
                    .map_err(IpcError::from)?;
            }
        }
        // 配置变化后停掉旧的助手进程（下次发送按新配置重拉）。
        // 第四批 §27 起**不再清会话**：换模型 / Base URL / 提供方保留全部会话，
        // 工具清单漂移由能力变化提示兜底。
        crate::agent_process::restart_on_settings_changed(&app);
        let view = build_settings_view(&state)?;
        let _ = app.emit("agent-settings-changed", ());
        Ok(view)
    })
    .await
    .map_err(|e| agent_err(format!("后台保存设置失败：{e}")))?
}

#[tauri::command]
pub fn agent_get_state(state: State<'_, AppState>) -> Result<AgentUiState, IpcError> {
    let settings = load_provider_settings(&state)?;
    let sessions = load_sessions(&state)?;
    Ok(ui_state(&state, &settings, &sessions))
}

/// 清空**当前会话**的对话（第四批 §27）：展示记录清零 + 删它的 rig 会话目录。
#[tauri::command]
pub async fn agent_clear_session(app: AppHandle) -> Result<AgentUiState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        let mut sessions = load_sessions(&state)?;
        let active_id = sessions.active.clone();
        if let Some(index) = sessions
            .sessions
            .iter()
            .position(|session| session.id == active_id)
        {
            let session = &mut sessions.sessions[index];
            session.display.clear();
            session.display_truncated = false;
            session.title = "新对话".to_string();
            session.updated_at = SystemClock.stamp();
            save_sessions(&state, &sessions)?;
        }
        crate::agent_process::clear_sessions(&app, &active_id);
        Ok(ui_state(&state, &settings, &sessions))
    })
    .await
    .map_err(|e| agent_err(format!("后台清空会话失败：{e}")))?
}

/// 新建一个助手会话并切过去（第四批 §27）。进程绑定旧会话没关系：下次发送按新会话重拉。
#[tauri::command]
pub async fn agent_session_new(app: AppHandle) -> Result<AgentUiState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        let mut sessions = load_sessions(&state)?;
        let id = new_id();
        let now = SystemClock.stamp();
        sessions.sessions.push(StoredConversation {
            id: id.clone(),
            title: "新对话".to_string(),
            created_at: now.clone(),
            updated_at: now,
            display: Vec::new(),
            display_truncated: false,
        });
        sessions.active = id;
        save_sessions(&state, &sessions)?;
        Ok(ui_state(&state, &settings, &sessions))
    })
    .await
    .map_err(|e| agent_err(format!("后台新建会话失败：{e}")))?
}

/// 切换当前会话（第四批 §27）。不停进程：切回原会话时进程可直接复用，
/// 切到别的会话由下一次发送前的 ensure_started 重启。
#[tauri::command]
pub async fn agent_session_switch(
    app: AppHandle,
    session_id: String,
) -> Result<AgentUiState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        let mut sessions = load_sessions(&state)?;
        if !sessions
            .sessions
            .iter()
            .any(|session| session.id == session_id)
        {
            return Err(validation_err("会话不存在或已删除"));
        }
        sessions.active = session_id;
        save_sessions(&state, &sessions)?;
        Ok(ui_state(&state, &settings, &sessions))
    })
    .await
    .map_err(|e| agent_err(format!("后台切换会话失败：{e}")))?
}

/// 删除一个助手会话（第四批 §27）：删展示记录 + rig 会话目录；
/// 删的是当前会话时指针移到第一个剩余会话（没有就清空，下次发送新建）。
#[tauri::command]
pub async fn agent_session_delete(
    app: AppHandle,
    session_id: String,
) -> Result<AgentUiState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        let mut sessions = load_sessions(&state)?;
        let Some(index) = sessions
            .sessions
            .iter()
            .position(|session| session.id == session_id)
        else {
            return Err(validation_err("会话不存在或已删除"));
        };
        sessions.sessions.remove(index);
        let was_active = sessions.active == session_id;
        if was_active {
            sessions.active = sessions
                .sessions
                .first()
                .map(|session| session.id.clone())
                .unwrap_or_default();
        }
        crate::agent_process::remove_session_dir(&app, &session_id);
        if was_active {
            // 进程绑定在被删的当前会话上：停掉，下次发送按新的当前会话重拉。
            crate::agent_process::stop(&app);
        }
        save_sessions(&state, &sessions)?;
        Ok(ui_state(&state, &settings, &sessions))
    })
    .await
    .map_err(|e| agent_err(format!("后台删除会话失败：{e}")))?
}

#[tauri::command]
pub fn agent_resolve_confirmation(
    state: State<'_, AppState>,
    id: String,
    approved: bool,
) -> Result<(), IpcError> {
    tools::resolve_confirmation(&state, &id, approved)
}

#[tauri::command]
pub fn agent_pending_confirmations(state: State<'_, AppState>) -> Vec<ConfirmationInfo> {
    list_pending_confirmations(&state)
}

// ---------- MCP 设置命令 ----------

#[tauri::command]
pub async fn mcp_config_set(
    app: AppHandle,
    enabled: bool,
    port: u16,
) -> Result<AgentSettingsView, IpcError> {
    if !(1024..=65535).contains(&port) {
        return Err(validation_err("MCP 端口需在 1024-65535 之间"));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        let state = app.state::<AppState>();
        let token = {
            let existing = db_meta_get(&state, mcp::META_MCP_TOKEN)?.unwrap_or_default();
            if existing.trim().is_empty() {
                let generated = mcp::generate_token();
                db_meta_set(&state, mcp::META_MCP_TOKEN, &generated)?;
                generated
            } else {
                existing
            }
        };
        db_meta_set(&state, mcp::META_MCP_PORT, &port.to_string())?;
        if enabled {
            mcp::start_server(&app2, port, token).map_err(|message| IpcError {
                code: "mcp_start_failed",
                message,
                field: None,
                rule: None,
            })?;
            db_meta_set(&state, mcp::META_MCP_ENABLED, "1")?;
        } else {
            db_meta_set(&state, mcp::META_MCP_ENABLED, "0")?;
            mcp::stop_server(&app2);
        }
        let view = build_settings_view(&state)?;
        let _ = app.emit("agent-settings-changed", ());
        Ok(view)
    })
    .await
    .map_err(|e| agent_err(format!("后台保存 MCP 设置失败：{e}")))?
}

#[tauri::command]
pub async fn mcp_regenerate_token(app: AppHandle) -> Result<AgentSettingsView, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let app2 = app.clone();
        let state = app.state::<AppState>();
        let token = mcp::generate_token();
        db_meta_set(&state, mcp::META_MCP_TOKEN, &token)?;
        let enabled = db_meta_get(&state, mcp::META_MCP_ENABLED)?.as_deref() == Some("1");
        if enabled {
            let port = db_meta_get(&state, mcp::META_MCP_PORT)?
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|p| *p >= 1024)
                .unwrap_or(mcp::DEFAULT_PORT);
            mcp::start_server(&app2, port, token).map_err(|message| IpcError {
                code: "mcp_start_failed",
                message,
                field: None,
                rule: None,
            })?;
        }
        let view = build_settings_view(&state)?;
        let _ = app.emit("agent-settings-changed", ());
        Ok(view)
    })
    .await
    .map_err(|e| agent_err(format!("后台更新 Token 失败：{e}")))?
}

#[tauri::command]
pub async fn agent_tools_set(
    app: AppHandle,
    web_enabled: bool,
    browser_enabled: bool,
) -> Result<AgentSettingsView, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        db_meta_set(
            &state,
            META_WEB_ENABLED,
            if web_enabled { "1" } else { "0" },
        )?;
        db_meta_set(
            &state,
            META_BROWSER_ENABLED,
            if browser_enabled { "1" } else { "0" },
        )?;
        if !browser_enabled {
            let _ = crate::web::close_browser(&app);
        }
        // 工具清单在助手进程启动时读取：停掉旧进程，下次发消息按新清单重新注册（会话保留）。
        crate::agent_process::restart_on_settings_changed(&app);
        let view = build_settings_view(&state)?;
        let _ = app.emit("agent-settings-changed", ());
        Ok(view)
    })
    .await
    .map_err(|e| agent_err(format!("后台保存联网工具设置失败：{e}")))?
}

// ---------- HTTP 提供方调用 ----------

fn endpoint(base_url: &str, provider: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if provider == "anthropic" {
        if trimmed.ends_with("/messages") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/messages")
        }
    } else if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent(format!("Chronote/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("无法初始化网络客户端：{e}"))
}

fn response_error(label: &str, status: reqwest::StatusCode, body: &str) -> String {
    let snippet: String = body.chars().take(600).collect();
    format!(
        "{label} 接口返回错误（HTTP {}）：{}",
        status.as_u16(),
        snippet.trim()
    )
}

fn openai_tools() -> Value {
    let list: Vec<Value> = tool_defs()
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema
                }
            })
        })
        .collect();
    Value::Array(list)
}

fn anthropic_tools() -> Value {
    let list: Vec<Value> = tool_defs()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.input_schema
            })
        })
        .collect();
    Value::Array(list)
}

fn call_openai(
    client: &reqwest::blocking::Client,
    settings: &ProviderSettings,
    messages: &[Value],
    system: &str,
) -> Result<Value, String> {
    let url = endpoint(&settings.base_url, "openai");
    let mut wire = Vec::with_capacity(messages.len() + 1);
    wire.push(json!({"role": "system", "content": system}));
    wire.extend(messages.iter().cloned());
    let body = json!({
        "model": settings.model,
        "messages": wire,
        "tools": openai_tools(),
        "tool_choice": "auto"
    });
    let resp = client
        .post(&url)
        .bearer_auth(&settings.api_key)
        .json(&body)
        .send()
        .map_err(|e| format!("无法连接模型接口：{e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| format!("读取模型响应失败：{e}"))?;
    if !status.is_success() {
        return Err(response_error("OpenAI 兼容", status, &text));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("模型响应不是合法 JSON：{e}"))?;
    let message = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .cloned()
        .ok_or_else(|| "模型响应缺少 choices[0].message".to_string())?;
    if !message.is_object() {
        return Err("模型响应格式不正确（message 不是对象）".to_string());
    }
    Ok(message)
}

fn call_anthropic(
    client: &reqwest::blocking::Client,
    settings: &ProviderSettings,
    messages: &[Value],
    system: &str,
) -> Result<Value, String> {
    let url = endpoint(&settings.base_url, "anthropic");
    let body = json!({
        "model": settings.model,
        "max_tokens": 4096,
        "system": system,
        "messages": messages,
        "tools": anthropic_tools()
    });
    let resp = client
        .post(&url)
        .header("x-api-key", &settings.api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .map_err(|e| format!("无法连接模型接口：{e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| format!("读取模型响应失败：{e}"))?;
    if !status.is_success() {
        return Err(response_error("Anthropic", status, &text));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("模型响应不是合法 JSON：{e}"))?;
    let content = value
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "模型响应缺少 content 数组".to_string())?;
    Ok(json!({ "role": "assistant", "content": content }))
}

// ---------- 助手回合 ----------

/// 校验用户消息并跑完本回合，把展示条目落进**当前会话**后返回界面状态。
/// `regenerate` = 重新生成本回合：不追加用户条目（调用方已把展示记录删到上一条用户消息之前）。
fn run_turn(
    state: &AppState,
    app: &AppHandle,
    text: &str,
    regenerate: bool,
) -> Result<AgentUiState, IpcError> {
    let settings = load_provider_settings(state)?;
    if !settings.configured() {
        return Err(IpcError {
            code: "agent_not_configured",
            message: "请先在 设置 → 助手 配置模型、Base URL 与 API Key".to_string(),
            field: None,
            rule: None,
        });
    }
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err(validation_err("消息不能为空"));
    }
    if trimmed.chars().count() > MAX_MESSAGE_CHARS {
        return Err(validation_err("消息过长（最多 8000 字）"));
    }
    let mut sessions = load_sessions(state)?;
    let index = ensure_active(&mut sessions);
    let session_id = sessions.sessions[index].id.clone();
    // 交给 rig-harness 助手进程完成本回合（期间经事件流推送文字增量与工具活动）。
    let entries = crate::agent_process::send_message(app, &trimmed, regenerate, &session_id)?;
    // 期间用户可能切换了会话：按 id 找回落点，找不到（被删）就落回当前会话。
    let index = sessions
        .sessions
        .iter()
        .position(|session| session.id == session_id)
        .or_else(|| {
            sessions
                .sessions
                .iter()
                .position(|session| session.id == sessions.active)
        })
        .ok_or_else(|| agent_err("当前会话已被删除，本回合没有落点"))?;
    let session = &mut sessions.sessions[index];
    // regenerate 时调用方已把「用户消息及其后」的展示条目删掉，这里和普通发送一样
    // 把用户消息补回去（助手进程侧同样由 Deliver 重新投递这段文本）。
    push_display(session, "user", trimmed, None, None);
    for entry in entries {
        push_display(
            session,
            &entry.role,
            entry.text,
            entry.tool_name,
            entry.detail,
        );
    }
    save_sessions(state, &sessions)?;
    Ok(ui_state(state, &settings, &sessions))
}

#[tauri::command]
pub async fn agent_send_message(app: AppHandle, text: String) -> Result<AgentUiState, IpcError> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        run_turn(&state, &app2, &text, false)
    })
    .await
    .map_err(|e| agent_err(format!("后台助手任务失败：{e}")))?
}

/// 重新生成本回合：当前会话展示记录里删掉最后一条用户消息及其后的全部条目，
/// 助手进程把会话截回该消息之前，再原样重跑同一段文本。
#[tauri::command]
pub async fn agent_regenerate(app: AppHandle) -> Result<AgentUiState, IpcError> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        if !settings.configured() {
            return Err(IpcError {
                code: "agent_not_configured",
                message: "请先在 设置 → 助手 配置模型、Base URL 与 API Key".to_string(),
                field: None,
                rule: None,
            });
        }
        let mut sessions = load_sessions(&state)?;
        let index = sessions
            .sessions
            .iter()
            .position(|session| session.id == sessions.active)
            .ok_or_else(|| validation_err("没有可以重新生成的回合"))?;
        let session_id = sessions.sessions[index].id.clone();
        let last_user = sessions.sessions[index]
            .display
            .iter()
            .rposition(|message| message.role == "user")
            .ok_or_else(|| validation_err("没有可以重新生成的回合"))?;
        let text = sessions.sessions[index].display[last_user].text.clone();
        let removed: Vec<DisplayMessage> = sessions.sessions[index]
            .display
            .drain(last_user..)
            .collect();
        save_sessions(&state, &sessions)?;
        match run_turn(&state, &app2, &text, true) {
            Ok(view) => Ok(view),
            Err(error) => {
                // 本回合没跑成：把删掉的条目放回原会话，不让上一轮凭空消失。
                let mut sessions = load_sessions(&state)?;
                if let Some(session) = sessions
                    .sessions
                    .iter_mut()
                    .find(|session| session.id == session_id)
                {
                    session.display.extend(removed);
                    save_sessions(&state, &sessions)?;
                }
                Err(error)
            }
        }
    })
    .await
    .map_err(|e| agent_err(format!("后台助手任务失败：{e}")))?
}

/// 请求停止当前回合。进程没在运行时是 no-op；不等待回合真正结束——
/// 在途的 agent_send_message 会带着已生成的部分结果返回。
#[tauri::command]
pub fn agent_stop(app: AppHandle) -> Result<(), IpcError> {
    crate::agent_process::cancel(&app);
    Ok(())
}

/// 把当前对话导出为 Markdown（第四批 §27）：展示记录序列化后经
/// [`chronote_storage::write_text_atomic`] 原子写，不覆盖对话框里未确认覆盖的文件——
/// 覆盖与否由保存对话框决定，这里拿到的是用户确认过的路径。
#[tauri::command]
pub async fn agent_export_conversation(app: AppHandle, path: String) -> Result<String, IpcError> {
    let target = path.trim().to_string();
    if target.is_empty() {
        return Err(validation_err("请选择导出位置"));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        let sessions = load_sessions(&state)?;
        let display = sessions
            .sessions
            .iter()
            .find(|session| session.id == sessions.active)
            .map(|session| session.display.clone())
            .unwrap_or_default();
        if display.is_empty() {
            return Err(validation_err("当前对话是空的，没有可导出的内容"));
        }
        let mut text = String::new();
        text.push_str("# 助手对话\n\n");
        text.push_str(&format!("- 导出时间：{}\n", SystemClock.stamp()));
        text.push_str(&format!(
            "- 模型：{} · {}\n\n---\n\n",
            settings.provider, settings.model
        ));
        for message in &display {
            match message.role.as_str() {
                "user" => {
                    text.push_str("**我：**\n\n");
                    text.push_str(message.text.trim_end());
                    text.push_str("\n\n");
                }
                "assistant" => {
                    text.push_str(message.text.trim_end());
                    text.push_str("\n\n");
                }
                "tool" => {
                    text.push_str(&format!(
                        "> 工具 `{}`：{}\n\n",
                        message.tool_name.as_deref().unwrap_or("工具"),
                        message.text
                    ));
                }
                // 错误与「已停止」：说明与原文分行的，每一行都落在引用里。
                _ => {
                    for line in message.text.lines() {
                        text.push_str(&format!("> ⚠ {line}\n"));
                    }
                    text.push('\n');
                }
            }
        }
        chronote_storage::write_text_atomic(std::path::Path::new(&target), &text, "导出的助手对话")
            .map_err(IpcError::from)?;
        Ok(target)
    })
    .await
    .map_err(|e| agent_err(format!("后台导出任务失败：{e}")))?
}

#[tauri::command]
pub async fn agent_test_connection(app: AppHandle) -> Result<String, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        if !settings.configured() {
            return Err(validation_err("请先填写并保存模型、Base URL 与 API Key"));
        }
        let client = http_client().map_err(agent_err)?;
        let probe = vec![json!({"role": "user", "content": "请只回复 ok"})];
        let system = "你是连接测试助手，只回复 ok。";
        let reply = if settings.provider == "anthropic" {
            let message = call_anthropic(&client, &settings, &probe, system).map_err(agent_err)?;
            let blocks = message
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            let message = call_openai(&client, &settings, &probe, system).map_err(agent_err)?;
            message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let reply = reply.trim();
        if reply.is_empty() {
            return Err(agent_err("模型返回成功，但响应里没有文字内容"));
        }
        let snippet: String = reply.chars().take(120).collect();
        Ok(format!(
            "连接成功（{} / {}）：{}",
            settings.provider, settings.model, snippet
        ))
    })
    .await
    .map_err(|e| agent_err(format!("后台连接测试失败：{e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_summaries_put_most_recently_used_first() {
        let session = |id: &str, updated_at: &str| StoredConversation {
            id: id.to_string(),
            title: id.to_string(),
            created_at: "2026-12-26T00:00:00.000Z".to_string(),
            updated_at: updated_at.to_string(),
            display: Vec::new(),
            display_truncated: false,
        };
        let sessions = StoredSessions {
            active: "a".to_string(),
            sessions: vec![
                session("a", "2026-12-26T01:00:00.000Z"),
                session("b", "2026-12-27T01:00:00.000Z"),
                session("c", "2026-12-25T01:00:00.000Z"),
            ],
        };
        let summaries = session_summaries(&sessions);
        let ids: Vec<&str> = summaries
            .iter()
            .map(|summary| summary.id.as_str())
            .collect();
        assert_eq!(ids, vec!["b", "a", "c"]);
    }

    #[test]
    fn parse_context_window_validates_range_and_empty() {
        assert_eq!(parse_context_window("").unwrap(), None);
        assert_eq!(parse_context_window("  ").unwrap(), None);
        assert_eq!(parse_context_window("8192").unwrap(), Some(8192));
        assert_eq!(parse_context_window(" 131072 ").unwrap(), Some(131_072));
        assert!(parse_context_window("abc").is_err());
        assert!(parse_context_window("1023").is_err());
        assert!(parse_context_window("2000001").is_err());
        assert!(parse_context_window("-1").is_err());
    }

    #[test]
    fn endpoint_normalizes_base_urls() {
        assert_eq!(
            endpoint("https://api.openai.com/v1", "openai"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8080/v1/", "openai"),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://api.openai.com/v1/chat/completions", "openai"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://api.anthropic.com/v1", "anthropic"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8080/messages", "anthropic"),
            "http://127.0.0.1:8080/messages"
        );
    }
}
