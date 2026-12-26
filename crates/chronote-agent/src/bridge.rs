//! 助手进程的本机回环接口与事件出口。
//!
//! - 对应用壳：`POST /say` 提交一条用户消息并等待本回合结束；`GET /health` 探活。
//!   只监听 127.0.0.1 随机端口，所有请求要求 `Authorization: Bearer <token>`。
//! - 事件出口：后台线程把 `activity` / `delta` 事件 POST 回应用壳的 `/event`，
//!   由应用壳转成 Tauri 事件驱动界面（前端仍零网络）。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rig_harness::prelude::Wake;
use serde::Deserialize;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::config::AgentConfig;

pub const MAX_MESSAGE_CHARS: usize = 8000;
const SAY_WAIT_TIMEOUT: Duration = Duration::from_secs(600);
const DELTA_BATCH_MS: u64 = 30;
const DELTA_BATCH_BYTES: usize = 8 * 1024;

pub struct SayRequest {
    pub text: String,
    /// 重新生成本回合：投递前先把会话截到最后一条用户消息之前（应用壳已把展示记录同步删掉）。
    pub regenerate: bool,
    pub reply: Sender<Value>,
}

/// 由 HTTP 线程与 Bevy 世界共享：待处理消息队列 + 唤醒句柄 + 停止请求标志（第四批 §27）。
#[derive(Clone, Default)]
pub struct HttpShared {
    queue: Arc<Mutex<VecDeque<SayRequest>>>,
    wake: Arc<Mutex<Option<Wake>>>,
    cancel: Arc<AtomicBool>,
}

impl HttpShared {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_wake(&self, wake: Wake) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    pub fn enqueue(&self, request: SayRequest) {
        {
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.push_back(request);
        }
        let wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(wake) = wake {
            wake.wake();
        }
    }

    pub fn drain(&self) -> Vec<SayRequest> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.drain(..).collect()
    }

    /// 请求停止当前回合（幂等；没有在途回合时由消费方清掉即可）。
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(wake) = wake {
            wake.wake();
        }
    }

    /// 取走停止请求；返回是否有人请求过（取走即清零）。
    pub fn take_cancel(&self) -> bool {
        self.cancel.swap(false, Ordering::SeqCst)
    }
}

pub struct HttpEndpoint {
    pub port: u16,
    pub token: String,
}

fn new_token() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{a}{b}")
}

/// 绑定 127.0.0.1 随机端口并起监听线程；返回端口与访问 Token。
pub fn start_http(shared: HttpShared) -> Result<HttpEndpoint, String> {
    let server = Server::http("127.0.0.1:0").map_err(|e| format!("无法监听助手回环端口：{e}"))?;
    let tiny_http::ListenAddr::IP(addr) = server.server_addr();
    let port = addr.port();
    let token = new_token();
    let token_thread = token.clone();
    let thread_shared = shared.clone();
    thread::Builder::new()
        .name("chronote-agent-http".to_string())
        .spawn(move || {
            for request in server.incoming_requests() {
                let token = token_thread.clone();
                let shared = thread_shared.clone();
                let spawned = thread::Builder::new()
                    .name("chronote-agent-req".to_string())
                    .spawn(move || handle_request(request, &token, &shared));
                if spawned.is_err() {
                    // 线程起不来时丢弃该请求；客户端会收到连接关闭并报错。
                    eprintln!("[chronote-agent] 无法创建请求处理线程");
                }
            }
        })
        .map_err(|e| format!("无法启动助手回环监听线程：{e}"))?;
    Ok(HttpEndpoint { port, token })
}

fn authorized(request: &Request, token: &str) -> bool {
    let expected = format!("Bearer {token}");
    request
        .headers()
        .iter()
        .any(|header| header.field.equiv("Authorization") && header.value.as_str() == expected)
}

fn respond_json(request: Request, status: u16, value: &Value) -> std::io::Result<()> {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    let mut response = Response::from_string(text).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json; charset=utf-8") {
        response = response.with_header(header);
    }
    request.respond(response)
}

#[derive(Deserialize)]
struct SayWire {
    text: String,
    #[serde(default)]
    regenerate: bool,
}

fn handle_request(mut request: Request, token: &str, shared: &HttpShared) {
    let path = request
        .url()
        .split('?')
        .next()
        .unwrap_or_default()
        .to_string();
    let method = request.method().clone();
    if !authorized(&request, token) {
        let _ = respond_json(
            request,
            401,
            &json!({ "ok": false, "error": "未授权的请求" }),
        );
        return;
    }
    match (method, path.as_str()) {
        (Method::Get, "/health") => {
            let _ = respond_json(request, 200, &json!({ "ok": true }));
        }
        (Method::Post, "/cancel") => {
            // 幂等：置位即可，有没有在途回合由运行时判断；没有时下一次消费会清掉标志。
            shared.request_cancel();
            let _ = respond_json(request, 200, &json!({ "ok": true }));
        }
        (Method::Post, "/say") => {
            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                let _ = respond_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": format!("读取请求失败：{error}") }),
                );
                return;
            }
            let wire = match serde_json::from_str::<SayWire>(&body) {
                Ok(wire) => wire,
                Err(error) => {
                    let _ = respond_json(
                        request,
                        400,
                        &json!({ "ok": false, "error": format!("请求不是合法 JSON：{error}") }),
                    );
                    return;
                }
            };
            let text = wire.text.trim().to_string();
            if text.is_empty() {
                let _ = respond_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": "消息不能为空" }),
                );
                return;
            }
            if text.chars().count() > MAX_MESSAGE_CHARS {
                let _ = respond_json(
                    request,
                    400,
                    &json!({ "ok": false, "error": "消息过长（最多 8000 字）" }),
                );
                return;
            }
            let (reply_tx, reply_rx) = mpsc::channel::<Value>();
            shared.enqueue(SayRequest {
                text,
                regenerate: wire.regenerate,
                reply: reply_tx,
            });
            match reply_rx.recv_timeout(SAY_WAIT_TIMEOUT) {
                Ok(value) => {
                    let _ = respond_json(request, 200, &value);
                }
                Err(RecvTimeoutError::Timeout) => {
                    let _ = respond_json(
                        request,
                        504,
                        &json!({ "ok": false, "error": "助手响应超时" }),
                    );
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let _ =
                        respond_json(request, 500, &json!({ "ok": false, "error": "助手已停止" }));
                }
            }
        }
        _ => {
            let _ = respond_json(request, 404, &json!({ "ok": false, "error": "未找到接口" }));
        }
    }
}

/// 发回应用壳的事件出口（后台线程顺序 POST `/event`；发不出去只忽略，不阻塞主循环）。
#[derive(Clone)]
pub struct EventSink {
    tx: Sender<Value>,
}

impl EventSink {
    pub fn start(config: &AgentConfig) -> Self {
        let (tx, rx) = mpsc::channel::<Value>();
        let url = format!("{}/event", config.gateway_url);
        let token = config.gateway_token.clone();
        let spawned = thread::Builder::new()
            .name("chronote-agent-events".to_string())
            .spawn(move || {
                let client = reqwest::blocking::Client::builder()
                    .connect_timeout(Duration::from_secs(2))
                    .timeout(Duration::from_secs(5))
                    // 回环请求不走系统代理。
                    .no_proxy()
                    .build();
                let Ok(client) = client else {
                    eprintln!("[chronote-agent] 无法初始化事件推送客户端");
                    return;
                };
                // 文字增量按 30ms / 8KiB 合并；活动/工具事件作为屏障，先冲刷文字再发送。
                let mut delta_buf = String::new();
                let mut first_delta: Option<Instant> = None;
                let post = |value: &Value| {
                    let _ = client.post(&url).bearer_auth(&token).json(value).send();
                };
                let flush = |buf: &mut String, first: &mut Option<Instant>| {
                    if !buf.is_empty() {
                        post(&json!({ "kind": "delta", "text": buf.as_str() }));
                        buf.clear();
                    }
                    *first = None;
                };
                loop {
                    let received = if delta_buf.is_empty() {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    } else {
                        let deadline = first_delta.unwrap_or_else(Instant::now)
                            + Duration::from_millis(DELTA_BATCH_MS);
                        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    };
                    match received {
                        Ok(event) => {
                            if event.get("kind").and_then(Value::as_str) == Some("delta") {
                                let text = event
                                    .get("text")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default();
                                if delta_buf.is_empty() {
                                    first_delta = Some(Instant::now());
                                }
                                if !delta_buf.is_empty()
                                    && delta_buf.len() + text.len() > DELTA_BATCH_BYTES
                                {
                                    flush(&mut delta_buf, &mut first_delta);
                                    first_delta = Some(Instant::now());
                                }
                                delta_buf.push_str(text);
                                if delta_buf.len() >= DELTA_BATCH_BYTES {
                                    flush(&mut delta_buf, &mut first_delta);
                                }
                            } else {
                                flush(&mut delta_buf, &mut first_delta);
                                post(&event);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            flush(&mut delta_buf, &mut first_delta);
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            flush(&mut delta_buf, &mut first_delta);
                            break;
                        }
                    }
                }
            });
        if spawned.is_err() {
            eprintln!("[chronote-agent] 无法启动事件推送线程");
        }
        Self { tx }
    }

    pub fn send(&self, event: Value) {
        let _ = self.tx.send(event);
    }

    pub fn activity(&self, text: impl Into<String>) {
        self.send(json!({ "kind": "activity", "text": text.into() }));
    }

    pub fn delta(&self, text: &str) {
        if !text.is_empty() {
            self.send(json!({ "kind": "delta", "text": text }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    #[test]
    fn say_wire_defaults_regenerate_to_false() {
        let wire: SayWire = serde_json::from_str("{\"text\":\"你好\"}").unwrap();
        assert!(!wire.regenerate);
        let wire: SayWire =
            serde_json::from_str("{\"text\":\"你好\",\"regenerate\":true}").unwrap();
        assert!(wire.regenerate);
    }

    #[test]
    fn cancel_flag_is_idempotent_and_consumed_once() {
        let shared = HttpShared::new();
        assert!(!shared.take_cancel());
        shared.request_cancel();
        shared.request_cancel();
        assert!(shared.take_cancel());
        assert!(!shared.take_cancel());
    }

    #[test]
    fn event_sink_batches_delta_posts() {
        let server = tiny_http::Server::http("127.0.0.1:0").expect("test server");
        let port = server
            .server_addr()
            .to_ip()
            .map(|addr| addr.port())
            .unwrap_or(0);
        let posts = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let posts_thread = Arc::clone(&posts);
        let stop_thread = Arc::clone(&stop);
        thread::spawn(move || loop {
            if stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            if let Ok(Some(request)) = server.recv_timeout(Duration::from_millis(50)) {
                posts_thread.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = request.respond(Response::from_string("ok"));
            }
        });
        let config = AgentConfig {
            data_dir: std::env::temp_dir(),
            gateway_url: format!("http://127.0.0.1:{port}"),
            gateway_token: "test-token-1234567890".to_string(),
            provider: "openai".to_string(),
            base_url: "http://127.0.0.1:1/v1".to_string(),
            model: "mock".to_string(),
            api_key: "key".to_string(),
            context_window: None,
            session_id: "default".to_string(),
            parent_pipe: false,
        };
        let sink = EventSink::start(&config);
        for _ in 0..10_000 {
            sink.delta("字");
        }
        sink.activity("done");
        thread::sleep(Duration::from_millis(500));
        let count = posts.load(std::sync::atomic::Ordering::SeqCst);
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(
            count < 1_000,
            "10,000 个文字片段应被合并为远少于 1,000 次 POST，实际 {count}"
        );
    }
}
