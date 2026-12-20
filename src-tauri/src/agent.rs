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
use crate::state::{AppState, ConfirmationInfo};
use crate::tools::{self, db_meta_get, db_meta_set, list_pending_confirmations, tool_defs};

const META_PROVIDER: &str = "agent_provider";
const META_BASE_URL: &str = "agent_base_url";
const META_MODEL: &str = "agent_model";
const META_API_KEY: &str = "agent_api_key";
const META_SESSION: &str = "agent_session";
pub const META_WEB_ENABLED: &str = "agent_web_enabled";
pub const META_BROWSER_ENABLED: &str = "agent_browser_enabled";
const MAX_MESSAGE_CHARS: usize = 8000;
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
    pub web_enabled: bool,
    pub browser_enabled: bool,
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
        // 配置变化后停掉旧的助手进程；提供方 / Base URL / 模型变化同时清掉 rig 会话目录。
        crate::agent_process::restart_on_settings_changed(&app, changed);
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
        crate::agent_process::clear_sessions(&app);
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
        crate::agent_process::restart_on_settings_changed(&app, false);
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

#[tauri::command]
pub async fn agent_send_message(app: AppHandle, text: String) -> Result<AgentUiState, IpcError> {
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
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err(validation_err("消息不能为空"));
        }
        if trimmed.chars().count() > MAX_MESSAGE_CHARS {
            return Err(validation_err("消息过长（最多 8000 字）"));
        }
        // 交给 rig-harness 助手进程完成本回合（期间经事件流推送文字增量与工具活动）。
        let entries = crate::agent_process::send_message(&app2, &trimmed)?;
        let mut session = load_session(&state, &settings.provider)?;
        push_display(&mut session, "user", trimmed, None);
        for entry in entries {
            push_display(&mut session, &entry.role, entry.text, entry.tool_name);
        }
        save_session(&state, &session)?;
        Ok(ui_state(&state, &settings, &session))
    })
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
}
