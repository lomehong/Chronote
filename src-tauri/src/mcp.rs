//! 本地 MCP（Model Context Protocol）接入：仅监听 127.0.0.1 的 Streamable HTTP 端点 + stdio 桥。
//!
//! - 默认关闭；开启后 `POST http://127.0.0.1:<port>/mcp`，必须携带 `Authorization: Bearer <token>`。
//! - 支持 JSON-RPC 2.0：initialize、notifications/initialized、ping、tools/list、tools/call。
//! - 工具定义与执行复用 `tools` 模块（与内置助手同一套权限与确认语义）。
//! - 同时把连接信息写入数据目录的 `mcp.json`，供 `chronote --mcp-bridge`（stdio 客户端）转发。

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chronote_core::ids::new_id;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::state::{AppState, McpRuntime};
use crate::tools::{db_meta_get, db_meta_set, execute_tool, visible_tool_defs};

pub const META_MCP_ENABLED: &str = "mcp_enabled";
pub const META_MCP_PORT: &str = "mcp_port";
pub const META_MCP_TOKEN: &str = "mcp_token";
pub const DEFAULT_PORT: u16 = 3939;

/// 生成 64 位十六进制本机访问 Token（两个 UUID v7 拼接，去掉连字符）。
pub fn generate_token() -> String {
    let a = new_id().replace('-', "");
    let b = new_id().replace('-', "");
    format!("{a}{b}")
}

fn remove_bridge_file(app: &AppHandle) {
    let path = app.state::<AppState>().data_dir.join("mcp.json");
    let _ = std::fs::remove_file(path);
}

/// 停止本地 MCP 服务（若在运行）并清理 `mcp.json`；等待监听线程退出以释放端口。
pub fn stop_server(app: &AppHandle) {
    let runtime = {
        let state = app.state::<AppState>();
        state.mcp.lock().ok().and_then(|mut guard| guard.take())
    };
    if let Some(mut rt) = runtime {
        rt.shutdown.store(true, Ordering::SeqCst);
        if let Some(join) = rt.join.take() {
            let _ = join.join();
        }
    }
    remove_bridge_file(app);
}

/// 启动本地 MCP 服务：先停掉旧实例；绑定失败直接返回错误（不留下半启动状态）。
pub fn start_server(app: &AppHandle, port: u16, token: String) -> Result<(), String> {
    stop_server(app);
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("无法监听 127.0.0.1:{port}：{e}（端口可能已被占用）"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("无法配置 MCP 监听端口：{e}"))?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_thread = Arc::clone(&shutdown);
    let app_thread = app.clone();
    let token_thread = token.clone();
    let join = std::thread::Builder::new()
        .name("chronote-mcp".to_string())
        .spawn(move || {
            while !shutdown_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let app_conn = app_thread.clone();
                        let token_conn = token_thread.clone();
                        let _ = std::thread::Builder::new()
                            .name("chronote-mcp-conn".to_string())
                            .spawn(move || handle_connection(stream, app_conn, token_conn));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(80)),
                }
            }
        })
        .map_err(|e| format!("无法启动 MCP 服务线程：{e}"))?;

    let state = app.state::<AppState>();
    let config_path = state.data_dir.join("mcp.json");
    let config = json!({
        "url": format!("http://127.0.0.1:{port}/mcp"),
        "token": token,
        "port": port
    });
    let text =
        serde_json::to_string_pretty(&config).map_err(|e| format!("无法序列化 MCP 配置：{e}"))?;
    if let Err(e) = std::fs::write(&config_path, text) {
        shutdown.store(true, Ordering::SeqCst);
        let _ = join.join();
        return Err(format!("无法写入 mcp.json：{e}"));
    }

    let mut guard = match state.mcp.lock() {
        Ok(g) => g,
        Err(_) => {
            shutdown.store(true, Ordering::SeqCst);
            let _ = join.join();
            let _ = std::fs::remove_file(&config_path);
            return Err("MCP 状态暂不可用".to_string());
        }
    };
    *guard = Some(McpRuntime {
        shutdown,
        join: Some(join),
    });
    Ok(())
}

/// 应用启动时按 `meta.mcp_enabled` 自动恢复本地 MCP 服务（失败不影响应用启动）。
pub fn auto_start(app: &AppHandle) {
    let (enabled, port, token) = {
        let state = app.state::<AppState>();
        let enabled = db_meta_get(&state, META_MCP_ENABLED)
            .ok()
            .flatten()
            .as_deref()
            == Some("1");
        if !enabled {
            return;
        }
        let port = db_meta_get(&state, META_MCP_PORT)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p >= 1024)
            .unwrap_or(DEFAULT_PORT);
        let existing = db_meta_get(&state, META_MCP_TOKEN)
            .ok()
            .flatten()
            .unwrap_or_default();
        let token = if existing.trim().is_empty() {
            let generated = generate_token();
            if db_meta_set(&state, META_MCP_TOKEN, &generated).is_err() {
                return;
            }
            generated
        } else {
            existing
        };
        (enabled, port, token)
    };
    if enabled {
        let _ = start_server(app, port, token);
    }
}

// ---------- HTTP ----------

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream
            .read(&mut tmp)
            .map_err(|e| format!("读取请求失败：{e}"))?;
        if n == 0 {
            return Err("连接已关闭".to_string());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 128 * 1024 {
            return Err("请求头过大".to_string());
        }
        if let Some(pos) = find_header_end(&buf) {
            header_end = pos + 4;
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or_else(|| "空请求".to_string())?;
    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| "缺少请求方法".to_string())?
        .to_string();
    let raw_path = parts.next().ok_or_else(|| "缺少请求路径".to_string())?;
    let path = raw_path.split('?').next().unwrap_or("/").to_string();
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let content_length = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > 4 * 1024 * 1024 {
        return Err("请求体过大".to_string());
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let want = remaining.min(tmp.len());
        let n = stream
            .read(&mut tmp[..want])
            .map_err(|e| format!("读取请求体失败：{e}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_length);
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: Option<&str>,
    body: &str,
    extra_headers: &[(&str, &str)],
) {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(ct) = content_type {
        head.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body.as_bytes());
    }
    let _ = stream.flush();
}

fn handle_connection(mut stream: TcpStream, app: AppHandle, token: String) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(210)));
    let request = match read_request(&mut stream) {
        Ok(req) => req,
        Err(message) => {
            respond(
                &mut stream,
                400,
                "Bad Request",
                Some("text/plain"),
                &message,
                &[],
            );
            return;
        }
    };
    if request.path != "/mcp" {
        respond(
            &mut stream,
            404,
            "Not Found",
            Some("text/plain"),
            "Not Found",
            &[],
        );
        return;
    }
    if request.method == "OPTIONS" {
        respond(
            &mut stream,
            204,
            "No Content",
            None,
            "",
            &[("Allow", "POST, OPTIONS")],
        );
        return;
    }
    if request.method != "POST" {
        respond(
            &mut stream,
            405,
            "Method Not Allowed",
            Some("application/json"),
            r#"{"error":"method_not_allowed"}"#,
            &[("Allow", "POST")],
        );
        return;
    }
    let expected = format!("Bearer {token}");
    let authorized = request
        .headers
        .get("authorization")
        .map(|value| value.trim() == expected)
        .unwrap_or(false);
    if !authorized {
        respond(
            &mut stream,
            401,
            "Unauthorized",
            Some("application/json"),
            r#"{"error":"unauthorized"}"#,
            &[("WWW-Authenticate", "Bearer")],
        );
        return;
    }
    let body_text = String::from_utf8_lossy(&request.body).to_string();
    let parsed: Value = match serde_json::from_str(&body_text) {
        Ok(v) => v,
        Err(_) => {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": "Parse error" }
            });
            respond(
                &mut stream,
                200,
                "OK",
                Some("application/json"),
                &err.to_string(),
                &[],
            );
            return;
        }
    };
    match handle_jsonrpc(&app, &parsed) {
        None => respond(&mut stream, 202, "Accepted", None, "", &[]),
        Some(reply) => respond(
            &mut stream,
            200,
            "OK",
            Some("application/json"),
            &reply.to_string(),
            &[("Mcp-Session-Id", "chronote-local")],
        ),
    }
}

fn handle_jsonrpc(app: &AppHandle, request: &Value) -> Option<Value> {
    // 通知（notifications/initialized 等）没有 id，不需要响应
    let id = request.get("id")?.clone();
    let method = match request.get("method").and_then(Value::as_str) {
        Some(method) => method,
        None => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32600, "message": "Invalid Request" }
            }))
        }
    };
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    let outcome: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            let version = if matches!(requested, "2024-11-05" | "2025-03-26" | "2025-06-18") {
                requested
            } else {
                "2025-03-26"
            };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "chronote", "version": env!("CARGO_PKG_VERSION") }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => {
            let state = app.state::<AppState>();
            let list: Vec<Value> = visible_tool_defs(&state)
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema
                    })
                })
                .collect();
            Ok(json!({ "tools": list }))
        }
        "tools/call" => {
            let name = match params.get("name").and_then(Value::as_str) {
                Some(name) if !name.trim().is_empty() => name.to_string(),
                _ => {
                    return Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32602, "message": "缺少工具名 name" }
                    }))
                }
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (text, is_error) = match execute_tool(app, &name, &arguments, "mcp") {
                Ok(value) => (
                    serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()),
                    false,
                ),
                Err(err) => (err.message, true),
            };
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": is_error
            }))
        }
        other => Err((-32601, format!("Method not found: {other}"))),
    };
    Some(match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

// ---------- stdio 桥（chronote --mcp-bridge） ----------

struct BridgeConfig {
    url: String,
    token: String,
}

fn bridge_config_path() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("CHRONOTE_DATA_DIR") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir).join("mcp.json"));
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "找不到 LOCALAPPDATA，无法定位 Chronote 数据目录".to_string())?;
    Ok(base.join("com.chronote.app").join("mcp.json"))
}

fn load_bridge_config() -> Result<BridgeConfig, String> {
    let path = bridge_config_path()?;
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "无法读取 {}：{e}。请先启动 Chronote 并在 设置 → 助手 启用本地 MCP 接入",
            path.display()
        )
    })?;
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("mcp.json 不是合法 JSON：{e}"))?;
    let url = value
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "mcp.json 缺少 url".to_string())?;
    let token = value
        .get("token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "mcp.json 缺少 token".to_string())?;
    Ok(BridgeConfig { url, token })
}

fn parse_local_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "只支持本机 http://127.0.0.1 地址".to_string())?;
    let (host, path) = match rest.split_once('/') {
        Some((host, tail)) => (host.to_string(), format!("/{tail}")),
        None => (rest.to_string(), "/".to_string()),
    };
    let port_text = host
        .strip_prefix("127.0.0.1:")
        .ok_or_else(|| "MCP 地址必须是 127.0.0.1".to_string())?;
    let port: u16 = port_text
        .parse()
        .map_err(|_| format!("MCP 端口不合法：{port_text}"))?;
    if port < 1024 {
        return Err("MCP 端口不合法（需 ≥ 1024）".to_string());
    }
    Ok((format!("127.0.0.1:{port}"), path))
}

fn forward_http(config: &BridgeConfig, request_body: &str) -> Result<Option<String>, String> {
    let (host, path) = parse_local_url(&config.url)?;
    let mut stream = TcpStream::connect(&host).map_err(|e| {
        format!(
            "无法连接 Chronote 本地 MCP 服务（请确认 Chronote 正在运行且已启用本地 MCP 接入）：{e}"
        )
    })?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(210)));
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{request_body}",
        config.token,
        request_body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("发送请求到 Chronote MCP 服务失败：{e}"))?;
    stream
        .flush()
        .map_err(|e| format!("发送请求到 Chronote MCP 服务失败：{e}"))?;
    let mut raw: Vec<u8> = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("读取 Chronote MCP 响应失败：{e}"))?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "MCP 服务响应格式不正确".to_string())?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    match status {
        200 => {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        202 | 204 => Ok(None),
        401 => Err("Chronote MCP 认证失败（Token 可能已重置，请重新复制配置）".to_string()),
        _ => {
            let snippet: String = body.trim().chars().take(300).collect();
            Err(format!("Chronote MCP 服务返回 HTTP {status}：{snippet}"))
        }
    }
}

/// stdio 桥入口：按行读取 MCP 客户端请求，转发给本机 HTTP 服务并把响应写回 stdout。
/// 返回进程退出码。
pub fn run_mcp_bridge() -> i32 {
    let config = match load_bridge_config() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("[chronote mcp-bridge] {message}");
            return 2;
        }
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Option<Value> = serde_json::from_str(trimmed).ok();
        let id = parsed.as_ref().and_then(|v| v.get("id")).cloned();
        match forward_http(&config, trimmed) {
            Ok(Some(body)) => {
                let _ = writeln!(out, "{body}");
                let _ = out.flush();
            }
            Ok(None) => {}
            Err(message) => {
                if let Some(id) = id {
                    let err = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": message }
                    });
                    let _ = writeln!(out, "{err}");
                    let _ = out.flush();
                }
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_local_url_accepts_loopback_and_rejects_remote() {
        assert_eq!(
            parse_local_url("http://127.0.0.1:3939/mcp").unwrap(),
            ("127.0.0.1:3939".to_string(), "/mcp".to_string())
        );
        assert!(parse_local_url("http://192.168.1.5:3939/mcp").is_err());
        assert!(parse_local_url("https://127.0.0.1:3939/mcp").is_err());
        assert!(parse_local_url("http://127.0.0.1:80/mcp").is_err());
        assert!(parse_local_url("http://127.0.0.1:abc/mcp").is_err());
    }

    #[test]
    fn generated_tokens_are_64_hex_chars_and_distinct() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
