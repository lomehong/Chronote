//! 内置 AI 助手：模型配置（OpenAI 兼容 / Anthropic）、工具调用循环、会话持久化与确认命令。
//!
//! 前端不直接联网：这里用阻塞 HTTP 客户端在 `spawn_blocking` 线程里调用用户配置的模型端点。
//! 网络请求只会在用户配置并发送消息后发生；API Key 只存本机 `meta`（不进备份、不返回前端明文）。

use std::time::Duration;

use chronote_core::clock::{Clock, SystemClock};
use chronote_core::ids::new_id;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::IpcError;
use crate::mcp;
use crate::state::{AppState, ConfirmationInfo};
use crate::tools::{
    self, db_meta_get, db_meta_set, execute_tool, list_pending_confirmations, tool_defs,
};

const META_PROVIDER: &str = "agent_provider";
const META_BASE_URL: &str = "agent_base_url";
const META_MODEL: &str = "agent_model";
const META_API_KEY: &str = "agent_api_key";
const META_SESSION: &str = "agent_session";
const MAX_TOOL_ROUNDS: usize = 8;
const MAX_MESSAGE_CHARS: usize = 8000;
const MAX_MODEL_RESULT_CHARS: usize = 16_000;
const MAX_DISPLAY_MESSAGES: usize = 200;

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
struct ProviderSettings {
    provider: String,
    base_url: String,
    model: String,
    api_key: String,
}

impl ProviderSettings {
    fn configured(&self) -> bool {
        !self.api_key.trim().is_empty()
            && !self.model.trim().is_empty()
            && !self.base_url.trim().is_empty()
    }
}

fn load_provider_settings(state: &AppState) -> Result<ProviderSettings, IpcError> {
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
    Ok(ProviderSettings {
        provider,
        base_url,
        model,
        api_key,
    })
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
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredSession {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    conversation: Vec<Value>,
    #[serde(default)]
    display: Vec<DisplayMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentUiState {
    pub configured: bool,
    pub provider: String,
    pub model: String,
    pub messages: Vec<DisplayMessage>,
    pub pending: Vec<ConfirmationInfo>,
}

fn load_session(state: &AppState, provider: &str) -> Result<StoredSession, IpcError> {
    let raw = db_meta_get(state, META_SESSION)?.unwrap_or_default();
    if raw.trim().is_empty() {
        return Ok(StoredSession {
            provider: provider.to_string(),
            ..StoredSession::default()
        });
    }
    match serde_json::from_str::<StoredSession>(&raw) {
        Ok(mut session) if session.provider == provider => {
            session.provider = provider.to_string();
            Ok(session)
        }
        _ => Ok(StoredSession {
            provider: provider.to_string(),
            ..StoredSession::default()
        }),
    }
}

fn save_session(state: &AppState, session: &StoredSession) -> Result<(), IpcError> {
    let text =
        serde_json::to_string(session).map_err(|e| agent_err(format!("保存会话失败：{e}")))?;
    db_meta_set(state, META_SESSION, &text)
}

fn trim_display(session: &mut StoredSession) {
    if session.display.len() > MAX_DISPLAY_MESSAGES {
        let excess = session.display.len() - MAX_DISPLAY_MESSAGES;
        session.display.drain(0..excess);
    }
}

fn ui_state(
    state: &AppState,
    settings: &ProviderSettings,
    session: &StoredSession,
) -> AgentUiState {
    AgentUiState {
        configured: settings.configured(),
        provider: settings.provider.clone(),
        model: settings.model.clone(),
        messages: session.display.clone(),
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

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let old = load_provider_settings(&state)?;
        let changed = old.provider != provider || old.base_url != base_url || old.model != model;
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
            if changed {
                db.meta_set(META_SESSION, "").map_err(IpcError::from)?;
            }
        }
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
    let session = load_session(&state, &settings.provider)?;
    Ok(ui_state(&state, &settings, &session))
}

#[tauri::command]
pub async fn agent_clear_session(app: AppHandle) -> Result<AgentUiState, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = load_provider_settings(&state)?;
        db_meta_set(&state, META_SESSION, "")?;
        let session = load_session(&state, &settings.provider)?;
        Ok(ui_state(&state, &settings, &session))
    })
    .await
    .map_err(|e| agent_err(format!("后台清空会话失败：{e}")))?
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

fn system_prompt(today: &str) -> String {
    format!(
        "你是「时简 Chronote」的内置助手，帮助用户管理本机任务与笔记。今天是 {today}。\n\n\
规则：\n\
- 查询或修改任务、笔记、关联时必须调用提供的工具；不要只口头声称完成，也不要在没有调用工具时编造 ID、标题或结果。\n\
- 日期参数用 YYYY-MM-DD；相对日期按今天换算。\n\
- 移入回收站与永久删除是高危操作：工具会向用户弹出确认卡片；如果用户拒绝或确认超时，请如实说明没有执行，不要反复重试。\n\
- 普通创建、编辑、完成、改期、关联、恢复可以直接执行，完成后简要汇报做了什么（对象标题、日期等）。\n\
- 回复简洁，使用用户的语言（默认中文）；界面按纯文本展示，不要依赖表格或富文本格式。"
    )
}

fn preview_json(value: &Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(240).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 工具调用轨迹里给人看的简短摘要（不替代发给模型的完整结果）。
fn tool_preview(value: &Value) -> String {
    if let Some(title) = value.get("title").and_then(Value::as_str) {
        return if value.get("status").is_some() {
            format!("任务「{title}」")
        } else if value.get("status").is_none() && value.get("body").is_some() {
            format!(
                "笔记「{}」",
                if title.trim().is_empty() {
                    "未命名笔记"
                } else {
                    title
                }
            )
        } else {
            format!("「{title}」")
        };
    }
    if let Some(task) = value.get("task") {
        if let Some(title) = task.get("title").and_then(Value::as_str) {
            let links = value
                .get("linked_notes")
                .and_then(Value::as_array)
                .map(|items| items.len())
                .unwrap_or(0);
            return if links > 0 {
                format!("任务「{title}」· {links} 篇关联笔记")
            } else {
                format!("任务「{title}」")
            };
        }
    }
    if let Some(note) = value.get("note") {
        if let Some(title) = note.get("title").and_then(Value::as_str) {
            let shown = if title.trim().is_empty() {
                "未命名笔记"
            } else {
                title
            };
            let links = value
                .get("linked_tasks")
                .and_then(Value::as_array)
                .map(|items| items.len())
                .unwrap_or(0);
            return if links > 0 {
                format!("笔记「{shown}」· {links} 个关联任务")
            } else {
                format!("笔记「{shown}」")
            };
        }
    }
    if let Some(outcome) = value.get("outcome").and_then(Value::as_str) {
        return if outcome == "already_linked" {
            "本来就已关联".to_string()
        } else {
            "已建立关联".to_string()
        };
    }
    if let Some(removed) = value.get("removed").and_then(Value::as_bool) {
        return if removed {
            "已解除关联".to_string()
        } else {
            "没有这条关联".to_string()
        };
    }
    if value.get("purged").and_then(Value::as_bool) == Some(true) {
        return "已永久删除".to_string();
    }
    if value.get("mode").is_some() && value.get("plan").is_some() {
        return "计划视图".to_string();
    }
    if value.get("summary").is_some() && value.get("completed_tasks").is_some() {
        return "回顾摘要".to_string();
    }
    if value.get("due").is_some() && value.get("carried").is_some() {
        return "今日视图".to_string();
    }
    if let Some(notes) = value.get("notes").and_then(Value::as_array) {
        return format!("{} 条笔记", notes.len());
    }
    if let Some(tasks) = value.get("tasks").and_then(Value::as_array) {
        return format!("{} 条任务", tasks.len());
    }
    if let Some(total) = value.get("total").and_then(Value::as_u64) {
        return format!("共 {total} 条");
    }
    if let Some(date) = value.get("date").and_then(Value::as_str) {
        return format!("日期 {date}");
    }
    preview_json(value)
}

fn truncate_for_model(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= MAX_MODEL_RESULT_CHARS {
        return text.to_string();
    }
    let suffix = "\n…（工具结果过长，已截断）";
    let budget = MAX_MODEL_RESULT_CHARS.saturating_sub(suffix.chars().count());
    let mut out: String = chars.into_iter().take(budget).collect();
    out.push_str(suffix);
    out
}

fn push_display(session: &mut StoredSession, role: &str, text: String, tool_name: Option<String>) {
    session.display.push(DisplayMessage {
        id: new_id(),
        role: role.to_string(),
        text,
        tool_name,
        created_at: SystemClock.stamp(),
    });
    trim_display(session);
}

/// 执行一次工具调用，返回发给模型的文本、是否出错、以及给聊天记录展示的摘要。
fn run_tool_for_turn(
    app: &AppHandle,
    name: &str,
    args: &Value,
    session: &mut StoredSession,
) -> (String, bool) {
    let _ = app.emit("agent-activity", format!("调用工具：{name}"));
    match execute_tool(app, name, args, "assistant") {
        Ok(value) => {
            let serialized = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
            let preview = tool_preview(&value);
            push_display(session, "tool", preview, Some(name.to_string()));
            (truncate_for_model(&serialized), false)
        }
        Err(err) => {
            let message = err.message;
            push_display(
                session,
                "tool",
                format!("失败：{message}"),
                Some(name.to_string()),
            );
            (message, true)
        }
    }
}

fn run_agent_turn(app: &AppHandle, user_text: &str) -> Result<AgentUiState, IpcError> {
    let state = app.state::<AppState>();
    let settings = load_provider_settings(&state)?;
    if !settings.configured() {
        return Err(IpcError {
            code: "agent_not_configured",
            message: "请先在 设置 → 助手 配置模型、Base URL 与 API Key".to_string(),
            field: None,
            rule: None,
        });
    }
    let trimmed = user_text.trim();
    if trimmed.is_empty() {
        return Err(validation_err("消息不能为空"));
    }
    if trimmed.chars().count() > MAX_MESSAGE_CHARS {
        return Err(validation_err("消息过长（最多 8000 字）"));
    }

    let mut session = load_session(&state, &settings.provider)?;
    push_display(&mut session, "user", trimmed.to_string(), None);
    session
        .conversation
        .push(json!({"role": "user", "content": trimmed}));
    save_session(&state, &session)?;
    let _ = app.emit("agent-activity", "正在思考…");

    let client = http_client().map_err(agent_err)?;
    let today = SystemClock.today_local().format("%Y-%m-%d").to_string();
    let system = system_prompt(&today);
    let mut finished = false;
    let mut failure: Option<String> = None;

    for _round in 0..MAX_TOOL_ROUNDS {
        let response = if settings.provider == "anthropic" {
            call_anthropic(&client, &settings, &session.conversation, &system)
        } else {
            call_openai(&client, &settings, &session.conversation, &system)
        };
        let assistant = match response {
            Ok(value) => value,
            Err(message) => {
                failure = Some(message);
                break;
            }
        };

        if settings.provider == "anthropic" {
            let blocks = assistant
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut texts: Vec<String> = Vec::new();
            let mut calls: Vec<(String, String, Value)> = Vec::new();
            for block in &blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            if !text.trim().is_empty() {
                                texts.push(text.to_string());
                            }
                        }
                    }
                    Some("tool_use") => {
                        let id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                        calls.push((id, name, input));
                    }
                    _ => {}
                }
            }
            session.conversation.push(assistant);
            let joined = texts.join("\n");
            if !joined.trim().is_empty() {
                push_display(&mut session, "assistant", joined.clone(), None);
            }
            if calls.is_empty() {
                if joined.trim().is_empty() {
                    push_display(
                        &mut session,
                        "assistant",
                        "（模型没有返回文字）".to_string(),
                        None,
                    );
                }
                finished = true;
                break;
            }
            let mut results = Vec::new();
            for (call_id, name, input) in calls {
                let (content, is_error) = run_tool_for_turn(app, &name, &input, &mut session);
                results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": call_id,
                    "content": content,
                    "is_error": is_error
                }));
            }
            session
                .conversation
                .push(json!({"role": "user", "content": results}));
        } else {
            session.conversation.push(assistant.clone());
            let text = assistant
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let calls = assistant
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !text.trim().is_empty() {
                push_display(&mut session, "assistant", text.clone(), None);
            }
            if calls.is_empty() {
                if text.trim().is_empty() {
                    push_display(
                        &mut session,
                        "assistant",
                        "（模型没有返回文字）".to_string(),
                        None,
                    );
                }
                finished = true;
                break;
            }
            for call in calls {
                let call_id = call
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let name = call
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let raw_args = call
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let (content, _is_error) = match serde_json::from_str::<Value>(raw_args) {
                    Ok(args) => run_tool_for_turn(app, &name, &args, &mut session),
                    Err(e) => {
                        let message = format!("工具参数不是合法 JSON：{e}");
                        push_display(
                            &mut session,
                            "tool",
                            format!("失败：{message}"),
                            Some(name.clone()),
                        );
                        (message, true)
                    }
                };
                session.conversation.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": content
                }));
            }
        }
        save_session(&state, &session)?;
        let _ = app.emit("agent-activity", "正在思考…");
    }

    if !finished && failure.is_none() {
        failure = Some(format!(
            "工具调用轮次已达到上限（{MAX_TOOL_ROUNDS} 轮），已停止本次请求。"
        ));
    }
    if let Some(message) = failure {
        push_display(&mut session, "error", message, None);
    }
    save_session(&state, &session)?;
    let _ = app.emit("agent-activity-done", ());
    Ok(ui_state(&state, &settings, &session))
}

#[tauri::command]
pub async fn agent_send_message(app: AppHandle, text: String) -> Result<AgentUiState, IpcError> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || run_agent_turn(&app2, &text))
        .await
        .map_err(|e| agent_err(format!("后台助手任务失败：{e}")))?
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

    #[test]
    fn preview_and_truncate_keep_outputs_bounded() {
        let preview = preview_json(&json!({"title": "写报告"}));
        assert!(preview.contains("写报告"));
        let long: String = "字".repeat(MAX_MODEL_RESULT_CHARS + 10);
        let truncated = truncate_for_model(&long);
        assert!(truncated.chars().count() < long.chars().count());
        assert!(truncated.contains("已截断"));
        let short = "短文本";
        assert_eq!(truncate_for_model(short), short);
    }
}
