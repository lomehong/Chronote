//! 助手进程的本机回环接口与事件出口。
//!
//! - 对应用壳：`POST /say` 提交一条用户消息并等待本回合结束；`GET /health` 探活。
//!   只监听 127.0.0.1 随机端口，所有请求要求 `Authorization: Bearer <token>`。
//! - 事件出口：后台线程把 `activity` / `delta` 事件 POST 回应用壳的 `/event`，
//!   由应用壳转成 Tauri 事件驱动界面（前端仍零网络）。

use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rig_harness::prelude::Wake;
use serde::Deserialize;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::config::AgentConfig;

pub const MAX_MESSAGE_CHARS: usize = 8000;
const SAY_WAIT_TIMEOUT: Duration = Duration::from_secs(600);

pub struct SayRequest {
    pub text: String,
    pub reply: Sender<Value>,
}

/// 由 HTTP 线程与 Bevy 世界共享：待处理消息队列 + 唤醒句柄。
#[derive(Clone, Default)]
pub struct HttpShared {
    queue: Arc<Mutex<VecDeque<SayRequest>>>,
    wake: Arc<Mutex<Option<Wake>>>,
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
                while let Ok(event) = rx.recv() {
                    let _ = client.post(&url).bearer_auth(&token).json(&event).send();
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
