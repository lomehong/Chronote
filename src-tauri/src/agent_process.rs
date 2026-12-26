//! 助手进程（chronote-agent，rig-harness）的应用壳侧：
//! - 本机回环工具网关：`GET /tools`、`POST /tool`（复用 `tools::execute_tool` 与确认卡片）、`POST /event`；
//! - 进程托管：按需拉起 `chronote-agent.exe`、读取 stdout 第一行握手（端口 + Token）、退出时回收；
//! - 对话请求转发：`POST /say` 等待本回合结果，返回展示条目。
//!
//! 所有监听都只在 127.0.0.1 随机端口；每次启动生成新 Token；前端不直接访问这些端口。

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::agent::load_provider_settings;
use crate::error::IpcError;
use crate::mcp::generate_token;
use crate::state::{AppState, ToolTrace, TOOL_TRACE_RESULT_MAX};
use crate::tools::{execute_tool, is_read_only, visible_tool_defs};

const AGENT_EXE_NAME: &str = "chronote-agent.exe";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const SAY_TIMEOUT: Duration = Duration::from_secs(600);
/// 助手日志超过这个大小就在下次拉起进程前轮转（保留一份 `agent.log.1`）。
const AGENT_LOG_ROTATE_BYTES: u64 = 2 * 1024 * 1024;

/// 助手日志轮转（技术方案 §24.2）：日志超过 `max_bytes` 时改名为 `<原名>.1`，覆盖更旧的一份。
/// 只在两次进程启动之间调用——进程运行期间日志句柄被子进程占着，动不了文件。
/// 任何一步失败都不影响启动：日志继续追加写。
fn rotate_log_if_needed(log_path: &Path, max_bytes: u64) {
    let oversized = std::fs::metadata(log_path)
        .map(|meta| meta.len() > max_bytes)
        .unwrap_or(false);
    if !oversized {
        return;
    }
    let mut previous = log_path.as_os_str().to_os_string();
    previous.push(".1");
    let previous = PathBuf::from(previous);
    let _ = std::fs::remove_file(&previous);
    if let Err(error) = std::fs::rename(log_path, &previous) {
        crate::logging::error(&format!("助手日志轮转失败：{error}"));
    }
}

#[derive(Clone, Debug)]
pub struct GatewayInfo {
    pub url: String,
    pub token: String,
}

#[derive(Clone, Debug)]
pub struct AgentEndpoint {
    pub url: String,
    pub token: String,
}

pub struct AgentChild {
    child: Child,
    stdin: Option<ChildStdin>,
}

#[derive(Default)]
pub struct AgentRuntime {
    pub gateway: Option<GatewayInfo>,
    pub child: Option<AgentChild>,
    pub endpoint: Option<AgentEndpoint>,
    /// 当前进程绑定的助手会话 id（第四批 §27）；不一致时下次发送前重启进程。
    pub session: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentEntry {
    pub role: String,
    pub text: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    /// 本壳网关回填的工具执行明细（第四批 §27）；助手进程不返回这个字段。
    #[serde(default)]
    pub detail: Option<ToolTrace>,
}

fn gateway_error(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "agent_error",
        message: message.into(),
        field: None,
        rule: None,
    }
}

// ---------------------------------------------------------------------------
// 应用壳侧工具网关
// ---------------------------------------------------------------------------

/// 启动工具网关（失败不阻塞应用启动：记日志，助手命令会返回明确错误）。
pub fn init(app: &AppHandle) {
    let token = generate_token();
    let server = match Server::http("127.0.0.1:0") {
        Ok(server) => server,
        Err(error) => {
            crate::logging::error(&format!("助手工具网关监听失败：{error}"));
            return;
        }
    };
    let tiny_http::ListenAddr::IP(addr) = server.server_addr();
    let url = format!("http://127.0.0.1:{}", addr.port());
    {
        let state = app.state::<AppState>();
        match state.agent.lock() {
            Ok(mut runtime) => {
                runtime.gateway = Some(GatewayInfo {
                    url: url.clone(),
                    token: token.clone(),
                });
            }
            Err(_) => {
                crate::logging::error("助手运行态不可用，工具网关未登记");
                return;
            }
        };
    }
    let app_thread = app.clone();
    let token_thread = token;
    let spawned = std::thread::Builder::new()
        .name("chronote-agent-gateway".to_string())
        .spawn(move || {
            for request in server.incoming_requests() {
                let app_conn = app_thread.clone();
                let token_conn = token_thread.clone();
                let _ = std::thread::Builder::new()
                    .name("chronote-agent-gw-req".to_string())
                    .spawn(move || handle_gateway_request(request, &app_conn, &token_conn));
            }
        });
    if spawned.is_err() {
        crate::logging::error("无法启动助手工具网关线程");
    }
}

fn gateway_authorized(request: &Request, token: &str) -> bool {
    let expected = format!("Bearer {token}");
    request
        .headers()
        .iter()
        .any(|header| header.field.equiv("Authorization") && header.value.as_str() == expected)
}

/// 结果文本截到上限（按字符边界，尾部补省略号）。
fn truncate_result_text(mut text: String) -> String {
    if text.len() <= TOOL_TRACE_RESULT_MAX {
        return text;
    }
    let mut end = TOOL_TRACE_RESULT_MAX;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push('…');
    text
}

/// 记录一次工具执行（第四批 §27）：完整参数与结果只在本壳网关处出现——
/// 写进本回合日志（`send_message` 结束时按顺序回填展示条目），并广播给界面供工具行展开。
fn record_tool_trace(app: &AppHandle, name: &str, args: &Value, ok: bool, result: String) {
    let trace = crate::state::ToolTrace {
        name: name.to_string(),
        args: args.clone(),
        result: truncate_result_text(result),
        ok,
    };
    let payload = serde_json::to_value(&trace).unwrap_or(Value::Null);
    {
        let state = app.state::<AppState>();
        let mut guard = state.agent_tool_log.lock().ok();
        if let Some(log) = guard.as_deref_mut() {
            log.push(trace);
        }
    }
    let _ = app.emit("agent-tool-detail", payload);
}

fn respond_gateway_json(request: Request, status: u16, value: &Value) {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    let mut response = Response::from_string(text).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json; charset=utf-8") {
        response = response.with_header(header);
    }
    let _ = request.respond(response);
}

fn handle_gateway_request(mut request: Request, app: &AppHandle, token: &str) {
    let path = request
        .url()
        .split('?')
        .next()
        .unwrap_or_default()
        .to_string();
    let method = request.method().clone();
    if !gateway_authorized(&request, token) {
        respond_gateway_json(
            request,
            401,
            &json!({ "ok": false, "error": "未授权的请求" }),
        );
        return;
    }
    match (method, path.as_str()) {
        (Method::Get, "/health") => {
            respond_gateway_json(request, 200, &json!({ "ok": true }));
        }
        (Method::Get, "/tools") => {
            let state = app.state::<AppState>();
            let tools: Vec<Value> = visible_tool_defs(&state)
                .iter()
                .map(|def| {
                    json!({
                        "name": def.name,
                        "description": def.description,
                        "input_schema": def.input_schema,
                        "read_only": is_read_only(def.name),
                    })
                })
                .collect();
            respond_gateway_json(request, 200, &json!({ "tools": tools }));
        }
        (Method::Post, "/tool") => {
            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond_gateway_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": format!("读取请求失败：{error}") }),
                );
                return;
            }
            let value = match serde_json::from_str::<Value>(&body) {
                Ok(value) => value,
                Err(error) => {
                    respond_gateway_json(
                        request,
                        400,
                        &json!({ "ok": false, "error": format!("请求不是合法 JSON：{error}") }),
                    );
                    return;
                }
            };
            let Some(name) = value.get("name").and_then(Value::as_str) else {
                respond_gateway_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": "缺少工具名称" }),
                );
                return;
            };
            let args = value.get("args").cloned().unwrap_or_else(|| json!({}));
            match execute_tool(app, name, &args, "assistant") {
                Ok(result) => {
                    record_tool_trace(
                        app,
                        name,
                        &args,
                        true,
                        serde_json::to_string(&result).unwrap_or_default(),
                    );
                    respond_gateway_json(request, 200, &json!({ "ok": true, "result": result }));
                }
                Err(error) => {
                    record_tool_trace(app, name, &args, false, error.message.clone());
                    respond_gateway_json(
                        request,
                        200,
                        &json!({ "ok": false, "error": error.message }),
                    );
                }
            }
        }
        (Method::Post, "/event") => {
            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond_gateway_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": format!("读取请求失败：{error}") }),
                );
                return;
            }
            let value = match serde_json::from_str::<Value>(&body) {
                Ok(value) => value,
                Err(error) => {
                    respond_gateway_json(
                        request,
                        400,
                        &json!({ "ok": false, "error": format!("事件不是合法 JSON：{error}") }),
                    );
                    return;
                }
            };
            if value.get("kind").and_then(Value::as_str) == Some("activity") {
                if let Some(text) = value.get("text").and_then(Value::as_str) {
                    let _ = app.emit("agent-activity", text.to_string());
                }
            }
            let _ = app.emit("agent-stream", value);
            respond_gateway_json(request, 200, &json!({ "ok": true }));
        }
        _ => {
            respond_gateway_json(request, 404, &json!({ "ok": false, "error": "未找到接口" }));
        }
    }
}

// ---------------------------------------------------------------------------
// 助手进程托管
// ---------------------------------------------------------------------------

fn agent_data_dir(app: &AppHandle) -> PathBuf {
    app.state::<AppState>().data_dir.join("agent")
}

/// 停掉助手进程（若在运行）；保留工具网关。可重复调用。
pub fn stop(app: &AppHandle) {
    let state = app.state::<AppState>();
    let child = match state.agent.lock() {
        Ok(mut runtime) => {
            runtime.endpoint = None;
            runtime.session = None;
            runtime.child.take()
        }
        Err(_) => None,
    };
    if let Some(mut child) = child {
        drop(child.stdin.take());
        let _ = child.child.kill();
        let _ = child.child.wait();
    }
}

/// 清空助手对话（第四批 §27：语义是清空**当前会话**）：停进程并删除它的 rig 会话目录。
pub fn clear_sessions(app: &AppHandle, session_id: &str) {
    stop(app);
    remove_session_dir(app, session_id);
}

/// 删除一个助手会话的 rig 目录（`<dataDir>/agent/sessions/<id>`；带短暂重试，
/// Windows 上进程刚退出时句柄可能晚一拍释放）。
pub fn remove_session_dir(app: &AppHandle, session_id: &str) {
    if !session_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return;
    }
    let dir = agent_data_dir(app).join("sessions").join(session_id);
    for attempt in 0..8 {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => break,
            Err(ref error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) if attempt == 7 => {
                crate::logging::error(&format!("清理助手会话目录失败：{error}"));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// 设置变化：停进程（第四批 §27 起**不再清会话**——换模型 / 提供方保留全部会话，
/// 会话漂移由工具清单变化提示兜底；清空由用户在会话上显式操作）。
pub fn restart_on_settings_changed(app: &AppHandle) {
    stop(app);
}

fn agent_exe_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CHRONOTE_AGENT_EXE") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() && path.is_file() {
            return Some(path);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(AGENT_EXE_NAME)))
        .filter(|path| path.is_file())
}

fn child_alive(child: &mut AgentChild) -> bool {
    matches!(child.child.try_wait(), Ok(None))
}

#[derive(Deserialize)]
struct Handshake {
    port: u16,
    token: String,
}

fn spawn_agent_process(
    app: &AppHandle,
    settings: &crate::agent::ProviderSettings,
    gateway: &GatewayInfo,
    session_id: &str,
) -> Result<(AgentChild, AgentEndpoint), IpcError> {
    let exe = agent_exe_path().ok_or_else(|| {
        gateway_error(format!(
            "找不到助手进程 {AGENT_EXE_NAME}（请先构建 chronote-agent，或确认安装包完整）"
        ))
    })?;
    let data_dir = app.state::<AppState>().data_dir.clone();
    let log_dir = data_dir.join("agent");
    if let Err(error) = std::fs::create_dir_all(&log_dir) {
        return Err(gateway_error(format!("无法创建助手数据目录：{error}")));
    }
    let log_path = log_dir.join("agent.log");
    rotate_log_if_needed(&log_path, AGENT_LOG_ROTATE_BYTES);
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| gateway_error(format!("无法打开助手日志文件：{e}")))?;

    let mut command = Command::new(&exe);
    command
        .env("CHRONOTE_DATA_DIR", &data_dir)
        .env("CHRONOTE_AGENT_GATEWAY", &gateway.url)
        .env("CHRONOTE_AGENT_GATEWAY_TOKEN", &gateway.token)
        .env("CHRONOTE_AGENT_PROVIDER", &settings.provider)
        .env("CHRONOTE_AGENT_BASE_URL", &settings.base_url)
        .env("CHRONOTE_AGENT_MODEL", &settings.model)
        .env("CHRONOTE_AGENT_API_KEY", &settings.api_key)
        .env("CHRONOTE_AGENT_PARENT_PIPE", "1")
        .env("RIG_SESSION", "chronote")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log_file));
    // 自定义模型的上下文窗口（第四批 §27）：设置后 rig 侧长对话自动压缩才有时机。
    if let Some(window) = settings.context_window {
        command.env("CHRONOTE_AGENT_CONTEXT_WINDOW", window.to_string());
    }
    // 本进程绑定的助手会话（第四批 §27）：rig 会话日志存在它的子目录里。
    command.env("CHRONOTE_AGENT_SESSION_ID", session_id);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| gateway_error(format!("无法启动助手进程 {}：{e}", exe.display())))?;
    let stdin = child.stdin.take();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(gateway_error("无法取得助手进程标准输出"));
    };

    // 读取 stdout 第一行握手；带超时避免进程卡死时界面一直等待。
    let (tx, rx) =
        mpsc::channel::<Result<(BufReader<std::process::ChildStdout>, String), String>>();
    let _ = std::thread::Builder::new()
        .name("chronote-agent-handshake".to_string())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(Err("助手进程未输出握手信息就退出".to_string()));
                }
                Ok(_) => {
                    let _ = tx.send(Ok((reader, line)));
                }
                Err(error) => {
                    let _ = tx.send(Err(format!("读取助手握手失败：{error}")));
                }
            }
        });
    let handshake_result = match rx.recv_timeout(HANDSHAKE_TIMEOUT) {
        Ok(result) => result,
        Err(_) => Err("启动助手进程超时（未收到握手信息）".to_string()),
    };
    let (mut reader, line) = match handshake_result {
        Ok(pair) => pair,
        Err(message) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(gateway_error(message));
        }
    };
    // 握手之后的 stdout 输出（rig 日志等）持续排空到日志文件，避免管道写满阻塞。
    let log_path_drain = log_path.clone();
    let _ = std::thread::Builder::new()
        .name("chronote-agent-stdout".to_string())
        .spawn(move || {
            let Ok(mut log) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path_drain)
            else {
                return;
            };
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = std::io::Write::write_all(&mut log, &buffer[..n]);
                    }
                }
            }
        });
    let handshake: Handshake = match serde_json::from_str::<Handshake>(line.trim()) {
        Ok(handshake) if handshake.token.len() >= 16 => handshake,
        Ok(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(gateway_error("助手进程握手 Token 不合法"));
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(gateway_error(format!("助手进程握手信息不合法：{error}")));
        }
    };
    let endpoint = AgentEndpoint {
        url: format!("http://127.0.0.1:{}", handshake.port),
        token: handshake.token,
    };
    Ok((AgentChild { child, stdin }, endpoint))
}

/// 确保助手进程在运行并绑定指定会话；配置不匹配、会话不一致或已退出时重启。
pub fn ensure_started(app: &AppHandle, session_id: &str) -> Result<AgentEndpoint, IpcError> {
    let settings = {
        let state = app.state::<AppState>();
        load_provider_settings(&state)?
    };
    if !settings.configured() {
        return Err(IpcError {
            code: "agent_not_configured",
            message: "请先在 设置 → 助手 配置模型、Base URL 与 API Key".to_string(),
            field: None,
            rule: None,
        });
    }
    let state = app.state::<AppState>();
    let mut runtime = state
        .agent
        .lock()
        .map_err(|_| gateway_error("助手运行态暂不可用"))?;
    let existing_endpoint = runtime.endpoint.clone();
    let same_session = runtime.session.as_deref() == Some(session_id);
    if let (Some(child), Some(endpoint)) = (runtime.child.as_mut(), existing_endpoint) {
        if child_alive(child) && same_session {
            return Ok(endpoint);
        }
        // 会话变了或进程已退出：放下旧句柄（会话切换时先由调用方 stop，这里兜底回收）。
        runtime.endpoint = None;
        runtime.session = None;
        if let Some(mut child) = runtime.child.take() {
            drop(child.stdin.take());
            let _ = child.child.kill();
            let _ = child.child.wait();
        }
    }
    let gateway = runtime
        .gateway
        .clone()
        .ok_or_else(|| gateway_error("助手工具网关未启动"))?;
    let (child, endpoint) = spawn_agent_process(app, &settings, &gateway, session_id)?;
    runtime.child = Some(child);
    runtime.endpoint = Some(endpoint.clone());
    runtime.session = Some(session_id.to_string());
    Ok(endpoint)
}

fn post_json(
    url: &str,
    token: &Option<String>,
    body: &Value,
    timeout: Duration,
) -> Result<(u16, Value), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(timeout)
        // 回环请求不走系统代理。
        .no_proxy()
        .build()
        .map_err(|e| format!("无法初始化本机客户端：{e}"))?;
    let mut request = client.post(url).json(body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let text = response.text().map_err(|e| e.to_string())?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("本机接口响应不是合法 JSON：{e}"))?;
    Ok((status, value))
}

/// 发送一条用户消息并等待本回合结束；返回需要展示的条目（按时间顺序）。
/// `regenerate` = 重新生成本回合：助手进程先把会话截到最后一条用户消息之前，再原样重跑同一段文本。
/// `session_id` = 消息所属助手会话；进程绑定不一致时会先重启。
pub fn send_message(
    app: &AppHandle,
    text: &str,
    regenerate: bool,
    session_id: &str,
) -> Result<Vec<AgentEntry>, IpcError> {
    let endpoint = ensure_started(app, session_id)?;
    let url = format!("{}/say", endpoint.url);
    let body = json!({ "text": text, "regenerate": regenerate });
    let outcome = post_json(&url, &Some(endpoint.token.clone()), &body, SAY_TIMEOUT);
    let (status, value) = match outcome {
        Ok(pair) => pair,
        Err(error) => {
            stop(app);
            return Err(gateway_error(format!("与助手进程通信失败：{error}")));
        }
    };
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        let entries = value.get("entries").cloned().unwrap_or_else(|| json!([]));
        let mut entries: Vec<AgentEntry> = serde_json::from_value::<Vec<AgentEntry>>(entries)
            .map_err(|e| gateway_error(format!("助手返回的展示条目格式不正确：{e}")))?;
        // 本回合的工具执行明细按顺序拼到工具条目上（第四批 §27）；多出的记录丢弃。
        let mut traces = {
            let state = app.state::<AppState>();
            state
                .agent_tool_log
                .lock()
                .map(|mut log| log.take())
                .unwrap_or_default()
        };
        traces.reverse();
        for entry in &mut entries {
            if entry.role == "tool" {
                entry.detail = traces.pop();
            }
        }
        return Ok(entries);
    }
    let message = value
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("助手返回错误（HTTP {status}）"));
    Err(gateway_error(message))
}

/// 请求停止当前回合（POST /cancel）。进程没在运行时是 no-op；发送失败也不上抛——
/// 进程多半已经不在了，在途的 /say 会自己以通信失败收场。
pub fn cancel(app: &AppHandle) {
    let endpoint = {
        let state = app.state::<AppState>();
        let runtime = match state.agent.lock() {
            Ok(runtime) => runtime,
            Err(_) => return,
        };
        runtime.endpoint.clone()
    };
    let Some(endpoint) = endpoint else {
        return;
    };
    let url = format!("{}/cancel", endpoint.url);
    let body = json!({});
    let _ = post_json(&url, &Some(endpoint.token), &body, Duration::from_secs(2));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn parse_agent_entries_defaults_tool_name() {
        let entries: Vec<AgentEntry> = serde_json::from_value(json!([
            { "role": "assistant", "text": "好的" },
            { "role": "tool", "text": "2 条任务", "tool_name": "list_tasks" }
        ]))
        .unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].tool_name.is_none());
        assert_eq!(entries[1].tool_name.as_deref(), Some("list_tasks"));
    }

    /// 临时目录下的一个独一文件名（测试用；调用方负责删除）。
    fn temp_test_path(tag: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "chronote-test-{tag}-{}-{unique}",
            std::process::id()
        ))
    }

    /// 用真实的 HTTP 请求验证网关鉴权：没有 Token、错的 Token、不带 Bearer 前缀的都是 401，
    /// 只有「Bearer + 本次运行的 Token」才放行。
    #[test]
    fn gateway_authorization_requires_the_exact_bearer_token() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_string();
        let token = "0123456789abcdef0123456789abcdef";
        let headers = [
            String::new(),
            "Authorization: Bearer wrong-token-000000000000\r\n".to_string(),
            "Authorization: 0123456789abcdef0123456789abcdef\r\n".to_string(),
            format!("Authorization: Bearer {token}\r\n"),
        ];
        let expected = [false, false, false, true];
        for (header, allowed) in headers.iter().zip(expected) {
            let target = addr.trim_start_matches("http://").to_string();
            let wire = header.clone();
            let client = std::thread::spawn(move || {
                if let Ok(mut stream) = std::net::TcpStream::connect(target) {
                    let _ = write!(
                        stream,
                        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n{wire}Connection: close\r\n\r\n"
                    );
                    let _ = stream.read_to_string(&mut String::new());
                }
            });
            let request = server.recv().unwrap();
            assert_eq!(gateway_authorized(&request, token), allowed, "{header:?}");
            let _ = request.respond(Response::from_string("{}").with_status_code(StatusCode(200)));
            client.join().unwrap();
        }
    }

    #[test]
    fn log_rotates_only_when_oversized() {
        let dir = temp_test_path("agentlog");
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("agent.log");
        let old = dir.join("agent.log.1");
        std::fs::write(&log, b"small").unwrap();

        // 没超限：原样不动，也不产生 .1。
        rotate_log_if_needed(&log, 100);
        assert_eq!(std::fs::read(&log).unwrap(), b"small");
        assert!(!old.exists());

        // 超限：改名为 .1，原文件消失，下次打开即是新文件。
        std::fs::write(&log, vec![b'x'; 101]).unwrap();
        rotate_log_if_needed(&log, 100);
        assert!(!log.exists());
        assert_eq!(std::fs::read(&old).unwrap().len(), 101);

        // 再次超限：新的 .1 覆盖旧的。
        std::fs::write(&log, vec![b'y'; 200]).unwrap();
        rotate_log_if_needed(&log, 100);
        assert_eq!(std::fs::read(&old).unwrap(), vec![b'y'; 200]);

        // 日志不存在：什么都不做。
        std::fs::remove_file(&old).unwrap();
        rotate_log_if_needed(&log, 100);
        assert!(!old.exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
