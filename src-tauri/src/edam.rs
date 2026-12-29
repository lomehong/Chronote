//! 印象笔记（app.yinxiang.com）EDAM 接口的最小**只读**客户端（技术方案 §30）：开发者 Token、
//! Thrift over HTTPS（[`crate::thrift`]）、导入要用的五个调用。
//!
//! 约定：只读（不创建、不修改、不删除账号里的任何东西）；Token 只在内存里，不落盘、不进日志；
//! 从服务端拿到的文字进错误文案前先把 Token 换成 `***`。请求跟随系统代理（reqwest 默认），
//! 与 `web.rs` 的外联客户端一致，不加 `.no_proxy()`。

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::thrift::{MessageType, Reader, TType, ThriftError, ThriftResult, Writer};

/// 印象笔记的服务器；端点是 `https://{SERVICE_HOST}/shard/{分片}/notestore`。URL 只在这里出现。
pub const SERVICE_HOST: &str = "app.yinxiang.com";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
/// 传输层问题（连接 / 超时 / 5xx / 429）的重试次数上限
const MAX_ATTEMPTS: u32 = 6;
/// `findNotesMetadata` 每页上限（EDAM 的规定；实测 250 可用）
const NOTES_PER_PAGE: i32 = 250;
/// 两次请求之间的最小间隔，所有线程合计（见 [`RequestGate`]）。印象笔记的限流按「API Key + 用户」
/// **每小时一个窗口、整点重置**，具体次数不公布（2026-12-27 实测这个账号约 **490 次/小时**：
/// 全速跑与 1.5 秒一次都在四百多条后被要求等到下一个整点）。间隔只影响节奏，不影响配额；
/// 撞上了由编排层全体暂停到下一个整点再继续（技术方案 §30.2）。
pub const REQUEST_INTERVAL: Duration = Duration::from_millis(1500);
/// 每撞一次限流就把间隔放慢一些，最多放到这个值。
const MAX_REQUEST_INTERVAL: Duration = Duration::from_secs(3);
/// 服务端要求等多久就等多久；超过这个（配额按小时算，正常都在 60 分钟以内）才交给编排层中止。
pub const MAX_RATE_LIMIT_PAUSE: Duration = Duration::from_secs(70 * 60);

// ---------------------------------------------------------------------------------------------
// 开发者 Token
// ---------------------------------------------------------------------------------------------

/// 开发者 Token，形如 `S=s8:U=1d27:E=<十六进制毫秒>:C=…:P=…:A=en-devtoken:V=2:H=…`。
/// 手写 [`fmt::Debug`]：只打印分片与过期时间，不打印 Token 本身。
#[derive(Clone, PartialEq, Eq)]
pub struct DeveloperToken {
    raw: String,
    pub shard: String,
    /// 过期时刻（Unix 毫秒）；Token 里没写就是 `None`
    pub expires_at_ms: Option<i64>,
}

impl fmt::Debug for DeveloperToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeveloperToken")
            .field("shard", &self.shard)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

/// 解析 Token 并检查过期：字段不全或分片不是 `s` + 数字 → [`EdamError::TokenFormat`]；
/// `now_ms` 已经过 `E=` → [`EdamError::TokenExpired`]。两样都在发请求之前判断。
pub fn parse_token(input: &str, now_ms: i64) -> Result<DeveloperToken, EdamError> {
    let raw = input.trim();
    let mut shard: Option<String> = None;
    let mut expires_at_ms: Option<i64> = None;
    for part in raw.split(':') {
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            return Err(EdamError::TokenFormat);
        };
        match key {
            "S" => shard = Some(value.to_string()),
            "E" => expires_at_ms = i64::from_str_radix(value, 16).ok(),
            _ => {}
        }
    }
    let shard = shard.filter(|s| {
        s.len() >= 2 && s.starts_with('s') && s[1..].bytes().all(|b| b.is_ascii_digit())
    });
    let Some(shard) = shard else {
        return Err(EdamError::TokenFormat);
    };
    if raw.split(':').count() < 3 {
        return Err(EdamError::TokenFormat);
    }
    if expires_at_ms.is_some_and(|expires| expires <= now_ms) {
        return Err(EdamError::TokenExpired);
    }
    Ok(DeveloperToken {
        raw: raw.to_string(),
        shard,
        expires_at_ms,
    })
}

/// 把文案里出现的 Token 换成 `***`（服务端回传的文字可能带上它）。
pub fn scrub(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, "***")
    }
}

// ---------------------------------------------------------------------------------------------
// 错误
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdamError {
    /// Token 的字段不全，或服务端说它的格式不对
    TokenFormat,
    /// 服务端不认这个 Token
    TokenInvalid,
    /// Token 已过期（本地判断或服务端判断）
    TokenExpired,
    /// 服务端拒绝访问
    PermissionDenied,
    /// 要读的对象在账号里已经没有了（比如列完笔记本后它被删了）
    NotFound(String),
    /// 服务端限流，建议等多少秒（怎么等由 [`RequestGate`] 统一安排）
    RateLimited(u32),
    /// 等待期间别的线程出了错，这次导入已经中止
    Cancelled,
    /// 服务端的其它错误（系统异常、应用异常、HTTP 状态不对）
    Server(String),
    /// 连接 / 超时等传输问题
    Transport(String),
    /// 响应不是合法的 Thrift / EDAM 数据
    Protocol(String),
}

impl EdamError {
    /// 可以重试的只有传输层问题。
    fn is_retryable(&self) -> bool {
        matches!(self, EdamError::Transport(_))
    }

    /// 给用户看的中文说明。
    pub fn message(&self) -> String {
        match self {
            EdamError::TokenFormat => {
                "Token 格式不对：请在印象笔记的开发者 Token 页面重新生成，并完整复制。".to_string()
            }
            EdamError::TokenInvalid => {
                "这个 Token 无效：请在印象笔记的开发者 Token 页面重新生成。".to_string()
            }
            EdamError::TokenExpired => {
                "这个 Token 已过期：请在印象笔记的开发者 Token 页面重新生成。".to_string()
            }
            EdamError::PermissionDenied => "这个 Token 没有读取笔记的权限。".to_string(),
            EdamError::NotFound(detail) => detail.clone(),
            EdamError::RateLimited(secs) => {
                let minutes = secs.div_ceil(60);
                if minutes >= 2 {
                    format!("印象笔记限制了请求频率，请过 {minutes} 分钟左右再试。")
                } else {
                    format!("印象笔记限制了请求频率，请过 {secs} 秒再试。")
                }
            }
            EdamError::Cancelled => "导入已停止。".to_string(),
            EdamError::Server(detail) => format!("印象笔记返回错误：{detail}"),
            EdamError::Transport(detail) => {
                format!("连不上印象笔记（{detail}）。请检查网络或代理后重试。")
            }
            EdamError::Protocol(detail) => {
                format!("印象笔记的响应读不懂（{detail}），可能是接口变了。")
            }
        }
    }
}

impl fmt::Display for EdamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for EdamError {}

/// EDAM 的错误码（`EDAMErrorCode`）里这里用得到的几个。
const EDAM_BAD_DATA_FORMAT: i32 = 2;
const EDAM_PERMISSION_DENIED: i32 = 3;
const EDAM_LIMIT_REACHED: i32 = 6;
const EDAM_QUOTA_REACHED: i32 = 7;
const EDAM_INVALID_AUTH: i32 = 8;
const EDAM_AUTH_EXPIRED: i32 = 9;
const EDAM_RATE_LIMIT_REACHED: i32 = 19;

/// `EDAMUserException(errorCode, parameter)` → 错误。参数是 `authenticationToken` 的三种都是 Token 的问题。
fn user_exception(code: i32, parameter: &str) -> EdamError {
    match (code, parameter) {
        (EDAM_BAD_DATA_FORMAT, "authenticationToken") => EdamError::TokenFormat,
        (EDAM_INVALID_AUTH, "authenticationToken") => EdamError::TokenInvalid,
        (EDAM_AUTH_EXPIRED, "authenticationToken") => EdamError::TokenExpired,
        (EDAM_PERMISSION_DENIED, _) => EdamError::PermissionDenied,
        (code, parameter) => EdamError::Server(format!("请求被拒绝（{code}，{parameter}）")),
    }
}

/// `EDAMSystemException(errorCode, message, rateLimitDuration)` → 错误。
fn system_exception(code: i32, message: &str, rate_limit_secs: i32) -> EdamError {
    match code {
        EDAM_LIMIT_REACHED | EDAM_QUOTA_REACHED | EDAM_RATE_LIMIT_REACHED => {
            EdamError::RateLimited(u32::try_from(rate_limit_secs.max(1)).unwrap_or(u32::MAX))
        }
        _ => EdamError::Server(if message.is_empty() {
            format!("（{code}）")
        } else {
            format!("（{code}）{message}")
        }),
    }
}

/// 第 `attempt` 次失败后等多久：0.5 s 起每次翻倍，封顶 8 s。
fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(backoff_millis(attempt))
}

fn backoff_millis(attempt: u32) -> u64 {
    (500u64.saturating_mul(1u64 << attempt.min(5))).min(8_000)
}

/// 所有请求共用的闸门（技术方案 §30.1）：几个下载线程合计不超过「每 [`REQUEST_INTERVAL`] 一次」；
/// 服务端限流时全体暂停到它说的时刻，并把间隔放慢，下次不容易再撞；任何线程出错就置位取消，
/// 正在等待的线程立刻醒来退出。
#[derive(Debug)]
pub struct RequestGate {
    /// 下一次允许发请求的时刻（毫秒）
    next_slot_ms: AtomicI64,
    /// 当前的最小间隔（毫秒）
    interval_ms: AtomicI64,
    /// 限流暂停到什么时候（毫秒）；0 表示没在暂停
    pause_until_ms: AtomicI64,
    cancelled: AtomicBool,
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn sleep_ms(ms: i64) {
    thread::sleep(Duration::from_millis(u64::try_from(ms.max(1)).unwrap_or(1)));
}

/// 当前时刻（Unix 毫秒）。
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// 服务端要求等一会儿之后怎么办（见 [`RequestGate::pause_for_rate_limit`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// 由这次调用安排了全体暂停：要等这么久
    Arranged(Duration),
    /// 别的线程已经把暂停安排好了，跟着等就行
    AlreadyArranged,
    /// 要等得太久（超过 [`MAX_RATE_LIMIT_PAUSE`]），服务端要求的是多少秒
    TooLong(u32),
}

impl RequestGate {
    pub fn new() -> RequestGate {
        RequestGate::with_interval(REQUEST_INTERVAL)
    }

    fn with_interval(interval: Duration) -> RequestGate {
        RequestGate {
            next_slot_ms: AtomicI64::new(0),
            interval_ms: AtomicI64::new(millis(interval)),
            pause_until_ms: AtomicI64::new(0),
            cancelled: AtomicBool::new(false),
        }
    }

    /// 轮到下一次请求之前在这里等：先等限流暂停结束，再排队等到自己的空位。
    /// `now_ms` 每次循环取一次当前时刻（传 [`now_millis`]）。
    pub fn wait_turn(&self, now_ms: impl Fn() -> i64) -> Result<(), EdamError> {
        loop {
            if self.is_cancelled() {
                return Err(EdamError::Cancelled);
            }
            let now = now_ms();
            let pause_until = self.pause_until_ms.load(Ordering::Relaxed);
            if now < pause_until {
                sleep_ms((pause_until - now).clamp(50, 500));
                continue;
            }
            let interval = self.interval_ms.load(Ordering::Relaxed);
            let current = self.next_slot_ms.load(Ordering::Relaxed);
            let slot = current.max(now);
            if self
                .next_slot_ms
                .compare_exchange(
                    current,
                    slot + interval,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_err()
            {
                continue;
            }
            if slot > now {
                sleep_ms(slot - now);
                if self.is_cancelled() {
                    return Err(EdamError::Cancelled);
                }
            }
            return Ok(());
        }
    }

    /// 服务端要求等 `secs` 秒之后怎么办：等得了就全体暂停（第一个撞上的线程安排，同时撞上的跟着等），
    /// 等不了（超过 [`MAX_RATE_LIMIT_PAUSE`]）就交给编排层中止。
    pub fn pause_for_rate_limit(&self, secs: u32, now_ms: i64) -> Pause {
        let want = Duration::from_secs(u64::from(secs.max(1)));
        if want > MAX_RATE_LIMIT_PAUSE {
            return Pause::TooLong(secs);
        }
        // 多等几秒余量
        let until = now_ms + millis(want) + 5_000;
        let previous = self.pause_until_ms.load(Ordering::Relaxed);
        let extended = until > previous + 5_000
            && self
                .pause_until_ms
                .compare_exchange(previous, until, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok();
        if !extended {
            return Pause::AlreadyArranged;
        }
        let interval = self.interval_ms.load(Ordering::Relaxed);
        let slower = (interval * 3 / 2).min(millis(MAX_REQUEST_INTERVAL));
        let _ = self.interval_ms.compare_exchange(
            interval,
            slower,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        Pause::Arranged(Duration::from_millis(
            u64::try_from((until - now_ms).max(0)).unwrap_or(0),
        ))
    }

    /// 暂停还剩多少毫秒（0 表示没在暂停）。只有单测用。
    #[cfg(test)]
    pub fn pause_remaining_ms(&self, now_ms: i64) -> i64 {
        (self.pause_until_ms.load(Ordering::Relaxed) - now_ms).max(0)
    }

    /// 当前的最小请求间隔（日志用）。
    pub fn current_interval(&self) -> Duration {
        Duration::from_millis(
            u64::try_from(self.interval_ms.load(Ordering::Relaxed).max(0)).unwrap_or(0),
        )
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Default for RequestGate {
    fn default() -> Self {
        RequestGate::new()
    }
}

fn transport_reason(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "连接或读取超时".to_string()
    } else if err.is_connect() {
        "连不上服务器".to_string()
    } else {
        err.to_string()
    }
}

fn protocol_error(err: ThriftError) -> EdamError {
    EdamError::Protocol(err.to_string())
}

// ---------------------------------------------------------------------------------------------
// 响应里的数据
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamNotebook {
    pub guid: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamTag {
    pub guid: String,
    pub name: String,
}

/// `findNotesMetadata` 给的一条笔记的元数据（没有正文）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamNoteMeta {
    pub guid: String,
    pub title: String,
    pub created_ms: Option<i64>,
    pub updated_ms: Option<i64>,
    /// 非空表示已移进回收站
    pub deleted_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamResource {
    pub mime: String,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamAttributes {
    pub author: Option<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
}

/// `getNote` 给的一条完整笔记（正文是 ENML；资源只取类型与文件名，不要数据）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdamNote {
    pub guid: String,
    pub title: String,
    pub content: String,
    pub created_ms: Option<i64>,
    pub updated_ms: Option<i64>,
    pub deleted_ms: Option<i64>,
    pub notebook_guid: String,
    pub tag_guids: Vec<String>,
    pub resources: Vec<EdamResource>,
    pub attributes: EdamAttributes,
}

/// 读一个「字符串列表」字段（tagGuids 之类）；元素类型不对就当空。
fn read_string_list(r: &mut Reader<'_>) -> ThriftResult<Vec<String>> {
    let head = r.list()?;
    if head.elem != TType::String {
        for _ in 0..head.len {
            r.skip(head.elem)?;
        }
        return Ok(Vec::new());
    }
    (0..head.len).map(|_| r.string()).collect()
}

/// 读一个「结构体列表」：每个元素交给 `decode`。
fn read_struct_list<T>(
    r: &mut Reader<'_>,
    mut decode: impl FnMut(&mut Reader<'_>) -> ThriftResult<T>,
) -> ThriftResult<Vec<T>> {
    let head = r.list()?;
    if head.elem != TType::Struct {
        for _ in 0..head.len {
            r.skip(head.elem)?;
        }
        return Ok(Vec::new());
    }
    (0..head.len).map(|_| decode(r)).collect()
}

fn decode_notebook(r: &mut Reader<'_>) -> ThriftResult<EdamNotebook> {
    let mut out = EdamNotebook::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::String) => out.guid = r.string()?,
            (2, TType::String) => out.name = r.string()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

fn decode_tag(r: &mut Reader<'_>) -> ThriftResult<EdamTag> {
    let mut out = EdamTag::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::String) => out.guid = r.string()?,
            (2, TType::String) => out.name = r.string()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

/// `NoteCollectionCounts`：字段 1 是「笔记本 GUID → 条数」。回收站里的不算（请求时 `withTrash = false`）。
fn decode_note_counts(r: &mut Reader<'_>) -> ThriftResult<HashMap<String, u32>> {
    let mut out = HashMap::new();
    r.struct_fields(|r, f| {
        if f.id != 1 || f.ty != TType::Map {
            return Ok(false);
        }
        let (key, value, len) = r.map()?;
        if key != TType::String || value != TType::I32 {
            for _ in 0..len {
                r.skip(key)?;
                r.skip(value)?;
            }
            return Ok(true);
        }
        for _ in 0..len {
            let guid = r.string()?;
            let count = r.i32()?;
            out.insert(guid, u32::try_from(count.max(0)).unwrap_or(0));
        }
        Ok(true)
    })?;
    Ok(out)
}

fn decode_note_meta(r: &mut Reader<'_>) -> ThriftResult<EdamNoteMeta> {
    let mut out = EdamNoteMeta::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::String) => out.guid = r.string()?,
            (2, TType::String) => out.title = r.string()?,
            (6, TType::I64) => out.created_ms = Some(r.i64()?),
            (7, TType::I64) => out.updated_ms = Some(r.i64()?),
            (8, TType::I64) => out.deleted_ms = Some(r.i64()?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

/// `NotesMetadataList`：字段 2 是总数，字段 3 是本页的笔记。
fn decode_note_meta_page(r: &mut Reader<'_>) -> ThriftResult<(Vec<EdamNoteMeta>, i32)> {
    let mut notes = Vec::new();
    let mut total = 0;
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (2, TType::I32) => total = r.i32()?,
            (3, TType::List) => notes = read_struct_list(r, decode_note_meta)?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok((notes, total))
}

fn decode_resource(r: &mut Reader<'_>) -> ThriftResult<EdamResource> {
    let mut out = EdamResource::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (4, TType::String) => out.mime = r.string()?,
            // ResourceAttributes { 10: fileName }
            (11, TType::Struct) => {
                r.struct_fields(|r, a| {
                    if a.id == 10 && a.ty == TType::String {
                        out.file_name = Some(r.string()?);
                        return Ok(true);
                    }
                    Ok(false)
                })?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

fn decode_attributes(r: &mut Reader<'_>) -> ThriftResult<EdamAttributes> {
    let mut out = EdamAttributes::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (13, TType::String) => out.author = Some(r.string()?),
            (14, TType::String) => out.source = Some(r.string()?),
            (15, TType::String) => out.source_url = Some(r.string()?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

fn decode_note(r: &mut Reader<'_>) -> ThriftResult<EdamNote> {
    let mut out = EdamNote::default();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::String) => out.guid = r.string()?,
            (2, TType::String) => out.title = r.string()?,
            (3, TType::String) => out.content = r.string()?,
            (6, TType::I64) => out.created_ms = Some(r.i64()?),
            (7, TType::I64) => out.updated_ms = Some(r.i64()?),
            (8, TType::I64) => out.deleted_ms = Some(r.i64()?),
            (11, TType::String) => out.notebook_guid = r.string()?,
            (12, TType::List) => out.tag_guids = read_string_list(r)?,
            (13, TType::List) => out.resources = read_struct_list(r, decode_resource)?,
            (14, TType::Struct) => out.attributes = decode_attributes(r)?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// 一来一回的线格式（不碰网络；单测直接喂字节）
// ---------------------------------------------------------------------------------------------

/// 写请求体：严格模式消息头 + 参数结构体。`write_args` 写完参数后这里补结构体结束。
fn encode_request(
    method: &str,
    token: &str,
    seqid: i32,
    write_args: impl FnOnce(&mut Writer),
) -> Vec<u8> {
    let mut w = Writer::new();
    w.message(method, MessageType::Call, seqid);
    w.field(1, TType::String);
    w.string(token);
    write_args(&mut w);
    w.stop();
    w.into_bytes()
}

/// 写一个空过滤条件：`NoteFilter { notebookGuid? }`（字段 4）。
fn write_note_filter(w: &mut Writer, notebook_guid: Option<&str>) {
    w.field(2, TType::Struct);
    if let Some(guid) = notebook_guid {
        w.field(4, TType::String);
        w.string(guid);
    }
    w.stop();
}

/// 解析响应体：消息头 → 结果结构体（0 成功；1 / 2 / 3 是三种异常）。成功字段交给 `read_success`。
fn parse_result<T>(
    body: &[u8],
    expected_method: &str,
    token: &str,
    read_success: impl Fn(&mut Reader<'_>) -> ThriftResult<T>,
) -> Result<T, EdamError> {
    let mut r = Reader::new(body);
    let head = r.message().map_err(protocol_error)?;
    if head.name != expected_method {
        return Err(EdamError::Protocol(format!(
            "方法名不对（{}）",
            scrub(&head.name, token)
        )));
    }
    if head.kind == MessageType::Exception {
        let mut message = String::new();
        // TApplicationException { 1: message, 2: type }
        r.struct_fields(|r, f| {
            if f.id == 1 && f.ty == TType::String {
                message = r.string()?;
                return Ok(true);
            }
            Ok(false)
        })
        .map_err(protocol_error)?;
        return Err(EdamError::Server(scrub(&message, token)));
    }
    let mut success: Option<T> = None;
    let mut failure: Option<EdamError> = None;
    r.struct_fields(|r, f| match f.id {
        0 => {
            success = Some(read_success(r)?);
            Ok(true)
        }
        1 if f.ty == TType::Struct => {
            failure = Some(read_user_exception(r)?);
            Ok(true)
        }
        2 if f.ty == TType::Struct => {
            failure = Some(read_system_exception(r)?);
            Ok(true)
        }
        3 if f.ty == TType::Struct => {
            r.struct_fields(|_, _| Ok(false))?;
            failure = Some(EdamError::Server("找不到请求的对象".to_string()));
            Ok(true)
        }
        _ => Ok(false),
    })
    .map_err(protocol_error)?;
    match (failure, success) {
        (Some(err), _) => Err(match err {
            EdamError::Server(text) => EdamError::Server(scrub(&text, token)),
            other => other,
        }),
        (None, Some(value)) => Ok(value),
        (None, None) => Err(EdamError::Protocol("结果里没有数据".to_string())),
    }
}

fn read_user_exception(r: &mut Reader<'_>) -> ThriftResult<EdamError> {
    let mut code = 0;
    let mut parameter = String::new();
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::I32) => code = r.i32()?,
            (2, TType::String) => parameter = r.string()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(user_exception(code, &parameter))
}

fn read_system_exception(r: &mut Reader<'_>) -> ThriftResult<EdamError> {
    let mut code = 0;
    let mut message = String::new();
    let mut rate_limit_secs = 0;
    r.struct_fields(|r, f| {
        match (f.id, f.ty) {
            (1, TType::I32) => code = r.i32()?,
            (2, TType::String) => message = r.string()?,
            (3, TType::I32) => rate_limit_secs = r.i32()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(system_exception(code, &message, rate_limit_secs))
}

// ---------------------------------------------------------------------------------------------
// 客户端
// ---------------------------------------------------------------------------------------------

/// 只读客户端：持有阻塞的 HTTP 客户端与 Token，在阻塞线程里调用（命令层放进 `spawn_blocking`）。
pub struct EdamClient {
    http: reqwest::blocking::Client,
    url: String,
    token: String,
    seq: AtomicI32,
    /// 请求闸门（限速 + 限流时一起暂停）；连接时的一两次调用可以不设
    gate: Option<Arc<RequestGate>>,
}

impl fmt::Debug for EdamClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EdamClient")
            .field("url", &self.url)
            .finish()
    }
}

impl EdamClient {
    pub fn new(token: &DeveloperToken) -> Result<EdamClient, EdamError> {
        Self::build(token, None)
    }

    /// 带闸门的客户端：并发下载时所有线程共用同一个 [`RequestGate`]。
    pub fn with_gate(
        token: &DeveloperToken,
        gate: Arc<RequestGate>,
    ) -> Result<EdamClient, EdamError> {
        Self::build(token, Some(gate))
    }

    fn build(
        token: &DeveloperToken,
        gate: Option<Arc<RequestGate>>,
    ) -> Result<EdamClient, EdamError> {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent(format!(
                "Chronote/{} (developer-token import)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|e| EdamError::Transport(format!("无法初始化网络客户端：{e}")))?;
        Ok(EdamClient {
            http,
            url: format!("https://{SERVICE_HOST}/shard/{}/notestore", token.shard),
            token: token.raw.clone(),
            seq: AtomicI32::new(1),
            gate,
        })
    }

    /// 发一次请求：先过闸门；传输层问题按 [`backoff`] 重试；限流与其它错误直接返回——
    /// 限流怎么等由编排层经 [`RequestGate`] 统一安排（全体线程一起暂停）。
    fn call<T>(
        &self,
        method: &str,
        write_args: impl Fn(&mut Writer),
        read_success: impl Fn(&mut Reader<'_>) -> ThriftResult<T>,
    ) -> Result<T, EdamError> {
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            if let Some(gate) = &self.gate {
                gate.wait_turn(now_millis)?;
            }
            match self.attempt(method, &write_args, &read_success) {
                Ok(value) => return Ok(value),
                Err(err) if err.is_retryable() && attempt < MAX_ATTEMPTS => {
                    thread::sleep(backoff(attempt));
                }
                Err(err) => return Err(err),
            }
        }
    }

    fn attempt<T>(
        &self,
        method: &str,
        write_args: &dyn Fn(&mut Writer),
        read_success: &dyn Fn(&mut Reader<'_>) -> ThriftResult<T>,
    ) -> Result<T, EdamError> {
        let seqid = self.seq.fetch_add(1, Ordering::Relaxed);
        let body = encode_request(method, &self.token, seqid, write_args);
        let response = self
            .http
            .post(&self.url)
            .header("accept", "application/x-thrift")
            .header("content-type", "application/x-thrift")
            .header("x-feature-version", "3")
            .body(body)
            .send()
            .map_err(|e| EdamError::Transport(transport_reason(&e)))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .map_err(|e| EdamError::Transport(transport_reason(&e)))?;
        if !status.is_success() {
            let detail = format!("HTTP {status}");
            return Err(if status.as_u16() == 429 || status.is_server_error() {
                EdamError::Transport(detail)
            } else {
                EdamError::Server(detail)
            });
        }
        parse_result(&bytes, method, &self.token, read_success)
    }

    /// 自己的笔记本（`listNotebooks`）：GUID 与名字。
    pub fn notebooks(&self) -> Result<Vec<EdamNotebook>, EdamError> {
        self.call(
            "listNotebooks",
            |_| {},
            |r| read_struct_list(r, decode_notebook),
        )
    }

    /// 全部标签（`listTags`）：GUID 与名字。
    pub fn tags(&self) -> Result<Vec<EdamTag>, EdamError> {
        self.call("listTags", |_| {}, |r| read_struct_list(r, decode_tag))
    }

    /// 各笔记本的笔记条数（`findNoteCounts`，不含回收站）：笔记本 GUID → 条数。
    pub fn note_counts(&self) -> Result<HashMap<String, u32>, EdamError> {
        self.call(
            "findNoteCounts",
            |w| {
                write_note_filter(w, None);
                w.field(3, TType::Bool);
                w.bool(false);
            },
            decode_note_counts,
        )
    }

    /// 一个笔记本里全部笔记的元数据（`findNotesMetadata` 分页；不含回收站）。
    pub fn note_metas(&self, notebook_guid: &str) -> Result<Vec<EdamNoteMeta>, EdamError> {
        let mut out = Vec::new();
        let mut offset: i32 = 0;
        loop {
            let page_offset = offset;
            let (notes, total) = self.call(
                "findNotesMetadata",
                |w| {
                    write_note_filter(w, Some(notebook_guid));
                    w.field(3, TType::I32);
                    w.i32(page_offset);
                    w.field(4, TType::I32);
                    w.i32(NOTES_PER_PAGE);
                    // NotesMetadataResultSpec：标题、创建 / 更新时间（字段 2、6、7）
                    w.field(5, TType::Struct);
                    for id in [2, 6, 7] {
                        w.field(id, TType::Bool);
                        w.bool(true);
                    }
                    w.stop();
                },
                decode_note_meta_page,
            )?;
            out.extend(notes);
            let fetched = i32::try_from(out.len()).unwrap_or(i32::MAX);
            // 拿够总数、或这一页什么都没给（没有进展）就停
            if fetched >= total || fetched == offset {
                break;
            }
            offset = fetched;
        }
        Ok(out)
    }

    /// 一条笔记的正文（`getNote`，只要正文与资源的类型 / 文件名，不要资源数据）。
    pub fn note(&self, guid: &str) -> Result<EdamNote, EdamError> {
        let note = self.call(
            "getNote",
            |w| {
                w.field(2, TType::String);
                w.string(guid);
                // 3 withContent、4 withResourcesData、5 withResourcesRecognition、6 withResourcesAlternateData
                for (id, with) in [(3, true), (4, false), (5, false), (6, false)] {
                    w.field(id, TType::Bool);
                    w.bool(with);
                }
            },
            decode_note,
        )?;
        if note.guid.is_empty() {
            return Err(EdamError::Protocol("笔记没有 GUID".to_string()));
        }
        Ok(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "S=s12:U=1d27:E=1a2dbd2cdc8:C=1a2b7c648b8:P=1cd:A=en-devtoken:V=2:H=22943282f95b1e4bf1f076e0a8eea8b4";
    const LIVE_MS: i64 = 0x1a2b7c648b8;

    fn live_token() -> DeveloperToken {
        parse_token(TOKEN, LIVE_MS).expect("token")
    }

    /// 一段响应体：严格模式的消息头 + 调用方写的结果结构体。
    fn reply(method: &str, write_result: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut w = Writer::new();
        w.message(method, MessageType::Reply, 1);
        write_result(&mut w);
        w.into_bytes()
    }

    #[test]
    fn parse_token_reads_the_shard_and_expiry() {
        let token = live_token();
        assert_eq!(token.shard, "s12");
        assert_eq!(token.expires_at_ms, Some(0x1a2dbd2cdc8));
        // Debug 不带 Token 本身
        let debug = format!("{token:?}");
        assert!(!debug.contains(TOKEN), "{debug}");
        assert!(debug.contains("s12"));
        // 前后空白与缺 E（永不过期的旧 Token）都接受
        assert_eq!(
            parse_token("  S=s1:U=1:C=2:P=3:A=x:V=2:H=ab  ", LIVE_MS)
                .unwrap()
                .shard,
            "s1"
        );
    }

    #[test]
    fn parse_token_rejects_rubbish_and_expired_tokens() {
        assert_eq!(parse_token("", 0), Err(EdamError::TokenFormat));
        assert_eq!(parse_token("abc", 0), Err(EdamError::TokenFormat));
        assert_eq!(
            parse_token("U=1:E=2", 0),
            Err(EdamError::TokenFormat),
            "缺分片"
        );
        assert_eq!(
            parse_token("S=x1:U=1:E=2:C=3", 0),
            Err(EdamError::TokenFormat),
            "分片不是 s + 数字"
        );
        assert_eq!(
            parse_token("S=s1U=1:E=2", 0),
            Err(EdamError::TokenFormat),
            "缺字段分隔"
        );
        assert_eq!(
            parse_token(TOKEN, 0x1a2dbd2cdc8),
            Err(EdamError::TokenExpired)
        );
        assert_eq!(parse_token(TOKEN, 0x1a2dbd2cdc7), Ok(live_token()));
    }

    #[test]
    fn errors_say_what_happened_in_chinese_without_the_token() {
        assert!(EdamError::TokenFormat.message().contains("格式不对"));
        assert!(EdamError::TokenExpired.message().contains("已过期"));
        assert!(EdamError::RateLimited(30).message().contains("30 秒"));
        assert!(EdamError::Transport("连不上服务器".into())
            .message()
            .contains("检查网络"));
        assert!(EdamError::Transport("x".into()).is_retryable());
        assert!(!EdamError::TokenInvalid.is_retryable());
        assert!(
            !EdamError::RateLimited(1).is_retryable(),
            "限流走单独的等待逻辑"
        );
        assert_eq!(scrub(&format!("bad {TOKEN} here"), TOKEN), "bad *** here");
    }

    #[test]
    fn edam_exceptions_map_to_token_or_server_errors() {
        assert_eq!(
            user_exception(EDAM_BAD_DATA_FORMAT, "authenticationToken"),
            EdamError::TokenFormat
        );
        assert_eq!(
            user_exception(EDAM_INVALID_AUTH, "authenticationToken"),
            EdamError::TokenInvalid
        );
        assert_eq!(
            user_exception(EDAM_AUTH_EXPIRED, "authenticationToken"),
            EdamError::TokenExpired
        );
        assert_eq!(
            user_exception(EDAM_PERMISSION_DENIED, "notebookGuid"),
            EdamError::PermissionDenied
        );
        assert_eq!(
            user_exception(EDAM_BAD_DATA_FORMAT, "words"),
            EdamError::Server("请求被拒绝（2，words）".into())
        );
        assert_eq!(
            system_exception(EDAM_LIMIT_REACHED, "", 12),
            EdamError::RateLimited(12)
        );
        assert_eq!(
            system_exception(EDAM_QUOTA_REACHED, "", 0),
            EdamError::RateLimited(1),
            "没给时长按 1 秒"
        );
        assert_eq!(
            system_exception(1, "boom", 0),
            EdamError::Server("（1）boom".into())
        );
    }

    #[test]
    fn backoff_doubles_and_caps() {
        assert_eq!(backoff_millis(1), 1_000);
        assert_eq!(backoff_millis(2), 2_000);
        assert_eq!(backoff_millis(3), 4_000);
        assert_eq!(backoff_millis(4), 8_000);
        assert_eq!(backoff_millis(9), 8_000);
    }

    #[test]
    fn request_is_a_strict_call_with_the_token_as_the_first_argument() {
        let body = encode_request("listNotebooks", "tok", 7, |_| {});
        let mut r = Reader::new(&body);
        let head = r.message().expect("head");
        assert_eq!(head.name, "listNotebooks");
        assert_eq!(head.kind, MessageType::Call);
        assert_eq!(head.seqid, 7);
        let first = r.field().expect("field");
        assert_eq!((first.id, first.ty), (1, TType::String));
        assert_eq!(r.string().unwrap(), "tok");
        assert_eq!(r.field().unwrap().ty, TType::Stop);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn parse_result_reads_success_exceptions_and_bad_bodies() {
        let notebooks = reply("listNotebooks", |w| {
            w.field(0, TType::List);
            w.list(TType::Struct, 2);
            for (guid, name) in [("g1", "工作"), ("g2", "生活")] {
                w.field(1, TType::String);
                w.string(guid);
                // 不认识的字段 5（i32）应当被跳过
                w.field(5, TType::I32);
                w.i32(9);
                w.field(2, TType::String);
                w.string(name);
                w.stop();
            }
            w.stop();
        });
        let out = parse_result(&notebooks, "listNotebooks", TOKEN, |r| {
            read_struct_list(r, decode_notebook)
        })
        .expect("notebooks");
        assert_eq!(
            out,
            vec![
                EdamNotebook {
                    guid: "g1".into(),
                    name: "工作".into()
                },
                EdamNotebook {
                    guid: "g2".into(),
                    name: "生活".into()
                },
            ]
        );

        let user = reply("getNote", |w| {
            w.field(1, TType::Struct);
            w.field(1, TType::I32);
            w.i32(EDAM_INVALID_AUTH);
            w.field(2, TType::String);
            w.string("authenticationToken");
            w.stop();
            w.stop();
        });
        assert_eq!(
            parse_result(&user, "getNote", TOKEN, decode_note),
            Err(EdamError::TokenInvalid)
        );

        let system = reply("getNote", |w| {
            w.field(2, TType::Struct);
            w.field(1, TType::I32);
            w.i32(EDAM_LIMIT_REACHED);
            w.field(3, TType::I32);
            w.i32(20);
            w.stop();
            w.stop();
        });
        assert_eq!(
            parse_result(&system, "getNote", TOKEN, decode_note),
            Err(EdamError::RateLimited(20))
        );

        // 服务端文案里带上了 Token：脱敏
        let leaky = reply("getNote", |w| {
            w.field(2, TType::Struct);
            w.field(1, TType::I32);
            w.i32(1);
            w.field(2, TType::String);
            w.string(&format!("bad token {TOKEN}"));
            w.stop();
            w.stop();
        });
        let err = parse_result(&leaky, "getNote", TOKEN, decode_note).unwrap_err();
        assert!(!err.message().contains(TOKEN), "{}", err.message());

        // 应用异常（TApplicationException）
        let app = {
            let mut w = Writer::new();
            w.message("getNote", MessageType::Exception, 1);
            w.field(1, TType::String);
            w.string("Internal error");
            w.field(2, TType::I32);
            w.i32(6);
            w.stop();
            w.into_bytes()
        };
        assert_eq!(
            parse_result(&app, "getNote", TOKEN, decode_note),
            Err(EdamError::Server("Internal error".into()))
        );

        // 方法名不对 / 没有数据 / 响应体是 HTML
        let other = reply("listTags", |w| w.stop());
        assert!(matches!(
            parse_result(&other, "getNote", TOKEN, decode_note),
            Err(EdamError::Protocol(_))
        ));
        let empty = reply("getNote", |w| w.stop());
        assert!(matches!(
            parse_result(&empty, "getNote", TOKEN, decode_note),
            Err(EdamError::Protocol(_))
        ));
        assert!(matches!(
            parse_result(b"<html>503</html>", "getNote", TOKEN, decode_note),
            Err(EdamError::Protocol(_))
        ));
    }

    #[test]
    fn decode_note_counts_and_a_full_note() {
        let full = reply("findNoteCounts", |w| {
            w.field(0, TType::Struct);
            w.field(1, TType::Map);
            w.map(TType::String, TType::I32, 2);
            w.string("g1");
            w.i32(12);
            w.string("g2");
            w.i32(-3);
            w.field(3, TType::I32);
            w.i32(7);
            w.stop();
            w.stop();
        });
        let counts = parse_result(&full, "findNoteCounts", TOKEN, decode_note_counts).unwrap();
        assert_eq!(
            counts,
            HashMap::from([("g1".to_string(), 12), ("g2".to_string(), 0)])
        );

        let page = reply("findNotesMetadata", |w| {
            w.field(0, TType::Struct);
            w.field(2, TType::I32);
            w.i32(300);
            w.field(3, TType::List);
            w.list(TType::Struct, 1);
            w.field(1, TType::String);
            w.string("n1");
            w.field(2, TType::String);
            w.string("标题");
            w.field(6, TType::I64);
            w.i64(1_600_000_000_000);
            w.field(12, TType::List);
            w.list(TType::String, 1);
            w.string("t1");
            w.stop();
            w.stop();
            w.stop();
        });
        let (notes, total) =
            parse_result(&page, "findNotesMetadata", TOKEN, decode_note_meta_page).unwrap();
        assert_eq!(total, 300);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].created_ms, Some(1_600_000_000_000));

        let note = reply("getNote", |w| {
            w.field(0, TType::Struct);
            w.field(1, TType::String);
            w.string("n1");
            w.field(2, TType::String);
            w.string("标题");
            w.field(3, TType::String);
            w.string("<en-note><div>正文</div></en-note>");
            w.field(6, TType::I64);
            w.i64(1_600_000_000_000);
            w.field(9, TType::Bool);
            w.bool(true);
            w.field(11, TType::String);
            w.string("g1");
            w.field(12, TType::List);
            w.list(TType::String, 2);
            w.string("t1");
            w.string("t2");
            w.field(13, TType::List);
            w.list(TType::Struct, 1);
            w.field(3, TType::Struct);
            w.field(2, TType::I32);
            w.i32(4096);
            w.stop();
            w.field(4, TType::String);
            w.string("image/png");
            w.field(11, TType::Struct);
            w.field(1, TType::String);
            w.string("https://example.com/i.png");
            w.field(10, TType::String);
            w.string("图.png");
            w.stop();
            w.stop();
            w.field(14, TType::Struct);
            w.field(15, TType::String);
            w.string("https://example.com/post");
            w.field(13, TType::String);
            w.string("me");
            w.stop();
            w.stop();
            w.stop();
        });
        let note = parse_result(&note, "getNote", TOKEN, decode_note).unwrap();
        assert_eq!(note.guid, "n1");
        assert_eq!(note.title, "标题");
        assert_eq!(note.created_ms, Some(1_600_000_000_000));
        assert_eq!(note.notebook_guid, "g1");
        assert_eq!(note.tag_guids, ["t1", "t2"]);
        assert_eq!(
            note.resources,
            vec![EdamResource {
                mime: "image/png".into(),
                file_name: Some("图.png".into())
            }]
        );
        assert_eq!(
            note.attributes.source_url.as_deref(),
            Some("https://example.com/post")
        );
        assert_eq!(note.attributes.author.as_deref(), Some("me"));
    }

    #[test]
    fn request_gate_pauses_everyone_and_slows_down_after_a_rate_limit() {
        let gate = RequestGate::new();
        assert_eq!(gate.current_interval(), REQUEST_INTERVAL);
        assert_eq!(gate.pause_remaining_ms(1_000_000), 0);
        assert!(
            EdamError::RateLimited(723).message().contains("13 分钟"),
            "超过一分钟按分钟说"
        );
        // 太长的等待（超过 70 分钟的封顶）不安排，交给编排层中止；也没放慢
        assert_eq!(
            gate.pause_for_rate_limit(4500, 1_000_000),
            Pause::TooLong(4500)
        );
        assert_eq!(gate.pause_remaining_ms(1_000_000), 0);
        assert_eq!(gate.current_interval(), REQUEST_INTERVAL);

        // 第一个撞上限流的线程安排暂停（多 5 秒余量）并把间隔放慢
        assert_eq!(
            gate.pause_for_rate_limit(120, 1_000_000),
            Pause::Arranged(Duration::from_secs(125))
        );
        assert_eq!(gate.pause_remaining_ms(1_000_000), 125_000);
        assert_eq!(gate.pause_remaining_ms(1_100_000), 25_000);
        assert_eq!(gate.pause_remaining_ms(1_200_000), 0);
        assert_eq!(gate.current_interval(), Duration::from_millis(2_250));
        // 同时撞上的其它线程不重复安排
        assert_eq!(
            gate.pause_for_rate_limit(120, 1_000_001),
            Pause::AlreadyArranged
        );
        // 更长的要求会延长暂停；按小时整点的正常等待（实测 46 分钟）都肯等
        assert_eq!(
            gate.pause_for_rate_limit(600, 1_000_002),
            Pause::Arranged(Duration::from_secs(605))
        );
        assert_eq!(
            gate.pause_for_rate_limit(2760, 1_000_003),
            Pause::Arranged(Duration::from_secs(2765))
        );
        // 超过 70 分钟封顶的（离谱值）不安排
        assert_eq!(
            gate.pause_for_rate_limit(u32::MAX, 1_000_004),
            Pause::TooLong(u32::MAX)
        );

        // 间隔的封顶是 3 秒
        let gate = RequestGate::new();
        let mut now = 0;
        for _ in 0..10 {
            assert!(matches!(
                gate.pause_for_rate_limit(10, now),
                Pause::Arranged(_)
            ));
            now += 20_000;
        }
        assert_eq!(gate.current_interval(), MAX_REQUEST_INTERVAL);
    }

    #[test]
    fn request_gate_spaces_requests_in_time() {
        let gate = RequestGate::with_interval(Duration::from_millis(30));
        let started = std::time::Instant::now();
        for _ in 0..5 {
            gate.wait_turn(now_millis).expect("turn");
        }
        // 第一个立刻走，后面四个各等一个间隔（下界留 10ms 余量：
        // now_millis 是毫秒分辨率，等满 4×30ms 可能测得 119.8ms，2026-12-29 实际发生过）
        assert!(
            started.elapsed() >= Duration::from_millis(110),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn request_gate_waiters_wake_up_when_cancelled_during_a_pause() {
        let gate = Arc::new(RequestGate::new());
        gate.pause_for_rate_limit(60, now_millis());
        let other = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || other.wait_turn(now_millis));
        std::thread::sleep(Duration::from_millis(150));
        assert!(!waiter.is_finished(), "暂停期间一直在等");
        gate.cancel();
        // 等待中的线程最多睡 500 ms 一段，置位取消后在下一段醒来
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !waiter.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(waiter.is_finished(), "置位取消后很快醒来");
        assert_eq!(waiter.join().unwrap(), Err(EdamError::Cancelled));
        assert_eq!(gate.wait_turn(now_millis), Err(EdamError::Cancelled));
    }
}
