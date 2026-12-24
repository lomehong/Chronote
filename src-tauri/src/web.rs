//! 联网检索、网页读取与本机浏览器操作（S13）。
//!
//! - `web_search`：请求必应搜索页（免密钥），解析标题 / 链接 / 摘要。发布构建固定官方搜索页；
//!   调试构建可用 `CHRONOTE_WEB_SEARCH_ENDPOINT` 指向本地 mock 供自动化测试。
//! - `web_fetch`：读取公开网页正文。只允许 http / https 与 80 / 443 端口；解析并拒绝本机 / 内网 /
//!   链路本地等非公网地址（重定向逐跳复核）；最多 5 次跳转、2 MB 响应体；HTML → 纯文本 + 标题。
//! - `browser_*`：启动本机已安装的 Microsoft Edge / Google Chrome（专用配置目录
//!   `<dataDir>/agent/browser-profile`，不读取日常浏览器登录态），通过本机回环 CDP（WebSocket）
//!   导航、查看页面编号元素快照、点击、输入、滚动与关闭。
//!   调试环境变量：`CHRONOTE_BROWSER_PATH` 指定浏览器路径；`CHRONOTE_BROWSER_HEADLESS=1` 无头模式（自动化测试）。
//!
//! 外联请求走 reqwest 默认代理策略（跟随系统 / 环境代理，根 Cargo.toml 已启用 `system-proxy`）；
//! 回环 CDP / 调试端口请求显式 `.no_proxy()`。

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use encoding_rs::Encoding;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const BING_ENDPOINT: &str = "https://www.bing.com/search";
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
const MAX_QUERY_CHARS: usize = 300;
const MAX_SEARCH_COUNT: usize = 10;
const DEFAULT_FETCH_CHARS: usize = 8_000;
const MAX_FETCH_CHARS: usize = 20_000;
const MAX_FETCH_BYTES: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

// ---------------------------------------------------------------------------
// 运行态：本机浏览器会话（存放在 AppState.web 的 Mutex 里）
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct WebRuntime {
    pub browser: Option<BrowserSession>,
}

pub struct BrowserSession {
    child: Child,
    port: u16,
    target_id: Option<String>,
    /// 本次会话的记录文件（`<dataDir>/agent/browser-session.json`）：正常关闭时删除，留着就说明没正常关闭。
    session_file: PathBuf,
}

impl WebRuntime {
    pub fn close_browser(&mut self) -> bool {
        if let Some(mut session) = self.browser.take() {
            kill_child_tree(&mut session.child);
            let _ = std::fs::remove_file(&session.session_file);
            true
        } else {
            false
        }
    }
}

impl Drop for WebRuntime {
    fn drop(&mut self) {
        self.close_browser();
    }
}

/// 应用退出时关闭由助手启动的本机浏览器（只关自己启动的专用实例，不碰用户已有的浏览器）。
pub fn shutdown(app: &AppHandle) {
    let _ = close_browser(app);
}

/// 关闭助手启动的浏览器；返回之前是否有浏览器在运行。
pub fn close_browser(app: &AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let mut runtime = state
        .web
        .lock()
        .map_err(|_| "浏览器运行态暂不可用".to_string())?;
    Ok(runtime.close_browser())
}

fn kill_child_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------------------------------------------------------------------
// 遗留实例清扫（技术方案 §24.3）
// ---------------------------------------------------------------------------

/// 会话记录文件名（`<dataDir>/agent/` 下）：记下本次启动的浏览器进程与调试端口，供下次启动时识别遗留实例。
const SESSION_FILE: &str = "browser-session.json";

/// 会话记录：浏览器主进程的 pid 与它监听的调试端口。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BrowserSessionRecord {
    pid: u32,
    port: u16,
}

/// 清扫结果（写日志与测试用）。
#[derive(Debug, PartialEq, Eq)]
enum SweepOutcome {
    /// 记录读不出来、netstat 跑不了，或记录的端口已经没人监听。
    NotRunning,
    /// 端口还在监听，但属主不是记录的进程，或不是浏览器：端口 / pid 被别的程序复用了，不是我们的实例。
    NotOurs,
    /// 经 CDP `Browser.close` 关闭。
    Closed,
    /// `Browser.close` 没能关掉，已强制结束进程树。
    Killed,
    /// 两种办法都没关掉（记录文件保留，下次启动再试）。
    StillRunning,
}

fn session_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agent").join(SESSION_FILE)
}

fn save_session_record(data_dir: &Path, record: BrowserSessionRecord) {
    let Ok(json) = serde_json::to_string(&record) else {
        return;
    };
    let _ = std::fs::write(session_file_path(data_dir), json);
}

/// 应用启动后在后台调用一次：关闭上次运行遗留的助手浏览器。主进程被强杀或崩溃时它没被关掉，
/// 会一直占着配置目录，下一次启动浏览器时 Chromium 把请求转交给它然后自己退出，浏览器工具就此失效。
pub fn sweep_orphan(app: &AppHandle) {
    let data_dir = app.state::<AppState>().data_dir.clone();
    sweep_orphan_dir(&data_dir);
}

/// 按数据目录清扫；没有会话记录文件时什么都不做。正常关闭的浏览器会删除记录文件，所以记录还在
/// 就说明上次没有正常关闭。遗留实例确认关掉（或已经不在、不是我们的）后删除记录；没关掉则保留，下次再试。
fn sweep_orphan_dir(data_dir: &Path) {
    let path = session_file_path(data_dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let outcome = match serde_json::from_str::<BrowserSessionRecord>(&text) {
        Ok(record) => close_recorded_browser(record),
        Err(_) => SweepOutcome::NotRunning,
    };
    if outcome == SweepOutcome::StillRunning {
        crate::logging::error("上次运行遗留的助手浏览器没能关闭，下次启动时再试");
        return;
    }
    let _ = std::fs::remove_file(&path);
    if matches!(outcome, SweepOutcome::Closed | SweepOutcome::Killed) {
        crate::logging::info(&format!("已关闭上次运行遗留的助手浏览器（{outcome:?}）"));
    }
}

/// 关闭会话记录对应的浏览器。身份判定靠「记录的 pid 仍然占着记录的端口」：只看 pid 会在它被别的
/// 进程复用后认错，只看端口会在端口被别的程序复用后认错——两者同时对上才是我们启动的那个实例，
/// 再确认映像是浏览器，避免误关用户自己的浏览器。
fn close_recorded_browser(record: BrowserSessionRecord) -> SweepOutcome {
    let Ok(output) = Command::new("netstat")
        .args(["-ano", "-p", "tcp"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return SweepOutcome::NotRunning;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    match parse_listener_pid(&text, record.port) {
        None => SweepOutcome::NotRunning,
        Some(owner) if owner != record.pid => SweepOutcome::NotOurs,
        Some(_) => {
            if !listener_is_browser(record.pid) {
                return SweepOutcome::NotOurs;
            }
            close_browser_gracefully(record.port);
            if wait_port_closed(record.port, Duration::from_secs(5)) {
                return SweepOutcome::Closed;
            }
            let _ = Command::new("taskkill")
                .args(["/PID", &record.pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if wait_port_closed(record.port, Duration::from_secs(3)) {
                SweepOutcome::Killed
            } else {
                SweepOutcome::StillRunning
            }
        }
    }
}

/// 从 `netstat -ano -p tcp` 的输出里找出在 `127.0.0.1:<port>` 上监听的进程 id。
/// 行形如 `  TCP    127.0.0.1:52345        0.0.0.0:0              LISTENING       12345`。
fn parse_listener_pid(netstat_output: &str, port: u16) -> Option<u32> {
    let local = format!("127.0.0.1:{port}");
    netstat_output.lines().find_map(|line| {
        let mut tokens = line.split_whitespace();
        if tokens.next()? != "TCP" || tokens.next()? != local {
            return None;
        }
        // 跳过外部地址，取状态：只有 LISTENING 行才算（已建立的连接本地地址也是这个端口）。
        if tokens.nth(1)? != "LISTENING" {
            return None;
        }
        tokens.next()?.parse().ok()
    })
}

/// 该 pid 的映像是否是助手能启动的浏览器（`tasklist /FI "PID eq <pid>" /FO CSV /NH`，输出形如
/// `"msedge.exe","1234","Console","1","200,000 K"`；没有对应进程时是本地化的一句提示，不含映像名）。
fn listener_is_browser(pid: u32) -> bool {
    Command::new("tasklist")
        .arg("/FI")
        .arg(format!("PID eq {pid}"))
        .arg("/FO")
        .arg("CSV")
        .arg("/NH")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| is_browser_image(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or(false)
}

fn is_browser_image(tasklist_output: &str) -> bool {
    let lower = tasklist_output.to_ascii_lowercase();
    ["\"msedge.exe\"", "\"chrome.exe\""]
        .iter()
        .any(|image| lower.contains(image))
}

/// 经浏览器级调试端点发 `Browser.close`：与用户点关闭窗口相同，浏览器正常收尾并释放配置目录。
fn close_browser_gracefully(port: u16) {
    let Some(ws_url) = browser_websocket_url(port) else {
        return;
    };
    if let Ok(mut cdp) = CdpSocket::connect(&ws_url) {
        let _ = cdp.send("Browser.close", json!({}));
    }
}

fn browser_websocket_url(port: u16) -> Option<String> {
    let client = loopback_client(Duration::from_millis(1500)).ok()?;
    let response = client
        .get(format!("http://127.0.0.1:{port}/json/version"))
        .send()
        .ok()?;
    let value: Value = response.json().ok()?;
    value
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn port_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// 等到调试端口不再接受连接（进程已退出）返回 true，超时返回 false。
fn wait_port_closed(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !port_open(port) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

struct BrowserExe {
    path: PathBuf,
    engine: String,
}

fn find_browser() -> Option<BrowserExe> {
    if let Ok(raw) = std::env::var("CHRONOTE_BROWSER_PATH") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_file() {
                return Some(BrowserExe {
                    path,
                    engine: "本机浏览器".to_string(),
                });
            }
        }
    }
    #[cfg(windows)]
    {
        let mut candidates: Vec<(PathBuf, &str)> = Vec::new();
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            candidates.push((
                PathBuf::from(pf86)
                    .join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
                "Microsoft Edge",
            ));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            let base = PathBuf::from(&pf);
            candidates.push((
                base.join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
                "Microsoft Edge",
            ));
            candidates.push((
                base.join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
                "Google Chrome",
            ));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(&local);
            candidates.push((
                base.join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
                "Microsoft Edge",
            ));
            candidates.push((
                base.join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
                "Google Chrome",
            ));
        }
        for (path, engine) in candidates {
            if path.is_file() {
                return Some(BrowserExe {
                    path,
                    engine: engine.to_string(),
                });
            }
        }
    }
    None
}

/// 设置页显示用：检测到的本机浏览器名称（未检测到返回 None）。
pub fn browser_availability() -> Option<String> {
    find_browser().map(|b| b.engine)
}

// ---------------------------------------------------------------------------
// 通用网络工具
// ---------------------------------------------------------------------------

fn external_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(BROWSER_UA)
        .build()
        .map_err(|e| format!("无法初始化网络客户端：{e}"))
}

fn loopback_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    // 回环请求不走系统代理。
    reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(2))
        .timeout(timeout)
        .build()
        .map_err(|e| format!("无法初始化本机客户端：{e}"))
}

fn error_chain(error: &dyn std::error::Error) -> String {
    let mut parts = vec![error.to_string()];
    let mut source = error.source();
    while let Some(current) = source {
        let text = current.to_string();
        if !parts.contains(&text) {
            parts.push(text);
        }
        source = current.source();
    }
    parts.join(" ← ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

// ---------------------------------------------------------------------------
// 网页搜索：必应结果页解析
// ---------------------------------------------------------------------------

fn search_endpoint() -> String {
    #[cfg(debug_assertions)]
    if let Ok(raw) = std::env::var("CHRONOTE_WEB_SEARCH_ENDPOINT") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    BING_ENDPOINT.to_string()
}

/// 搜索网页（免密钥）：返回 `{query, source, count, results: [{title, url, snippet}], note}`。
pub fn web_search(query: &str, count: Option<usize>) -> Result<Value, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("搜索关键词不能为空".to_string());
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!("搜索关键词最多 {MAX_QUERY_CHARS} 个字符"));
    }
    let count = count.unwrap_or(5).clamp(1, MAX_SEARCH_COUNT);
    let endpoint = search_endpoint();
    let mut url = url::Url::parse(&endpoint).map_err(|e| format!("搜索端点地址不合法：{e}"))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("q", query)
            .append_pair("setlang", "zh-cn")
            .append_pair("mkt", "zh-CN")
            .append_pair("count", &count.to_string());
    }
    let client = external_client()?;
    let response = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .send()
        .map_err(|e| format!("无法连接搜索服务：{}", error_chain(&e)))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("搜索服务返回 HTTP {}", status.as_u16()));
    }
    let html = response
        .text()
        .map_err(|e| format!("读取搜索结果失败：{}", error_chain(&e)))?;
    let results = parse_bing_results(&html, count)?;
    let note = if results.is_empty() {
        "没有找到结果：可以换一组关键词再试；也可能是搜索页结构变化。"
    } else {
        "以上是搜索结果摘要，不是全文。需要细节时用 web_fetch 打开具体结果页，或把链接告诉用户。"
    };
    Ok(json!({
        "query": query,
        "source": "Bing",
        "count": results.len(),
        "results": results,
        "note": note,
    }))
}

fn parse_bing_results(html: &str, limit: usize) -> Result<Vec<SearchResult>, String> {
    let block_start = Regex::new(r#"(?i)<li[^>]*class="[^"]*\bb_algo\b[^"]*"[^>]*>"#)
        .map_err(|e| format!("搜索解析规则初始化失败：{e}"))?;
    let heading = Regex::new(r#"(?is)<h2[^>]*>.*?<a[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
        .map_err(|e| format!("搜索解析规则初始化失败：{e}"))?;
    let para = Regex::new(r"(?is)<p[^>]*>(.*?)</p>")
        .map_err(|e| format!("搜索解析规则初始化失败：{e}"))?;
    let mut starts: Vec<usize> = block_start.find_iter(html).map(|m| m.start()).collect();
    starts.push(html.len());
    let mut results: Vec<SearchResult> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for window in starts.windows(2) {
        let segment = &html[window[0]..window[1]];
        let Some(cap) = heading.captures(segment) else {
            continue;
        };
        let raw_href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let title = html_to_text(cap.get(2).map(|m| m.as_str()).unwrap_or(""));
        let snippet = para
            .captures(segment)
            .map(|cap| html_to_text(cap.get(1).map(|m| m.as_str()).unwrap_or("")))
            .unwrap_or_default();
        let Some(url) = normalize_result_url(raw_href) else {
            continue;
        };
        if title.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        results.push(SearchResult {
            title: truncate_chars(&title, 160),
            url,
            snippet: truncate_chars(&snippet, 400),
        });
        if results.len() >= limit {
            break;
        }
    }
    Ok(results)
}

/// 只保留 http/https 结果链接；解码必应 `bing.com/ck/a?...&u=a1<base64url>` 跳转链接。
fn normalize_result_url(raw: &str) -> Option<String> {
    let decoded = decode_entities(raw.trim());
    let parsed = url::Url::parse(&decoded).ok()?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    if (host == "www.bing.com" || host == "bing.com") && parsed.path() == "/ck/a" {
        for (key, value) in parsed.query_pairs() {
            if key == "u" {
                let encoded = value.strip_prefix("a1").unwrap_or(&value);
                if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(encoded)
                {
                    if let Ok(inner_url) = String::from_utf8(bytes) {
                        if let Ok(inner) = url::Url::parse(&inner_url) {
                            if inner.scheme() == "http" || inner.scheme() == "https" {
                                return Some(inner.to_string());
                            }
                        }
                    }
                }
            }
        }
        return None;
    }
    Some(parsed.to_string())
}

// ---------------------------------------------------------------------------
// 网页读取：公网地址守卫 + 手动重定向 + HTML → 文本
// ---------------------------------------------------------------------------

fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    !(v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_documentation()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_v4(mapped);
            }
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (seg[0] & 0xffc0) == 0xfe80 // link local fe80::/10
                || (seg[0] == 0x2001 && seg[1] == 0x0db8)) // 文档地址 2001:db8::/32
        }
    }
}

/// 校验一个待读取地址，返回 (主机名, 第一个公网地址)。拒绝非 http/https、用户信息、非常规端口、
/// 本机 / 内网 / 链路本地等非公网地址（域名解析出的每个地址都必须是公网地址）。
fn validate_public_target(url: &url::Url) -> Result<(String, SocketAddr), String> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("只能读取 http / https 网页".to_string());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("不接受带用户名或密码的网址".to_string());
    }
    let port = match url.port() {
        None => {
            if scheme == "https" {
                443
            } else {
                80
            }
        }
        Some(port) if port == 80 || port == 443 => port,
        Some(_) => return Err("只允许访问 80 / 443 端口的公开网页".to_string()),
    };
    let host = url
        .host_str()
        .ok_or_else(|| "网址缺少主机名".to_string())?
        .to_string();
    let addrs: Vec<SocketAddr> = match url.host() {
        Some(url::Host::Ipv4(ip)) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
        Some(url::Host::Ipv6(ip)) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
        Some(url::Host::Domain(domain)) => {
            let lower = domain.to_ascii_lowercase();
            if lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
            {
                return Err(format!("只能读取公开互联网地址，已拒绝：{domain}"));
            }
            (lower.as_str(), port)
                .to_socket_addrs()
                .map_err(|e| format!("无法解析域名 {domain}：{e}"))?
                .collect()
        }
        None => return Err("网址缺少主机名".to_string()),
    };
    if addrs.is_empty() {
        return Err(format!("域名 {host} 没有解析结果"));
    }
    for addr in &addrs {
        if !is_public_ip(addr.ip()) {
            return Err(format!("只能读取公开互联网地址，已拒绝：{host}"));
        }
    }
    let host_clean = host.trim_matches(['[', ']']).to_string();
    Ok((host_clean, addrs[0]))
}

fn fetch_client(pinned: Option<(&str, SocketAddr)>) -> Result<reqwest::blocking::Client, String> {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(BROWSER_UA);
    if let Some((host, addr)) = pinned {
        builder = builder.resolve(host, addr);
    }
    builder
        .build()
        .map_err(|e| format!("无法初始化网页读取客户端：{e}"))
}

fn decode_bytes(bytes: &[u8], content_type: &str) -> String {
    let mut label: Option<String> = None;
    for part in content_type.split(';').skip(1) {
        let trimmed = part.trim();
        if let Some(rest) = trimmed
            .strip_prefix("charset=")
            .or_else(|| trimmed.strip_prefix("CHARSET="))
        {
            label = Some(rest.trim().trim_matches('"').to_string());
            break;
        }
    }
    if label.is_none() {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
        if let Some(pos) = head.find("charset=") {
            let rest = &head[pos + "charset=".len()..];
            let cleaned: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !cleaned.is_empty() {
                label = Some(cleaned);
            }
        }
    }
    if let Some(encoding) = label
        .as_deref()
        .and_then(|l| Encoding::for_label(l.as_bytes()))
    {
        let (text, _, _) = encoding.decode(bytes);
        return text.into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// 读取公开网页正文：返回 `{url, title, text, truncated, chars}`。
pub fn web_fetch(raw_url: &str, max_chars: Option<usize>) -> Result<Value, String> {
    let max_chars = max_chars
        .unwrap_or(DEFAULT_FETCH_CHARS)
        .clamp(500, MAX_FETCH_CHARS);
    let mut current = url::Url::parse(raw_url.trim()).map_err(|e| format!("网址不合法：{e}"))?;
    let mut redirects = 0usize;
    loop {
        let (host, addr) = validate_public_target(&current)?;
        let client = fetch_client(Some((host.as_str(), addr)))?;
        let response = client
            .get(current.clone())
            .header(
                "Accept",
                "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.5",
            )
            .header("Accept-Language", "zh-CN,zh;q=0.8,en;q=0.5")
            .send()
            .map_err(|e| format!("无法读取网页：{}", error_chain(&e)))?;
        let status = response.status();
        if status.is_redirection() {
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err("网页跳转次数过多（超过 5 次）".to_string());
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| "网页跳转缺少目标地址".to_string())?;
            let next = current
                .join(location)
                .map_err(|e| format!("网页跳转地址不合法：{e}"))?;
            current = next;
            continue;
        }
        if !status.is_success() {
            return Err(format!("网页返回 HTTP {}：{}", status.as_u16(), current));
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let lower_ct = content_type.to_ascii_lowercase();
        let is_text = lower_ct.is_empty()
            || lower_ct.contains("text/html")
            || lower_ct.contains("application/xhtml")
            || lower_ct.contains("text/plain");
        if !is_text {
            return Err(format!(
                "不是文本网页（Content-Type: {}）",
                content_type.trim()
            ));
        }
        let mut limited = response.take((MAX_FETCH_BYTES + 1) as u64);
        let mut bytes: Vec<u8> = Vec::new();
        limited
            .read_to_end(&mut bytes)
            .map_err(|e| format!("读取网页内容失败：{}", error_chain(&e)))?;
        let mut body_truncated = false;
        if bytes.len() > MAX_FETCH_BYTES {
            bytes.truncate(MAX_FETCH_BYTES);
            body_truncated = true;
        }
        let decoded = decode_bytes(&bytes, &content_type);
        let (title, full_text) = if lower_ct.contains("text/plain") {
            (String::new(), normalize_text_lines(&decoded))
        } else {
            (extract_title(&decoded), html_to_text(&decoded))
        };
        let total_chars = full_text.chars().count();
        let text_truncated = total_chars > max_chars;
        let text = truncate_chars(&full_text, max_chars);
        let mut value = json!({
            "url": current.as_str(),
            "title": title,
            "text": text,
            "chars": total_chars,
            "truncated": body_truncated || text_truncated,
        });
        if text.trim().is_empty() {
            value["note"] = json!(
                "页面没有可读的正文（可能需要脚本渲染）；可以尝试用 browser_navigate 打开网页。"
            );
        }
        return Ok(value);
    }
}

fn extract_title(html: &str) -> String {
    let Ok(re) = Regex::new(r"(?is)<title[^>]*>(.*?)</title>") else {
        return String::new();
    };
    let raw = re
        .captures(html)
        .and_then(|cap| cap.get(1))
        .map(|m| m.as_str())
        .unwrap_or("");
    let stripped = Regex::new(r"(?s)<[^>]*>")
        .map(|r| r.replace_all(raw, " ").into_owned())
        .unwrap_or_else(|_| raw.to_string());
    truncate_chars(&normalize_text_lines(&decode_entities(&stripped)), 200)
}

/// 把 HTML 粗略转换为可读纯文本：去脚本样式、块级标签换行、去标签、解码常见实体、压缩空白。
pub fn html_to_text(html: &str) -> String {
    let mut text = html.to_string();
    for tag in ["script", "style", "noscript", "svg", "template"] {
        if let Ok(re) = Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")) {
            text = re.replace_all(&text, " ").into_owned();
        }
    }
    if let Ok(re) = Regex::new(r"(?s)<!--.*?-->") {
        text = re.replace_all(&text, " ").into_owned();
    }
    if let Ok(re) = Regex::new(
        r"(?i)<\s*/?\s*(?:br|p|div|li|ul|ol|h[1-6]|tr|td|th|table|section|article|header|footer|nav|aside|main|blockquote|pre)\b[^>]*>",
    ) {
        text = re.replace_all(&text, "\n").into_owned();
    }
    if let Ok(re) = Regex::new(r"(?s)<[^>]*>") {
        text = re.replace_all(&text, "").into_owned();
    }
    normalize_text_lines(&decode_entities(&text))
}

fn normalize_text_lines(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for line in text.lines() {
        let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push(String::new());
            }
        } else {
            blank_run = 0;
            out.push(collapsed);
        }
    }
    while out.last().map(|line| line.is_empty()).unwrap_or(false) {
        out.pop();
    }
    out.join("\n")
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            rest = "";
            break;
        };
        let token = &rest[1..end];
        if token.len() > 12 || token.is_empty() {
            out.push('&');
            rest = &rest[1..];
            continue;
        }
        let replacement: Option<String> = if let Some(num) = token
            .strip_prefix("#x")
            .or_else(|| token.strip_prefix("#X"))
        {
            u32::from_str_radix(num, 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
        } else if let Some(num) = token.strip_prefix('#') {
            num.parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
        } else {
            match token {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" => Some("'".to_string()),
                "nbsp" => Some(" ".to_string()),
                "ensp" | "emsp" | "thinsp" => Some(" ".to_string()),
                "mdash" => Some("—".to_string()),
                "ndash" => Some("–".to_string()),
                "hellip" => Some("…".to_string()),
                "middot" => Some("·".to_string()),
                "ldquo" => Some("“".to_string()),
                "rdquo" => Some("”".to_string()),
                "lsquo" => Some("‘".to_string()),
                "rsquo" => Some("’".to_string()),
                "laquo" => Some("«".to_string()),
                "raquo" => Some("»".to_string()),
                "copy" => Some("©".to_string()),
                "reg" => Some("®".to_string()),
                "times" => Some("×".to_string()),
                "yen" => Some("¥".to_string()),
                _ => None,
            }
        };
        if let Some(value) = replacement {
            out.push_str(&value);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// 本机浏览器（CDP over loopback WebSocket）
// ---------------------------------------------------------------------------

const SNAPSHOT_JS: &str = r#"(() => {
  const clean = (s) => String(s || "").replace(/\s+/g, " ").trim();
  const visible = (el) => {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && Number(style.opacity) !== 0;
  };
  document.querySelectorAll("[data-chronote-idx]").forEach((el) => el.removeAttribute("data-chronote-idx"));
  const lines = [];
  let index = 0;
  const candidates = document.querySelectorAll("a[href], button, input, textarea, select, [role=button], [role=link], [contenteditable=true]");
  for (const el of candidates) {
    if (index >= 120) break;
    if (!visible(el) || el.disabled) continue;
    const tag = el.tagName.toLowerCase();
    const role = el.getAttribute("role");
    const kind = tag === "a" ? "link" : tag === "button" ? "button" : tag === "textarea" ? "textarea" : tag === "select" ? "select" : tag === "input" ? ("input:" + (el.getAttribute("type") || "text")) : (role || "element");
    const name = clean(el.getAttribute("aria-label") || el.innerText || el.value || el.getAttribute("placeholder") || el.getAttribute("name") || el.getAttribute("title") || "").slice(0, 120);
    index += 1;
    el.setAttribute("data-chronote-idx", String(index));
    const href = tag === "a" && el.href ? " -> " + String(el.href).slice(0, 200) : "";
    lines.push("[" + index + "] " + kind + " \"" + name + "\"" + href);
  }
  const bodyText = document.body ? String(document.body.innerText || "") : "";
  const text = bodyText.split(/\n+/).map((line) => line.replace(/[ \t]+/g, " ").trim()).filter(Boolean).join("\n").slice(0, 5000);
  return JSON.stringify({ title: document.title || "", url: location.href, text, elements: lines });
})()"#;

const PAGE_INFO_JS: &str = r#"(() => {
  const bodyText = document.body ? String(document.body.innerText || "") : "";
  const text = bodyText.split(/\n+/).map((line) => line.replace(/[ \t]+/g, " ").trim()).filter(Boolean).join("\n").slice(0, 12000);
  return JSON.stringify({ title: document.title || "", url: location.href, text });
})()"#;

const CLICK_JS: &str = r#"(() => {
  const el = document.querySelector('[data-chronote-idx="__INDEX__"]');
  if (!el) return JSON.stringify({ found: false });
  el.scrollIntoView({ block: "center", behavior: "instant" });
  if (typeof el.focus === "function") el.focus();
  el.click();
  return JSON.stringify({ found: true, text: String(el.innerText || el.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim().slice(0, 80) });
})()"#;

const TYPE_JS: &str = r#"(() => {
  const el = document.querySelector('[data-chronote-idx="__INDEX__"]');
  if (!el) return JSON.stringify({ ok: false, reason: "missing" });
  const isField = el.tagName === "INPUT" || el.tagName === "TEXTAREA";
  const editable = el.getAttribute("contenteditable") === "true" || el.isContentEditable;
  if (!isField && !editable) return JSON.stringify({ ok: false, reason: "not_editable" });
  el.focus();
  if (isField) {
    const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
    if (setter) setter.call(el, __TEXT__); else el.value = __TEXT__;
  } else {
    el.textContent = __TEXT__;
  }
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
  let submitted = false;
  if (__SUBMIT__) {
    if (el.tagName === "INPUT" && el.form && typeof el.form.requestSubmit === "function") {
      el.form.requestSubmit();
      submitted = true;
    } else {
      el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true }));
      el.dispatchEvent(new KeyboardEvent("keyup", { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true }));
      submitted = true;
    }
  }
  return JSON.stringify({ ok: true, submitted });
})()"#;

const SCROLL_JS: &str = r#"(() => {
  const delta = Math.round(window.innerHeight * 0.85) * __DIR__ * __PAGES__;
  window.scrollBy(0, delta);
  return JSON.stringify({ scroll_y: Math.round(window.scrollY), scroll_height: Math.round(document.documentElement.scrollHeight) });
})()"#;

struct CdpSocket {
    socket: tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    next_id: u64,
}

impl CdpSocket {
    fn connect(ws_url: &str) -> Result<Self, String> {
        let (mut socket, _) =
            tungstenite::connect(ws_url).map_err(|e| format!("无法连接浏览器调试通道：{e}"))?;
        if let tungstenite::stream::MaybeTlsStream::Plain(stream) = socket.get_mut() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(12)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(12)));
        }
        Ok(CdpSocket { socket, next_id: 1 })
    }

    fn send(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({ "id": id, "method": method, "params": params });
        self.socket
            .send(tungstenite::Message::text(payload.to_string()))
            .map_err(|e| format!("发送浏览器指令失败：{e}"))?;
        loop {
            let message = self
                .socket
                .read()
                .map_err(|e| format!("等待浏览器响应失败：{e}"))?;
            let text = match message {
                tungstenite::Message::Text(text) => text.as_str().to_string(),
                tungstenite::Message::Close(_) => {
                    return Err("浏览器调试通道已关闭".to_string());
                }
                _ => continue,
            };
            let value: Value = match serde_json::from_str(&text) {
                Ok(value) => value,
                Err(_) => continue,
            };
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = value.get("error") {
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误");
                return Err(format!("浏览器返回错误：{message}"));
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn eval(&mut self, expression: &str) -> Result<Value, String> {
        let result = self.send(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if let Some(details) = result.get("exceptionDetails") {
            let message = details
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("脚本执行异常");
            return Err(format!("页面脚本执行失败：{message}"));
        }
        Ok(result
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    fn eval_json(&mut self, expression: &str) -> Result<Value, String> {
        let raw = self.eval(expression)?;
        let text = raw
            .as_str()
            .ok_or_else(|| "页面返回的不是字符串".to_string())?;
        serde_json::from_str(text).map_err(|e| format!("页面返回的数据无法解析：{e}"))
    }
}

fn free_loopback_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("无法分配本机端口：{e}"))?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|e| format!("无法读取本机端口：{e}"))
}

fn wait_cdp_ready(port: u16, child: &mut Child) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(25);
    let client = loopback_client(Duration::from_millis(1500))?;
    let url = format!("http://127.0.0.1:{port}/json/version");
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("浏览器提前退出（{status}）"));
        }
        if let Ok(response) = client.get(&url).send() {
            if response.status().is_success() {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err("等待浏览器调试端口超时（25 秒）".to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn launch_browser(profile_dir: &Path, data_dir: &Path) -> Result<BrowserSession, String> {
    let exe = find_browser()
        .ok_or_else(|| "未找到本机 Microsoft Edge 或 Google Chrome，无法操作浏览器".to_string())?;
    std::fs::create_dir_all(profile_dir)
        .map_err(|e| format!("无法创建浏览器配置目录（{}）：{e}", data_dir.display()))?;
    let port = free_loopback_port()?;
    let mut command = Command::new(&exe.path);
    command
        .arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-extensions")
        .arg("--disable-sync")
        .arg("--disable-default-apps")
        .arg("--disable-background-networking")
        .arg("--disable-component-update")
        .arg("--disable-popup-blocking")
        .arg("--remote-allow-origins=*")
        .arg("--window-size=1280,900");
    #[cfg(debug_assertions)]
    if std::env::var("CHRONOTE_BROWSER_HEADLESS").as_deref() == Ok("1") {
        command.arg("--headless=new").arg("--disable-gpu");
    }
    command
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW：不弹出额外控制台窗口（浏览器自己的窗口照常显示）。
        command.creation_flags(0x0800_0000);
    }
    let child = command
        .spawn()
        .map_err(|e| format!("无法启动 {}：{e}", exe.engine))?;
    let mut session = BrowserSession {
        child,
        port,
        target_id: None,
        session_file: session_file_path(data_dir),
    };
    if let Err(error) = wait_cdp_ready(port, &mut session.child) {
        kill_child_tree(&mut session.child);
        return Err(error);
    }
    // 记下这次启动的进程与端口：万一主进程被强杀、没走到正常关闭，下次启动时按它把遗留实例清扫掉。
    save_session_record(
        data_dir,
        BrowserSessionRecord {
            pid: session.child.id(),
            port,
        },
    );
    Ok(session)
}

fn ensure_browser(runtime: &mut WebRuntime, data_dir: &Path) -> Result<(), String> {
    if let Some(session) = runtime.browser.as_mut() {
        match session.child.try_wait() {
            Ok(None) => return Ok(()),
            _ => {
                runtime.browser = None;
            }
        }
    }
    // 上次运行遗留的实例（如果有）还占着配置目录：先清扫，否则新进程会转交给它然后自己退出。
    sweep_orphan_dir(data_dir);
    let profile = data_dir.join("agent").join("browser-profile");
    let session = launch_browser(&profile, data_dir)?;
    runtime.browser = Some(session);
    Ok(())
}

fn list_pages(port: u16) -> Result<Vec<Value>, String> {
    let client = loopback_client(Duration::from_secs(3))?;
    let response = client
        .get(format!("http://127.0.0.1:{port}/json/list"))
        .send()
        .map_err(|e| format!("无法读取浏览器页面列表：{e}"))?;
    let text = response
        .text()
        .map_err(|e| format!("读取浏览器页面列表失败：{e}"))?;
    serde_json::from_str::<Vec<Value>>(&text)
        .map_err(|e| format!("浏览器页面列表不是合法 JSON：{e}"))
}

fn page_pair(page: &Value) -> Option<(String, String)> {
    if page.get("type").and_then(Value::as_str) != Some("page") {
        return None;
    }
    let id = page.get("id").and_then(Value::as_str)?.to_string();
    let ws_url = page
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)?
        .to_string();
    Some((id, ws_url))
}

fn page_target(port: u16, preferred: Option<&str>) -> Result<(String, String), String> {
    let pages = list_pages(port)?;
    if let Some(preferred_id) = preferred {
        for page in &pages {
            if let Some((id, ws_url)) = page_pair(page) {
                if id == preferred_id {
                    return Ok((id, ws_url));
                }
            }
        }
    }
    for page in &pages {
        if let Some(pair) = page_pair(page) {
            return Ok(pair);
        }
    }
    let client = loopback_client(Duration::from_secs(4))?;
    let response = client
        .request(
            reqwest::Method::PUT,
            format!("http://127.0.0.1:{port}/json/new?about:blank"),
        )
        .send()
        .map_err(|e| format!("无法在浏览器中新建标签页：{e}"))?;
    let text = response
        .text()
        .map_err(|e| format!("读取新标签页信息失败：{e}"))?;
    let page: Value =
        serde_json::from_str(&text).map_err(|e| format!("新标签页信息不是合法 JSON：{e}"))?;
    page_pair(&page).ok_or_else(|| "无法获取浏览器页面调试地址".to_string())
}

fn browser_with_page<T>(
    app: &AppHandle,
    action: impl FnOnce(&mut CdpSocket, &mut BrowserSession, u16) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppState>();
    let data_dir = state.data_dir.clone();
    let mut runtime = state
        .web
        .lock()
        .map_err(|_| "浏览器运行态暂不可用".to_string())?;
    ensure_browser(&mut runtime, &data_dir)?;
    let session = runtime
        .browser
        .as_mut()
        .ok_or_else(|| "浏览器尚未启动".to_string())?;
    let port = session.port;
    let (target_id, ws_url) = page_target(port, session.target_id.as_deref())?;
    session.target_id = Some(target_id);
    let mut cdp = CdpSocket::connect(&ws_url)?;
    action(&mut cdp, session, port)
}

fn wait_document_ready(cdp: &mut CdpSocket, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let mut last_error = String::new();
    while Instant::now() < deadline {
        match cdp.eval("document.readyState") {
            Ok(Value::String(state)) if state == "complete" => {
                std::thread::sleep(Duration::from_millis(150));
                return Ok(());
            }
            Ok(_) => {}
            Err(error) => last_error = error,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if last_error.is_empty() {
        Err("等待页面加载超时".to_string())
    } else {
        Err(format!(
            "等待页面加载超时：{}",
            truncate_chars(&last_error, 160)
        ))
    }
}

fn read_page_info(cdp: &mut CdpSocket) -> Result<Value, String> {
    cdp.eval_json(PAGE_INFO_JS)
}

/// 导航后的等待：等文档加载完成且地址变化（同地址刷新时最多多等约 0.6 秒）。
fn wait_after_navigate(
    cdp: &mut CdpSocket,
    previous_url: Option<&str>,
    timeout: Duration,
) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(200));
    let deadline = Instant::now() + timeout;
    let mut saw_loading = false;
    let mut last_error = String::new();
    while Instant::now() < deadline {
        match cdp.eval("document.readyState") {
            Ok(Value::String(state)) if state == "complete" => {
                let current = cdp
                    .eval("location.href")
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string));
                let changed = previous_url
                    .map(|old| current.as_deref() != Some(old))
                    .unwrap_or(true);
                if changed || saw_loading {
                    std::thread::sleep(Duration::from_millis(150));
                    return Ok(());
                }
                if Instant::now() + Duration::from_millis(500) >= deadline {
                    return Ok(());
                }
            }
            Ok(Value::String(_)) => saw_loading = true,
            Ok(_) => {}
            Err(error) => last_error = error,
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if last_error.is_empty() {
        Err("等待页面加载超时".to_string())
    } else {
        Err(format!(
            "等待页面加载超时：{}",
            truncate_chars(&last_error, 160)
        ))
    }
}

/// 点击 / 提交后如果打开了新标签页：记住新标签页，后续工具调用切换到它。
fn adopt_new_tab(port: u16, session: &mut BrowserSession, before: &[String]) -> bool {
    if let Ok(pages) = list_pages(port) {
        for page in pages.iter().rev() {
            if let Some((id, _)) = page_pair(page) {
                if !before.contains(&id) {
                    session.target_id = Some(id);
                    return true;
                }
            }
        }
    }
    false
}

fn current_page_ids(port: u16) -> Vec<String> {
    list_pages(port)
        .map(|pages| {
            pages
                .iter()
                .filter_map(page_pair)
                .map(|(id, _)| id)
                .collect()
        })
        .unwrap_or_default()
}

fn normalize_browser_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("网址不能为空".to_string());
    }
    let parsed =
        url::Url::parse(trimmed).map_err(|_| "网址需以 http:// 或 https:// 开头".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("只能打开 http / https 网页".to_string());
    }
    if parsed.host_str().is_none() {
        return Err("网址缺少主机名".to_string());
    }
    Ok(parsed.to_string())
}

/// 在助手专用浏览器里打开网页（http/https），返回标题、最终地址与正文节选。
pub fn browser_navigate(app: &AppHandle, raw_url: &str) -> Result<Value, String> {
    let url = normalize_browser_url(raw_url)?;
    browser_with_page(app, |cdp, session, port| {
        let before = current_page_ids(port);
        let previous_url = read_page_info(cdp)
            .ok()
            .and_then(|info| info.get("url").and_then(Value::as_str).map(str::to_string));
        cdp.send("Page.enable", json!({}))?;
        let result = cdp.send("Page.navigate", json!({ "url": url }))?;
        if let Some(error) = result.get("errorText").and_then(Value::as_str) {
            if !error.is_empty() {
                return Err(format!("打开网页失败：{error}"));
            }
        }
        wait_after_navigate(cdp, previous_url.as_deref(), Duration::from_secs(25))?;
        let _ = adopt_new_tab(port, session, &before);
        let info = read_page_info(cdp)?;
        let text = info.get("text").and_then(Value::as_str).unwrap_or("");
        Ok(json!({
            "url": info.get("url").cloned().unwrap_or(Value::Null),
            "title": info.get("title").cloned().unwrap_or(Value::Null),
            "text_excerpt": truncate_chars(text, 1500),
            "note": "需要继续操作时先调用 browser_snapshot 查看页面文字与带编号的交互元素，再用 browser_click / browser_type。",
        }))
    })
}

/// 读取当前页面：标题、地址、正文节选与带编号的可见交互元素（点击 / 输入时使用编号）。
pub fn browser_snapshot(app: &AppHandle) -> Result<Value, String> {
    browser_with_page(app, |cdp, _session, _port| {
        let parsed = cdp.eval_json(SNAPSHOT_JS)?;
        Ok(json!({
            "url": parsed.get("url").cloned().unwrap_or(Value::Null),
            "title": parsed.get("title").cloned().unwrap_or(Value::Null),
            "text": parsed.get("text").cloned().unwrap_or(Value::Null),
            "elements": parsed.get("elements").cloned().unwrap_or_else(|| json!([])),
            "note": "elements 每行格式：[编号] 类型 \"名称\" [-> 链接]；用 browser_click / browser_type 传入编号操作。",
        }))
    })
}

/// 点击指定编号的页面元素，等待页面稳定后返回结果。
pub fn browser_click(app: &AppHandle, index: u64) -> Result<Value, String> {
    if index == 0 || index > 1000 {
        return Err("元素编号不合法；请先调用 browser_snapshot 查看编号".to_string());
    }
    browser_with_page(app, |cdp, session, port| {
        let before = current_page_ids(port);
        let js = CLICK_JS.replace("__INDEX__", &index.to_string());
        let parsed = cdp.eval_json(&js)?;
        if parsed.get("found").and_then(Value::as_bool) != Some(true) {
            return Err(format!(
                "找不到编号为 {index} 的元素；页面可能已变化，请先调用 browser_snapshot 重新查看"
            ));
        }
        std::thread::sleep(Duration::from_millis(700));
        let new_tab = adopt_new_tab(port, session, &before);
        if new_tab {
            return Ok(json!({
                "clicked": true,
                "new_tab": true,
                "note": "点击后打开了新标签页，请调用 browser_snapshot 查看新页面。",
            }));
        }
        let _ = wait_document_ready(cdp, Duration::from_secs(8));
        let info = read_page_info(cdp).unwrap_or(Value::Null);
        Ok(json!({
            "clicked": true,
            "element": parsed.get("text").cloned().unwrap_or(Value::Null),
            "url": info.get("url").cloned().unwrap_or(Value::Null),
            "title": info.get("title").cloned().unwrap_or(Value::Null),
        }))
    })
}

/// 在指定编号的输入框 / 文本域中输入文字；`submit = true` 时提交（表单 submit 或回车）。
pub fn browser_type(
    app: &AppHandle,
    index: u64,
    text: &str,
    submit: bool,
) -> Result<Value, String> {
    if index == 0 || index > 1000 {
        return Err("元素编号不合法；请先调用 browser_snapshot 查看编号".to_string());
    }
    if text.chars().count() > 2000 {
        return Err("输入文字过长（最多 2000 个字符）".to_string());
    }
    let text_js = serde_json::to_string(text).map_err(|e| format!("输入文字编码失败：{e}"))?;
    browser_with_page(app, |cdp, session, port| {
        let before = current_page_ids(port);
        let js = TYPE_JS
            .replace("__INDEX__", &index.to_string())
            .replace("__TEXT__", &text_js)
            .replace("__SUBMIT__", if submit { "true" } else { "false" });
        let parsed = cdp.eval_json(&js)?;
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            let reason = parsed.get("reason").and_then(Value::as_str).unwrap_or("");
            let message = match reason {
                "missing" => format!(
                    "找不到编号为 {index} 的元素；页面可能已变化，请先调用 browser_snapshot 重新查看"
                ),
                "not_editable" => format!("编号为 {index} 的元素不是输入框或文本域"),
                _ => "输入失败".to_string(),
            };
            return Err(message);
        }
        std::thread::sleep(Duration::from_millis(400));
        if submit {
            let new_tab = adopt_new_tab(port, session, &before);
            if new_tab {
                return Ok(json!({
                    "typed": true,
                    "submitted": true,
                    "new_tab": true,
                    "note": "提交后打开了新标签页，请调用 browser_snapshot 查看新页面。",
                }));
            }
            let _ = wait_document_ready(cdp, Duration::from_secs(12));
        }
        let info = read_page_info(cdp).unwrap_or(Value::Null);
        Ok(json!({
            "typed": true,
            "submitted": parsed.get("submitted").and_then(Value::as_bool).unwrap_or(false),
            "url": info.get("url").cloned().unwrap_or(Value::Null),
            "title": info.get("title").cloned().unwrap_or(Value::Null),
        }))
    })
}

/// 向上 / 向下滚动指定页数（1–5，默认 1）。
pub fn browser_scroll(
    app: &AppHandle,
    direction: &str,
    pages: Option<usize>,
) -> Result<Value, String> {
    let dir = match direction {
        "up" => -1,
        "down" => 1,
        _ => return Err("direction 只能是 up 或 down".to_string()),
    };
    let pages = pages.unwrap_or(1).clamp(1, 5);
    let js = SCROLL_JS
        .replace("__DIR__", &dir.to_string())
        .replace("__PAGES__", &pages.to_string());
    browser_with_page(app, |cdp, _session, _port| {
        let parsed = cdp.eval_json(&js)?;
        Ok(json!({
            "scroll_y": parsed.get("scroll_y").cloned().unwrap_or(Value::Null),
            "scroll_height": parsed.get("scroll_height").cloned().unwrap_or(Value::Null),
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_strips_scripts_styles_and_decodes_entities() {
        let html = r#"<html><head><title>杭州 &amp; 雪</title><style>.x{color:red}</style></head>
<body><!-- 注释 --><h1>今天下雪了</h1><script>alert("x")</script>
<p>气温 <b>-3℃</b> &nbsp; 西北风 &mdash; 晴转雪。</p><div>第二段&hellip;</div></body></html>"#;
        assert_eq!(extract_title(html), "杭州 & 雪");
        let text = html_to_text(html);
        assert!(text.contains("今天下雪了"), "{text}");
        assert!(text.contains("气温 -3℃ 西北风 — 晴转雪。"), "{text}");
        assert!(text.contains("第二段…"), "{text}");
        assert!(!text.contains("alert"), "{text}");
        assert!(!text.contains("color:red"), "{text}");
        assert!(!text.contains("注释"), "{text}");
    }

    #[test]
    fn decode_entities_handles_numeric_and_unknown_entities() {
        assert_eq!(
            decode_entities("&#x4e2d;&#25991; &amp; &unknown; &lt;"),
            "中文 & &unknown; <"
        );
        assert_eq!(decode_entities("a & b"), "a & b");
    }

    #[test]
    fn parse_bing_results_extracts_title_url_snippet() {
        let html = r#"<ol id="b_results">
<li class="b_algo" data-id iid=SERP.1><h2><a href="https://example.com/news/1" target="_blank">杭州<b>雪</b>况更新</a></h2><div class="b_caption"><p class="b_lineclamp">今天杭州出现降雪，<em>积雪</em>明显。</p></div></li>
<li class="b_algo"><h2><a href="https://www.bing.com/ck/a?u=a1aHR0cHM6Ly9leGFtcGxlLmNvbS9uZXdzLzI&ntb=1">第二条结果</a></h2><p>第二段的摘要 &amp; 更多。</p></li>
<li class="b_algo"><h2><a href="https://example.com/news/1">重复链接</a></h2><p>重复项应被去重。</p></li>
</ol>"#;
        let results = parse_bing_results(html, 5).unwrap();
        assert_eq!(results.len(), 2, "重复链接被去重：{results:?}");
        assert_eq!(results[0].title, "杭州雪况更新");
        assert_eq!(results[0].url, "https://example.com/news/1");
        assert_eq!(results[0].snippet, "今天杭州出现降雪，积雪明显。");
        assert_eq!(
            results[1].url, "https://example.com/news/2",
            "ck/a 跳转链接被解码"
        );
        assert_eq!(results[1].snippet, "第二段的摘要 & 更多。");
        // limit 生效
        assert_eq!(parse_bing_results(html, 1).unwrap().len(), 1);
    }

    #[test]
    fn public_address_guard_rejects_local_and_private_targets() {
        for blocked in [
            "http://127.0.0.1/",
            "http://localhost:80/",
            "http://192.168.1.10/",
            "http://10.0.0.5/",
            "https://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "https://example.com:8443/",
            "file:///C:/Windows/win.ini",
            "http://user:pass@example.com/",
        ] {
            let parsed = url::Url::parse(blocked).unwrap();
            assert!(validate_public_target(&parsed).is_err(), "应拒绝 {blocked}");
        }
        // 公网地址通过（不访问网络）
        let ok = url::Url::parse("https://93.184.216.34/").unwrap();
        assert_eq!(
            validate_public_target(&ok).unwrap().1,
            "93.184.216.34:443".parse::<SocketAddr>().unwrap()
        );
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
        assert!(!is_public_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("fd00::1".parse().unwrap()));
    }

    #[test]
    fn browser_url_requires_http_or_https() {
        assert_eq!(
            normalize_browser_url(" https://example.com/a ").unwrap(),
            "https://example.com/a"
        );
        assert!(normalize_browser_url("file:///C:/x").is_err());
        assert!(normalize_browser_url("javascript:alert(1)").is_err());
        assert!(normalize_browser_url("").is_err());
        assert_eq!(
            normalize_browser_url("http://127.0.0.1:8080/").unwrap(),
            "http://127.0.0.1:8080/"
        );
    }

    #[test]
    fn normalize_result_url_decodes_bing_redirect_and_keeps_https() {
        assert_eq!(
            normalize_result_url("https://example.com/a?b=1&amp;c=2").as_deref(),
            Some("https://example.com/a?b=1&c=2")
        );
        assert!(normalize_result_url("ftp://example.com/a").is_none());
        assert!(normalize_result_url("javascript:alert(1)").is_none());
    }

    #[test]
    fn netstat_listener_pid_finds_the_owner_of_a_loopback_port() {
        // 表头在中文系统上是本地化的，数据行不变；状态列只有 LISTENING 才算监听。
        let output = "\r\n活动连接\r\n\r\n  协议  本地地址          外部地址        状态           PID\r\n\
                      \r\n  TCP    127.0.0.1:52345        0.0.0.0:0              LISTENING       12345\r\n  \
                      TCP    127.0.0.1:52346        0.0.0.0:0              LISTENING       777\r\n  \
                      TCP    0.0.0.0:52345           0.0.0.0:0              LISTENING       999\r\n  \
                      TCP    127.0.0.1:52347        127.0.0.1:50000        ESTABLISHED     12345\r\n  \
                      TCP    [::1]:52348             [::]:0                 LISTENING       12345\r\n";
        assert_eq!(parse_listener_pid(output, 52345), Some(12345));
        assert_eq!(parse_listener_pid(output, 52346), Some(777));
        // 只有已建立的连接、只在 IPv6 或 0.0.0.0 上监听、或根本没出现：都不算。
        assert_eq!(parse_listener_pid(output, 52347), None);
        assert_eq!(parse_listener_pid(output, 52348), None);
        assert_eq!(parse_listener_pid(output, 1), None);
        assert_eq!(parse_listener_pid("", 52345), None);
    }

    #[test]
    fn tasklist_output_is_checked_for_browser_images_only() {
        assert!(is_browser_image(
            "\"msedge.exe\",\"1234\",\"Console\",\"1\",\"200,000 K\"\r\n"
        ));
        assert!(is_browser_image(
            "\"chrome.exe\",  \"99\", \"Console\", \"1\", \"10 K\"\r\n"
        ));
        assert!(!is_browser_image(
            "\"notepad.exe\",\"1234\",\"Console\",\"1\",\"10 K\"\r\n"
        ));
        // 没有对应进程时 tasklist 输出的是一句本地化提示，不含映像名。
        assert!(!is_browser_image("信息: 没有运行的任务匹配指定标准。"));
        assert!(!is_browser_image(""));
    }

    #[test]
    fn session_record_round_trips() {
        let record = BrowserSessionRecord {
            pid: 4242,
            port: 52345,
        };
        let json = serde_json::to_string(&record).unwrap();
        let back: BrowserSessionRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, record);
        assert!(serde_json::from_str::<BrowserSessionRecord>("not json").is_err());
    }

    #[test]
    fn sweep_without_a_record_does_nothing_and_drops_an_unreadable_record() {
        let dir = std::env::temp_dir().join(format!("chronote-test-sweep-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("agent")).unwrap();
        // 没有记录文件：什么都不做。
        sweep_orphan_dir(&dir);
        assert!(!session_file_path(&dir).exists());
        // 记录读不出来：删掉记录即可，不去关任何进程。
        std::fs::write(session_file_path(&dir), "garbage").unwrap();
        sweep_orphan_dir(&dir);
        assert!(!session_file_path(&dir).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
