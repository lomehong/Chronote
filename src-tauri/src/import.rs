//! 从印象笔记 / Evernote 导入笔记（技术方案 §29、§30）：命令层——校验输入、解析与组装在
//! `chronote-markdown`，写库与去重在 `chronote-storage`，这里只做编排、结果汇总与通知主窗口。
//!
//! 两条入口共用同一条管线（ENML → Markdown、页脚、上限、去重、单事务写入）：
//! - **文件**：`.enex`（印象笔记导出的 `.notes` 同构，认的是内容不是扩展名）。印象笔记 2022 年起
//!   导出的 `.notes` 把正文加密了（`content encoding="base64:aes"`，密钥不公开），整个文件按文件级
//!   错误拒绝。
//! - **账号**：印象笔记的开发者 Token，经 EDAM 接口只读拉取（[`crate::edam`]，§30）。Token 只在
//!   内存里：从命令参数进来，不落盘、不写日志；日志只记条数与结果。
//!
//! 错误策略：文件级问题（路径不存在、不是导出文件、XML 坏掉、正文加密 / 不认的编码、正文根本不是
//! 标记）整次失败、不写任何东西。账号导入按批落库（[`COMMIT_BATCH`] 条一批）：被限流 / 断网中止时
//! 已写入的都保留，报告里说明还剩多少——再导一次只补没导过的。
//! 单条笔记的正文不是合法 XML 时退成纯文字导入并计数。图片与附件不导入（产品范围外），正文里
//! 留一行占位文字；笔记本 / 标签 / 原文链接记在正文末尾；时间保留来源里的原值。

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::DateTime;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use chronote_core::clock::{Clock, SystemClock};
use chronote_core::limits;
use chronote_markdown::{
    build_import_note, compose_import_note, count_media, enex_stamp, escape_plain_text, parse_enex,
    EnexError, EnexNote, EnexResource, ImportLimits,
};
use chronote_storage::{ImportPreview, NoteImport};

use crate::commands::{run_snapshot_write_outcome, write_on_blocking_thread};
use crate::edam::{
    now_millis, parse_token, DeveloperToken, EdamClient, EdamError, EdamNote, EdamNoteMeta, Pause,
    RequestGate,
};
use crate::error::IpcError;
use crate::state::AppState;
use crate::web::html_to_text;

/// 一个导出文件的摘要（一个 `.enex` 通常对应印象笔记里的一个笔记本；账号导入里就是一个笔记本）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EnexFileSummary {
    /// 用户选的路径；账号导入里是笔记本名
    pub file: String,
    /// 笔记本名：文件名去掉扩展名；账号导入里是印象笔记里的笔记本名
    pub notebook: String,
    /// 里面的笔记条数（既没标题也没正文的空条目不计）
    pub notes: u32,
}

/// 一次导入（或试运行）的结果。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EnexImportReport {
    pub files: Vec<EnexFileSummary>,
    /// 所有文件里的笔记总条数
    pub total: u32,
    /// 这次会导入 / 已经导入的条数
    pub new_notes: u32,
    /// 之前导入过（标题 + 创建时间相同）、这次跳过的条数
    pub duplicates: u32,
    /// 正文里没能导入的图片与附件总数
    pub attachments_skipped: u32,
    /// 标题或正文超长、被截断的条数
    pub truncated: u32,
    /// 正文不是合法 XML、退成纯文字导入的条数
    pub plain_text_fallback: u32,
    /// 账号导入没跑完时的说明（只有账号导入会设）：已导入的都保留着，再导一次会接着导
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<ImportInterrupted>,
}

/// 账号导入中途中止（限流、断网……）但已经分批写入了一部分。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImportInterrupted {
    /// 中止的原因（可直接显示）
    pub reason: String,
    /// 还有多少条没导
    pub remaining: u32,
}

/// 账号里的一个笔记本（只列出有笔记的）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EvernoteNotebook {
    pub guid: String,
    pub name: String,
    pub notes: u32,
}

/// 用开发者 Token 连上印象笔记后拿到的笔记本清单。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EvernoteCatalog {
    /// 按条数从多到少
    pub notebooks: Vec<EvernoteNotebook>,
    /// 全部笔记本的笔记总数
    pub total: u32,
}

/// 账号导入的进度，经 [`EVERNOTE_PROGRESS_EVENT`] 发给设置窗口。`phase`：
/// `reading`（读笔记本与笔记列表，没有进度可报）/ `downloading`（逐条取正文，`done / total`）/
/// `waiting`（印象笔记限流，暂停 `wait_secs` 秒后继续，期间每几秒报一次剩余）/ `saving`（写库）。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct EvernoteProgress {
    pub phase: &'static str,
    pub done: u32,
    pub total: u32,
    /// 只在 `waiting` 时有意义：还要等多少秒
    pub wait_secs: u32,
}

pub const EVERNOTE_PROGRESS_EVENT: &str = "evernote-import-progress";
/// 同时取正文的线程数；请求速率由 `edam::RequestGate` 另外限制，第二个线程只是为了一个在重试时另一个不停
const DOWNLOAD_WORKERS: usize = 2;
/// 攒够这么多条就写一批（分批落库：中途中止时已导入的都保留）
const COMMIT_BATCH: usize = 200;
/// 进度事件的发送间隔
const PROGRESS_EMIT_INTERVAL_MS: i64 = 150;
/// 一次导入里最多容忍几次限流暂停（配额约 490 条/小时，2562 条要经历约 5 次暂停，留足余量）
const MAX_RATE_LIMIT_PAUSES: u32 = 12;

fn validation(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "validation",
        message: message.into(),
        field: None,
        rule: None,
    }
}

fn edam_ipc(error: EdamError) -> IpcError {
    IpcError {
        code: "evernote",
        message: error.message(),
        field: None,
        rule: None,
    }
}

fn product_limits() -> ImportLimits {
    ImportLimits {
        title_max: limits::NOTE_TITLE_MAX,
        body_max: limits::NOTE_BODY_MAX,
    }
}

/// 校验对话框选出的路径：去空白、去重，每一个都得是存在的文件。
fn validate_paths(raw: &[String]) -> Result<Vec<PathBuf>, IpcError> {
    let mut out: Vec<PathBuf> = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_file() {
            return Err(validation(format!("找不到文件：{trimmed}")));
        }
        if !out.contains(&path) {
            out.push(path);
        }
    }
    if out.is_empty() {
        return Err(validation("请选择要导入的 .enex 或 .notes 文件"));
    }
    Ok(out)
}

/// 校验勾选的笔记本 GUID：去空白、去重，至少一个。
fn validate_notebooks(raw: &[String]) -> Result<Vec<String>, IpcError> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !out.iter().any(|guid| guid == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        return Err(validation("请选择要导入的笔记本"));
    }
    Ok(out)
}

/// 笔记本名 = 文件名去掉扩展名；拿不到就用整个文件名。
fn notebook_of(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .or_else(|| path.file_name().and_then(|name| name.to_str()))
        .unwrap_or_default()
        .to_string()
}

/// 文件级问题的用户可读说明。
fn file_error(path: &Path, error: &EnexError) -> IpcError {
    let name = path.display();
    match error {
        EnexError::Encrypted => validation(format!(
            "{name} 是印象笔记加密导出的文件：笔记正文是密文，只有印象笔记自己能读，时简导入不了。"
        )),
        EnexError::UnsupportedEncoding(encoding) => validation(format!(
            "{name} 里的笔记正文用了时简读不了的编码（{encoding}）。"
        )),
        EnexError::NotEnex(_) => validation(format!("{name} 不是印象笔记 / Evernote 导出的文件。")),
        EnexError::Malformed(why) => validation(format!("{name} 读取失败，文件可能没导完：{why}")),
    }
}

/// 解析并组装所选文件；不碰数据库。文件级问题返回错误。
fn read_files(paths: &[PathBuf], fallback_now: &str) -> Result<PreparedImport, IpcError> {
    let mut prepared = PreparedImport::default();
    for path in paths {
        let file = File::open(path)
            .map_err(|e| validation(format!("打不开文件 {}：{e}", path.display())))?;
        let notebook = notebook_of(path);
        let export = parse_enex(BufReader::new(file)).map_err(|error| file_error(path, &error))?;
        let mut notes = 0;
        for note in &export.notes {
            // 非空却连一个标签都没有的正文不是 ENML（比如换了种编码的密文）：退成纯文字只会把
            // 乱码导进来，宁可整个文件拒绝
            if !note.content_enml.trim().is_empty() && !note.content_enml.contains('<') {
                return Err(validation(format!(
                    "{} 里有笔记的正文不是印象笔记的正文格式，时简读不了。",
                    path.display()
                )));
            }
            if note.title.trim().is_empty() && note.content_enml.trim().is_empty() {
                continue;
            }
            notes += 1;
            prepare_note(note, &notebook, fallback_now, &mut prepared);
        }
        prepared.files.push(EnexFileSummary {
            file: path.display().to_string(),
            notebook,
            notes,
        });
    }
    Ok(prepared)
}

/// 一条导出笔记 → 一条待写入的笔记，并累计统计（附件、截断、纯文字兜底）。两条入口共用。
fn prepare_note(
    note: &EnexNote,
    notebook: &str,
    fallback_now: &str,
    prepared: &mut PreparedImport,
) {
    let imported = match build_import_note(note, notebook, product_limits()) {
        Ok(imported) => imported,
        Err(_) => {
            // 正文不是合法 XML：退成纯文字，别让一条坏笔记拖累整个笔记本
            prepared.plain_text_fallback += 1;
            let markdown = escape_plain_text(&html_to_text(&note.content_enml));
            compose_import_note(
                note,
                notebook,
                &markdown,
                count_media(&note.content_enml),
                product_limits(),
            )
        }
    };
    prepared.attachments_skipped += u32::try_from(imported.attachments).unwrap_or(u32::MAX);
    if imported.truncated_title || imported.truncated_body {
        prepared.truncated += 1;
    }
    let created_at = imported
        .created_at
        .unwrap_or_else(|| fallback_now.to_string());
    // 更新早于创建（个别客户端的时间不准）：按创建时间算
    let updated_at = imported
        .updated_at
        .filter(|updated| updated.as_str() >= created_at.as_str())
        .unwrap_or_else(|| created_at.clone());
    prepared.items.push(NoteImport {
        title: imported.title,
        body: imported.body,
        notebook: imported.notebook,
        tags: imported.tags,
        created_at,
        updated_at,
    });
}

#[derive(Debug, Clone, Default)]
struct PreparedImport {
    files: Vec<EnexFileSummary>,
    items: Vec<NoteImport>,
    attachments_skipped: u32,
    truncated: u32,
    plain_text_fallback: u32,
}

impl PreparedImport {
    /// 并入另一个线程 / 另一批的结果（账号导入的并发下载各攒各的）。
    fn merge(&mut self, other: PreparedImport) {
        self.files.extend(other.files);
        self.items.extend(other.items);
        self.attachments_skipped = self
            .attachments_skipped
            .saturating_add(other.attachments_skipped);
        self.truncated = self.truncated.saturating_add(other.truncated);
        self.plain_text_fallback = self
            .plain_text_fallback
            .saturating_add(other.plain_text_fallback);
    }

    /// `total` 是「看到的条数」：文件导入里就是条目数；账号导入里还要加上没下载的重复条目。
    fn report_with_total(
        &self,
        total: usize,
        new_notes: usize,
        duplicates: usize,
    ) -> EnexImportReport {
        let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        EnexImportReport {
            files: self.files.clone(),
            total: count(total),
            new_notes: count(new_notes),
            duplicates: count(duplicates),
            attachments_skipped: self.attachments_skipped,
            truncated: self.truncated,
            plain_text_fallback: self.plain_text_fallback,
            interrupted: None,
        }
    }

    fn report(&self, new_notes: usize, duplicates: usize) -> EnexImportReport {
        self.report_with_total(self.items.len(), new_notes, duplicates)
    }
}

/// 试运行：只数重复，不写库。
fn preview_with(app: &AppHandle, items: &[NoteImport]) -> Result<ImportPreview, IpcError> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    let preview = db.preview_import(items).map_err(IpcError::from)?;
    Ok(preview)
}

/// 导入印象笔记 / Evernote 导出的文件（`.enex`，或印象笔记导出的 `.notes`）。`dry_run` 只解析并数出
/// 会导入多少条、多少条之前导入过，不写库；正式导入整批在一个事务里完成，提交后重建快照并通知主窗口。
#[tauri::command]
pub async fn notes_import_enex(
    app: AppHandle,
    paths: Vec<String>,
    dry_run: bool,
) -> Result<EnexImportReport, IpcError> {
    let paths = validate_paths(&paths)?;
    // 解析文件是阻塞 IO，放到阻塞线程池；试运行与正式导入用的是同一份解析结果
    let now = SystemClock.stamp();
    let prepared = tauri::async_runtime::spawn_blocking(move || read_files(&paths, &now))
        .await
        .map_err(|e| IpcError::storage(format!("后台导入任务失败：{e}")))??;
    if dry_run {
        let handle = app.clone();
        let items = prepared.items.clone();
        let (new, duplicates) = tauri::async_runtime::spawn_blocking(move || {
            let preview = preview_with(&handle, &items)?;
            Ok::<_, IpcError>((preview.new, preview.duplicates))
        })
        .await
        .map_err(|e| IpcError::storage(format!("后台导入任务失败：{e}")))??;
        return Ok(prepared.report(new, duplicates));
    }
    let items = prepared.items.clone();
    let (imported, _) = run_snapshot_write_outcome(app.clone(), move |db, _| {
        let outcome = db.import_notes(&items)?;
        let dirty = !outcome.ids.is_empty();
        Ok((outcome, dirty))
    })
    .await?;
    if !imported.ids.is_empty() {
        // 导入来自设置窗口：主窗口靠这个事件重新读快照
        crate::tools::emit_workspace_changed(&app);
    }
    Ok(prepared.report(imported.ids.len(), imported.skipped_duplicates))
}

// ---------------------------------------------------------------------------------------------
// 账号导入（技术方案 §30）
// ---------------------------------------------------------------------------------------------

/// EDAM 的毫秒时间戳 → 导出文件那种 `YYYYMMDDTHHMMSSZ`，交给现有的组装逻辑换算成时简的写法。
fn edam_stamp(ms: Option<i64>) -> Option<String> {
    let dt = DateTime::from_timestamp_millis(ms?)?;
    Some(dt.format("%Y%m%dT%H%M%SZ").to_string())
}

/// 与 [`prepare_note`] 同一条规则的时间兜底：来源里没有或解析不出来就用导入那一刻。
fn stamp_or(ms: Option<i64>, fallback: &str) -> String {
    edam_stamp(ms)
        .as_deref()
        .and_then(enex_stamp)
        .unwrap_or_else(|| fallback.to_string())
}

/// EDAM 给的一条笔记 → 管线用的 `EnexNote`。标签按 GUID 换成名字（换不成的丢掉）。
fn to_enex_note(note: &EdamNote, tag_names: &HashMap<String, String>) -> EnexNote {
    EnexNote {
        title: note.title.clone(),
        content_enml: note.content.clone(),
        created_raw: edam_stamp(note.created_ms),
        updated_raw: edam_stamp(note.updated_ms),
        tags: note
            .tag_guids
            .iter()
            .filter_map(|guid| tag_names.get(guid).cloned())
            .collect(),
        author: note.attributes.author.clone(),
        source_url: note.attributes.source_url.clone(),
        resources: note
            .resources
            .iter()
            .map(|res| EnexResource {
                mime: res.mime.clone(),
                file_name: res.file_name.clone(),
            })
            .collect(),
    }
}

/// 用 Token 连接印象笔记：笔记本清单 + 各自的条数（一次 `findNoteCounts`）。空笔记本不列。
#[tauri::command]
pub async fn evernote_notebooks(token: String) -> Result<EvernoteCatalog, IpcError> {
    let token = parse_token(&token, now_millis()).map_err(edam_ipc)?;
    let catalog = tauri::async_runtime::spawn_blocking(move || {
        let client = EdamClient::new(&token).map_err(edam_ipc)?;
        let notebooks = client.notebooks().map_err(edam_ipc)?;
        let counts = client.note_counts().map_err(edam_ipc)?;
        let mut notebooks: Vec<EvernoteNotebook> = notebooks
            .into_iter()
            .filter_map(|nb| {
                let notes = counts.get(&nb.guid).copied().unwrap_or(0);
                (notes > 0).then_some(EvernoteNotebook {
                    guid: nb.guid,
                    name: nb.name,
                    notes,
                })
            })
            .collect();
        notebooks.sort_by(|a, b| b.notes.cmp(&a.notes).then_with(|| a.name.cmp(&b.name)));
        let total = notebooks.iter().map(|nb| nb.notes).sum();
        Ok::<_, IpcError>(EvernoteCatalog { notebooks, total })
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台任务失败：{e}")))??;
    crate::logging::info(&format!(
        "印象笔记账号连接：{} 个有笔记的笔记本，共 {} 条",
        catalog.notebooks.len(),
        catalog.total
    ));
    Ok(catalog)
}

/// 所选笔记本的笔记列表（只有元数据）与标签名。
#[derive(Debug, Default)]
struct AccountListing {
    notebooks: Vec<ListedNotebook>,
    tag_names: HashMap<String, String>,
}

#[derive(Debug, Default)]
struct ListedNotebook {
    name: String,
    notes: Vec<EdamNoteMeta>,
}

/// 一个笔记本里没进回收站的笔记。
fn live_notes(nb: &ListedNotebook) -> impl Iterator<Item = &EdamNoteMeta> {
    nb.notes.iter().filter(|meta| meta.deleted_ms.is_none())
}

fn read_listing(token: &DeveloperToken, selected: &[String]) -> Result<AccountListing, EdamError> {
    let client = EdamClient::new(token)?;
    let names: HashMap<String, String> = client
        .notebooks()?
        .into_iter()
        .map(|nb| (nb.guid, nb.name))
        .collect();
    let tag_names = client
        .tags()?
        .into_iter()
        .map(|tag| (tag.guid, tag.name))
        .collect();
    let mut notebooks = Vec::new();
    for guid in selected {
        let Some(name) = names.get(guid) else {
            return Err(EdamError::NotFound(
                "所选的笔记本在印象笔记里已经不存在，请重新连接后再选".to_string(),
            ));
        };
        notebooks.push(ListedNotebook {
            name: name.clone(),
            notes: client.note_metas(guid)?,
        });
    }
    Ok(AccountListing {
        notebooks,
        tag_names,
    })
}

/// 一条要取正文的笔记。
#[derive(Debug, Clone)]
struct DownloadJob {
    notebook: String,
    guid: String,
}

/// 进度：几个下载线程共用一个计数器，节流后发给设置窗口。
struct ProgressSink {
    app: AppHandle,
    done: AtomicU32,
    total: u32,
    last_emit_ms: AtomicI64,
}

impl ProgressSink {
    fn emit(app: &AppHandle, phase: &'static str, done: u32, total: u32) {
        let _ = app.emit_to(
            "settings",
            EVERNOTE_PROGRESS_EVENT,
            EvernoteProgress {
                phase,
                done,
                total,
                wait_secs: 0,
            },
        );
    }

    /// 用当前的 `done / total` 报一次；限流暂停时带上还要等多久。
    fn announce(&self, phase: &'static str, wait_secs: u32) {
        let _ = self.app.emit_to(
            "settings",
            EVERNOTE_PROGRESS_EVENT,
            EvernoteProgress {
                phase,
                done: self.done.load(Ordering::Relaxed),
                total: self.total,
                wait_secs,
            },
        );
    }

    fn tick(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        let now = now_millis();
        let last = self.last_emit_ms.load(Ordering::Relaxed);
        if done >= self.total || now - last >= PROGRESS_EMIT_INTERVAL_MS {
            self.last_emit_ms.store(now, Ordering::Relaxed);
            Self::emit(&self.app, "downloading", done, self.total);
        }
    }
}

/// 限流暂停期间盯着进度：每 5 秒报一次还要等多久；暂停结束（或别的线程出了错）就回到下载进度。
fn wait_out_pause(sink: &ProgressSink, gate: &RequestGate, wait: Duration) {
    crate::logging::warn(&format!(
        "印象笔记限流：暂停 {} 秒后继续（已下载 {} / {}），请求间隔放慢到 {} 毫秒",
        wait.as_secs(),
        sink.done.load(Ordering::Relaxed),
        sink.total,
        gate.current_interval().as_millis()
    ));
    let end = now_millis() + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
    loop {
        let left = end - now_millis();
        if left <= 0 || gate.is_cancelled() {
            break;
        }
        sink.announce(
            "waiting",
            u32::try_from((left + 999) / 1_000).unwrap_or(u32::MAX),
        );
        std::thread::sleep(Duration::from_millis(
            u64::try_from(left.min(5_000)).unwrap_or(5_000),
        ));
    }
    sink.announce("downloading", 0);
}

/// 下载成果的收集器：各线程把转好的笔记连同统计放进来，写入线程按批取出写库。
/// 临界区很短；锁就算坏了，里面的东西照样能取出来（不因一次 panic 丢掉已下载的笔记）。
#[derive(Debug, Default)]
struct Collector {
    collected: std::sync::Mutex<PreparedImport>,
}

impl Collector {
    fn push(&self, part: PreparedImport) {
        self.lock().merge(part);
    }

    /// 取走一批：攒够 `min` 条、或 `force`（下载线程都结束了）才给；不够返回 `None`。
    fn take(&self, min: usize, force: bool) -> Option<PreparedImport> {
        let mut collected = self.lock();
        if collected.items.is_empty() || (!force && collected.items.len() < min) {
            return None;
        }
        Some(std::mem::take(&mut *collected))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, PreparedImport> {
        match self.collected.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// 下载线程结束时（不管怎么结束）把「还在跑的线程数」减一。
struct RunningGuard(Arc<AtomicUsize>);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// 一个下载线程：各建各的客户端（共用一个 [`RequestGate`]），逐条取正文并转换，转好的放进收集器。
/// 撞上限流时，第一个撞上的安排全体暂停并盯着进度，其它的跟着等；要等得太久（离下一个整点还早）
/// 或暂停太多次就报错，由编排层体面中止；闸门置位取消（别的线程出了错）就停。
fn download_worker(
    token: DeveloperToken,
    gate: Arc<RequestGate>,
    tag_names: Arc<HashMap<String, String>>,
    jobs: Vec<DownloadJob>,
    fallback_now: String,
    sink: Arc<ProgressSink>,
    collector: Arc<Collector>,
) -> Result<(), EdamError> {
    let client = EdamClient::with_gate(&token, Arc::clone(&gate))?;
    let mut pauses = 0u32;
    for job in jobs {
        if gate.is_cancelled() {
            return Ok(());
        }
        let note = loop {
            match client.note(&job.guid) {
                Ok(note) => break note,
                Err(EdamError::RateLimited(secs)) => {
                    match gate.pause_for_rate_limit(secs, now_millis()) {
                        Pause::Arranged(wait) => {
                            pauses += 1;
                            if pauses > MAX_RATE_LIMIT_PAUSES {
                                return Err(EdamError::RateLimited(secs));
                            }
                            wait_out_pause(&sink, &gate, wait);
                        }
                        // 别的线程已经把暂停安排好了，下一次请求前闸门会等
                        Pause::AlreadyArranged => {}
                        Pause::TooLong(_) => return Err(EdamError::RateLimited(secs)),
                    }
                }
                Err(EdamError::Cancelled) => return Ok(()),
                Err(err) => return Err(err),
            }
        };
        let mut part = PreparedImport::default();
        prepare_note(
            &to_enex_note(&note, &tag_names),
            &job.notebook,
            &fallback_now,
            &mut part,
        );
        collector.push(part);
        sink.tick();
    }
    Ok(())
}

/// 写入线程：每秒看一次收集器，攒够 [`COMMIT_BATCH`] 条就写一批（一个事务 + 重建快照 + 通知主窗口）；
/// 下载线程都结束后把剩下的写完。返回（新导入条数、跳过的重复条数、已写入条目的统计）。
/// 分批落库是为了中途中止（限流、断网）时已导入的都保留着——再导一次只补剩下的。
fn commit_in_batches(
    app: &AppHandle,
    collector: &Collector,
    running: &AtomicUsize,
) -> Result<(usize, usize, PreparedImport), IpcError> {
    let mut imported = 0usize;
    let mut skipped_duplicates = 0usize;
    let mut written = PreparedImport::default();
    loop {
        let idle = running.load(Ordering::Relaxed) == 0;
        if let Some(batch) = collector.take(COMMIT_BATCH, idle) {
            let PreparedImport {
                items,
                attachments_skipped,
                truncated,
                plain_text_fallback,
                ..
            } = batch;
            let count = items.len();
            let (outcome, _) = write_on_blocking_thread(app, move |db, _| {
                let outcome = db.import_notes(&items)?;
                let dirty = !outcome.ids.is_empty();
                Ok((outcome, dirty))
            })?;
            crate::logging::info(&format!(
                "印象笔记账号导入：写入 {count} 条，其中新导入 {} 条",
                outcome.ids.len()
            ));
            if !outcome.ids.is_empty() {
                crate::tools::emit_workspace_changed(app);
            }
            imported += outcome.ids.len();
            skipped_duplicates += outcome.skipped_duplicates;
            written.attachments_skipped = written
                .attachments_skipped
                .saturating_add(attachments_skipped);
            written.truncated = written.truncated.saturating_add(truncated);
            written.plain_text_fallback = written
                .plain_text_fallback
                .saturating_add(plain_text_fallback);
            continue;
        }
        if idle {
            return Ok((imported, skipped_duplicates, written));
        }
        std::thread::sleep(Duration::from_millis(1_000));
    }
}

/// 把活儿分成连续的几段，最多 `workers` 段。
fn split_jobs(jobs: Vec<DownloadJob>, workers: usize) -> Vec<Vec<DownloadJob>> {
    if jobs.is_empty() {
        return Vec::new();
    }
    let per = jobs.len().div_ceil(workers).max(1);
    jobs.chunks(per).map(<[DownloadJob]>::to_vec).collect()
}

/// 从印象笔记账号导入所选笔记本里的笔记（回收站里的不导）。Token 只读、不保存。
///
/// 1. 读所选笔记本的笔记列表（只有元数据）与标签名；
/// 2. 按「标题 + 创建时间」算出哪些没导入过——**只给这些下载正文**；
/// 3. 几个线程并发取正文并转换（请求速率与限流暂停在 `edam::RequestGate` 里），进度经
///    [`EVERNOTE_PROGRESS_EVENT`] 报给设置窗口；写入线程攒够一批就落库并通知主窗口；
/// 4. 下载线程都结束后把剩下的写完。限流要等超过 15 分钟、或别的错误：体面中止——已写入的保留，
///    报告里带 `interrupted`（还剩多少条，再导一次接着导）；一条都没写入时才算失败。
#[tauri::command]
pub async fn notes_import_evernote(
    app: AppHandle,
    token: String,
    notebooks: Vec<String>,
) -> Result<EnexImportReport, IpcError> {
    let selected = validate_notebooks(&notebooks)?;
    let token = parse_token(&token, now_millis()).map_err(edam_ipc)?;
    let fallback_now = SystemClock.stamp();

    // 1) 笔记本与笔记列表
    ProgressSink::emit(&app, "reading", 0, 0);
    let listing = {
        let token = token.clone();
        let selected = selected.clone();
        tauri::async_runtime::spawn_blocking(move || read_listing(&token, &selected))
            .await
            .map_err(|e| IpcError::storage(format!("后台任务失败：{e}")))?
            .map_err(edam_ipc)?
    };
    let files: Vec<EnexFileSummary> = listing
        .notebooks
        .iter()
        .map(|nb| EnexFileSummary {
            file: nb.name.clone(),
            notebook: nb.name.clone(),
            notes: u32::try_from(live_notes(nb).count()).unwrap_or(u32::MAX),
        })
        .collect();

    // 2) 哪些没导入过（回收站里的直接不算）
    let mut stubs: Vec<NoteImport> = Vec::new();
    let mut jobs: Vec<DownloadJob> = Vec::new();
    for nb in &listing.notebooks {
        for meta in live_notes(nb) {
            stubs.push(NoteImport {
                title: meta.title.clone(),
                body: String::new(),
                notebook: nb.name.clone(),
                tags: Vec::new(),
                created_at: stamp_or(meta.created_ms, &fallback_now),
                updated_at: stamp_or(meta.updated_ms.or(meta.created_ms), &fallback_now),
            });
            jobs.push(DownloadJob {
                notebook: nb.name.clone(),
                guid: meta.guid.clone(),
            });
        }
    }
    let new_flags = {
        let app = app.clone();
        let stubs = stubs.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let state = app.state::<AppState>();
            let db = state
                .db
                .lock()
                .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
            db.import_new_flags(&stubs).map_err(IpcError::from)
        })
        .await
        .map_err(|e| IpcError::storage(format!("后台任务失败：{e}")))?
    }?;
    let total = jobs.len();
    let to_download: Vec<DownloadJob> = jobs
        .into_iter()
        .zip(&new_flags)
        .filter_map(|(job, is_new)| is_new.then_some(job))
        .collect();
    let duplicates_before = total - to_download.len();
    crate::logging::info(&format!(
        "印象笔记账号导入：{} 个笔记本，共 {total} 条，其中 {} 条要下载正文",
        listing.notebooks.len(),
        to_download.len()
    ));

    // 3) 并发取正文（请求速率与限流暂停都在闸门里）；写入线程按批落库，中途中止时已写入的都保留
    let to_download_count = to_download.len();
    let sink = Arc::new(ProgressSink {
        app: app.clone(),
        done: AtomicU32::new(0),
        total: u32::try_from(to_download_count).unwrap_or(u32::MAX),
        last_emit_ms: AtomicI64::new(0),
    });
    ProgressSink::emit(&app, "downloading", 0, sink.total);
    let gate = Arc::new(RequestGate::new());
    let tag_names = Arc::new(listing.tag_names);
    let collector = Arc::new(Collector::default());
    let chunks = split_jobs(to_download, DOWNLOAD_WORKERS);
    let running = Arc::new(AtomicUsize::new(chunks.len()));
    let writer = {
        let app = app.clone();
        let collector = Arc::clone(&collector);
        let running = Arc::clone(&running);
        tauri::async_runtime::spawn_blocking(move || commit_in_batches(&app, &collector, &running))
    };
    let mut handles = Vec::new();
    for chunk in chunks {
        let token = token.clone();
        let gate = Arc::clone(&gate);
        let tag_names = Arc::clone(&tag_names);
        let fallback_now = fallback_now.clone();
        let sink = Arc::clone(&sink);
        let collector = Arc::clone(&collector);
        let running = Arc::clone(&running);
        handles.push(tauri::async_runtime::spawn_blocking(move || {
            let _guard = RunningGuard(running);
            download_worker(token, gate, tag_names, chunk, fallback_now, sink, collector)
        }));
    }
    let mut first_error: Option<EdamError> = None;
    for handle in handles {
        match handle
            .await
            .map_err(|e| IpcError::storage(format!("后台任务失败：{e}")))?
        {
            Ok(()) => {}
            Err(err) => {
                if first_error.is_none() {
                    // 让其它线程（包括正在等限流暂停的）立刻停
                    gate.cancel();
                    first_error = Some(err);
                }
            }
        }
    }

    // 4) 把剩下的写完
    ProgressSink::emit(&app, "saving", 0, 0);
    let (imported, skipped_duplicates, mut written) = writer
        .await
        .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    let duplicates = duplicates_before + skipped_duplicates;
    written.files = files;
    let Some(err) = first_error else {
        crate::logging::info(&format!(
            "印象笔记账号导入完成：新导入 {imported} 条，跳过 {duplicates} 条"
        ));
        return Ok(written.report_with_total(total, imported, duplicates));
    };
    crate::logging::warn(&format!(
        "印象笔记账号导入中止：已导入 {imported} 条；{}",
        err.message()
    ));
    if imported == 0 {
        // 什么都还没写：按失败处理
        return Err(edam_ipc(err));
    }
    // 已经写入的都保留；报告里说明还剩多少——等恢复后再导一次会接着导（去重只放没导过的进来）
    let mut report = written.report_with_total(total, imported, duplicates);
    report.interrupted = Some(ImportInterrupted {
        reason: err.message(),
        remaining: u32::try_from(to_download_count.saturating_sub(imported + skipped_duplicates))
            .unwrap_or(u32::MAX),
    });
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edam::EdamResource;

    fn fixtures(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/enex")
            .join(name)
    }

    fn item(title: &str) -> NoteImport {
        NoteImport {
            title: title.to_string(),
            body: String::new(),
            notebook: String::new(),
            tags: Vec::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn validate_paths_rejects_empty_and_missing_input() {
        assert!(validate_paths(&[]).is_err());
        assert!(validate_paths(&["  ".to_string()]).is_err());
        let err = validate_paths(&[fixtures("不存在.enex").display().to_string()]).unwrap_err();
        assert_eq!(err.code, "validation");
        assert!(err.message.contains("找不到文件"));
        let paths = validate_paths(&[
            fixtures("工作.enex").display().to_string(),
            format!(" {} ", fixtures("工作.enex").display()),
            fixtures("空笔记本.enex").display().to_string(),
        ])
        .unwrap();
        assert_eq!(paths.len(), 2, "同一个文件选两次只算一次");
    }

    #[test]
    fn validate_notebooks_trims_and_dedupes() {
        let err = validate_notebooks(&[]).unwrap_err();
        assert_eq!(err.code, "validation");
        assert!(err.message.contains("请选择"));
        let out =
            validate_notebooks(&[" a ".to_string(), "a".to_string(), "".to_string()]).unwrap();
        assert_eq!(out, ["a"]);
    }

    #[test]
    fn read_files_builds_notes_with_their_original_stamps() {
        let prepared = read_files(&[fixtures("工作.enex")], "2026-12-27T00:00:00.000Z").unwrap();
        assert_eq!(prepared.files.len(), 1);
        assert_eq!(prepared.files[0].notebook, "工作");
        assert_eq!(prepared.files[0].notes, 3);
        assert_eq!(prepared.items.len(), 3);
        let first = &prepared.items[0];
        assert_eq!(first.title, "周会记录：发布安排");
        assert_eq!(first.created_at, "2018-03-05T09:30:00.000Z");
        assert_eq!(first.updated_at, "2020-09-12T08:00:00.000Z");
        // 笔记本 / 标签进结构字段，正文不再有页脚行（技术方案 §31）
        assert_eq!(first.notebook, "工作");
        assert_eq!(first.tags, ["工作", "会议"]);
        assert!(!first.body.contains("来自印象笔记"));
        assert_eq!(prepared.attachments_skipped, 2);
        assert_eq!(prepared.truncated, 0);
        assert_eq!(prepared.plain_text_fallback, 0);
        let report = prepared.report(2, 1);
        assert_eq!(
            (report.total, report.new_notes, report.duplicates),
            (3, 2, 1)
        );
    }

    #[test]
    fn read_files_reports_file_level_problems_without_reading_anything_else() {
        let err = read_files(&[fixtures("不是导出.enex")], "").unwrap_err();
        assert_eq!(err.code, "validation");
        assert!(err.message.contains("不是印象笔记"), "{}", err.message);
        assert!(
            !err.message.contains("选择 .enex"),
            "印象笔记已经导不出 .enex，别再指这条路：{}",
            err.message
        );
        let err = read_files(&[fixtures("坏文件.enex")], "").unwrap_err();
        assert!(err.message.contains("读取失败"), "{}", err.message);
        // 印象笔记的加密导出（.notes）：整个文件拒绝，不把密文当正文
        let err = read_files(&[fixtures("加密导出.notes")], "").unwrap_err();
        assert_eq!(err.code, "validation");
        assert!(
            err.message.contains("加密导出的文件") && err.message.contains("时简导入不了"),
            "{}",
            err.message
        );
        // 空笔记本：没有笔记也不算错
        let prepared = read_files(&[fixtures("空笔记本.enex")], "").unwrap();
        assert_eq!(prepared.files[0].notebook, "空笔记本");
        assert!(prepared.items.is_empty());
    }

    /// 在临时目录里写一个导出文件，返回 (目录, 路径)；调用方负责删目录。
    fn temp_enex(tag: &str, name: &str, body: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "chronote-import-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        (dir, path)
    }

    #[test]
    fn a_note_with_broken_markup_falls_back_to_plain_text() {
        let (dir, path) = temp_enex(
            "broken",
            "坏正文.enex",
            concat!(
                r#"<en-export><note><title>坏正文</title><content><![CDATA[<?xml version="1.0"?><en-note><div>甲 &#xZZ; <b>乙</b></div><div><en-media type="image/png" hash="1"/></div></en-note>]]></content>"#,
                r#"<created>20200101T000000Z</created><updated>20200102T000000Z</updated></note></en-export>"#
            ),
        );
        let prepared = read_files(std::slice::from_ref(&path), "").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(prepared.plain_text_fallback, 1);
        assert_eq!(prepared.attachments_skipped, 1);
        let note = &prepared.items[0];
        assert_eq!(note.title, "坏正文");
        assert_eq!(note.created_at, "2020-01-01T00:00:00.000Z");
        assert!(note.body.starts_with("甲 &#xZZ; 乙"), "{}", note.body);
    }

    #[test]
    fn a_note_whose_body_is_not_markup_at_all_rejects_the_whole_file() {
        // 没写编码、正文却连一个标签都没有：不是 ENML。退成纯文字只会把乱码导进来，宁可整个文件拒绝
        let (dir, path) = temp_enex(
            "cipher",
            "密文.enex",
            concat!(
                r#"<en-export><note><title>正常的</title><content><![CDATA[<en-note><div>甲</div></en-note>]]></content></note>"#,
                r#"<note><title>读不了</title><content><![CDATA[TG90IG9mIGJhc2U2NCBub3QgbWFya3Vw]]></content></note></en-export>"#
            ),
        );
        let err = read_files(std::slice::from_ref(&path), "").unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(err.code, "validation");
        assert!(
            err.message.contains("不是印象笔记的正文格式"),
            "{}",
            err.message
        );
        // 只有标题、正文为空的笔记照常导入（只有页脚）
        let (dir, path) = temp_enex(
            "empty-body",
            "空正文.notes",
            r#"<en-export><note><title>只有标题</title><content></content></note></en-export>"#,
        );
        let prepared = read_files(std::slice::from_ref(&path), "").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(prepared.items.len(), 1);
        assert_eq!(prepared.items[0].title, "只有标题");
        assert_eq!(prepared.files[0].notebook, "空正文");
    }

    #[test]
    fn notebook_of_uses_the_file_stem() {
        assert_eq!(notebook_of(Path::new(r"C:\导出\工作.enex")), "工作");
        assert_eq!(notebook_of(Path::new("工作")), "工作");
    }

    #[test]
    fn edam_stamps_become_the_same_rfc3339_as_file_imports() {
        // 2020-09-13T12:26:40Z 的毫秒时间戳，经导出文件那种写法再换成时简的写法
        assert_eq!(
            edam_stamp(Some(1_600_000_000_000)).as_deref(),
            Some("20200913T122640Z")
        );
        assert_eq!(
            stamp_or(Some(1_600_000_000_000), "fallback"),
            "2020-09-13T12:26:40.000Z"
        );
        assert_eq!(edam_stamp(None), None, "来源里没有时间");
        assert_eq!(edam_stamp(Some(i64::MAX)), None, "离谱的值换算不出来");
        assert_eq!(stamp_or(None, "fallback"), "fallback");
    }

    #[test]
    fn edam_notes_map_onto_the_shared_pipeline() {
        let note = EdamNote {
            guid: "n1".into(),
            title: "标题".into(),
            content: r#"<en-note><div>正文</div><div><en-media type="image/png"/></div></en-note>"#
                .into(),
            created_ms: Some(1_600_000_000_000),
            updated_ms: Some(1_600_000_001_000),
            deleted_ms: None,
            notebook_guid: "nb1".into(),
            tag_guids: vec!["t1".into(), "gone".into()],
            resources: vec![EdamResource {
                mime: "image/png".into(),
                file_name: Some("图.png".into()),
            }],
            attributes: Default::default(),
        };
        let tags = HashMap::from([("t1".to_string(), "工作".to_string())]);
        let enex = to_enex_note(&note, &tags);
        assert_eq!(enex.title, "标题");
        assert_eq!(enex.created_raw.as_deref(), Some("20200913T122640Z"));
        assert_eq!(enex.tags, ["工作"], "换不出名字的标签丢掉");
        assert_eq!(enex.resources.len(), 1);
        // 走同一条管线：时间、页脚、占位与文件导入一致
        let mut prepared = PreparedImport::default();
        prepare_note(
            &enex,
            "我的笔记本",
            "2026-12-27T00:00:00.000Z",
            &mut prepared,
        );
        let item = &prepared.items[0];
        assert_eq!(item.created_at, "2020-09-13T12:26:40.000Z");
        assert_eq!(item.updated_at, "2020-09-13T12:26:41.000Z");
        assert!(
            item.body.contains("（图片未导入：图.png）"),
            "{}",
            item.body
        );
        // 笔记本 / 标签进结构字段，正文不再有页脚行（技术方案 §31）
        assert_eq!(item.notebook, "我的笔记本");
        assert_eq!(item.tags, ["工作"]);
        assert!(!item.body.contains("来自印象笔记"));
        assert_eq!(prepared.attachments_skipped, 1);
    }

    #[test]
    fn prepared_batches_merge_with_saturating_counts_and_jobs_split_evenly() {
        let jobs = |n: usize| -> Vec<DownloadJob> {
            (0..n)
                .map(|i| DownloadJob {
                    notebook: "甲".to_string(),
                    guid: format!("g{i}"),
                })
                .collect()
        };
        assert!(split_jobs(Vec::new(), 4).is_empty());
        let lens = |chunks: &[Vec<DownloadJob>]| chunks.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(lens(&split_jobs(jobs(10), 4)), [3, 3, 3, 1]);
        assert_eq!(lens(&split_jobs(jobs(2), 4)), [1, 1]);
        assert_eq!(lens(&split_jobs(jobs(9), 4)), [3, 3, 3]);

        let mut a = PreparedImport::default();
        a.items.push(item("a"));
        a.plain_text_fallback = 1;
        let mut b = PreparedImport::default();
        b.items.push(item("b"));
        b.attachments_skipped = u32::MAX;
        a.merge(b.clone());
        assert_eq!(a.items.len(), 2);
        assert_eq!(a.plain_text_fallback, 1);
        b.attachments_skipped = 5;
        a.merge(b);
        assert_eq!(a.attachments_skipped, u32::MAX, "饱和相加不回绕");
        let report = a.report_with_total(9, 3, 6);
        assert_eq!(
            (report.total, report.new_notes, report.duplicates),
            (9, 3, 6)
        );
    }
}
