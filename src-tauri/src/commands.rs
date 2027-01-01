//! IPC 命令（技术方案 9.3）。S1：今日 / 任务投影与任务写命令；S2：计划投影；
//! S3：笔记读写、搜索与预览；S4：双向关联；S5：回顾投影；S6：回收站恢复 / 永久删除、设置窗口与主题。
//!
//! 写路径（技术方案 5.1）：spawn_blocking → Db（每个写方法一个 `BEGIN IMMEDIATE` 事务）→
//! 提交成功后重建快照（`RwLock` 整体替换）→ 返回受影响对象；失败时快照不动。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
#[cfg(debug_assertions)]
use std::sync::atomic::{AtomicBool, AtomicU64};
#[cfg(debug_assertions)]
use std::sync::Mutex;

use chrono::NaiveDate;
use chronote_core::clock::{Clock, SystemClock};
use chronote_core::note::{Note, NoteRevision, NoteRevisionSummary, NoteSummary};
use chronote_core::task::{NewTask, Task};
use chronote_core::views::links::{
    view_note_links as project_note_links, view_task_links as project_task_links, LinkedNote,
    NoteLinksView, TaskLinksView,
};
use chronote_core::views::notes::{
    live_notes_refs as ordered_live_notes, NoteListRow, NoteSearchHit, NotesView,
};
use chronote_core::views::plan::{
    view_plan_day as project_plan_day, view_plan_week as project_plan_week, PlanDay, PlanWeek,
};
use chronote_core::views::review::{view_review as project_review, ReviewView};
use chronote_core::views::tasks::{view_tasks as project_tasks, TaskQuery, TasksView};
use chronote_core::views::today::{view_today as project_today, TodayView};
use chronote_core::views::trash::{view_trash as project_trash, TrashView};
use chronote_core::workspace::Workspace;
use chronote_storage::{
    inspect_backup as inspect_backup_file, BackupCounts, BackupCreated, Db, LinkOutcome, Notebook,
    RestoreOutcome, StorageError,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

use crate::error::IpcError;
use crate::state::{AppState, RecoveryInfo, SettingsOpenRequest};

/// 今日投影（P-01）：读快照现算，不改任何状态。
#[tauri::command]
pub fn view_today(state: State<'_, AppState>) -> Result<TodayView, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_today(&snapshot, &SystemClock))
}

/// 任务页投影（P-02）：状态 × 未安排 × 搜索的交集；每次页面请求现算。
#[tauri::command]
pub fn view_tasks(state: State<'_, AppState>, query: TaskQuery) -> Result<TasksView, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_tasks(&snapshot, &query))
}

/// 计划页日视图投影（P-03）：计划日期 = `date` 的未在回收站任务，分未完成 / 已完成。
#[tauri::command]
pub fn view_plan_day(state: State<'_, AppState>, date: NaiveDate) -> Result<PlanDay, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_plan_day(&snapshot, date))
}

/// 计划页周视图投影（P-03）：`date` 所在自然周（周一至周日）逐日分组。
#[tauri::command]
pub fn view_plan_week(state: State<'_, AppState>, date: NaiveDate) -> Result<PlanWeek, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_plan_week(&snapshot, date))
}

/// 回顾投影（P-05）：一段连续自然日 `[from, to]` 的三个列表与三个摘要数字（口径在 core，按当前记录统计）。
#[tauri::command]
pub fn view_review(
    state: State<'_, AppState>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<ReviewView, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_review(&snapshot, from, to, &SystemClock))
}

/// 全量摘要（启动时调用一次）：全部任务（全列）、笔记摘要、全部关联，含回收站对象。
#[tauri::command]
pub fn workspace_snapshot(state: State<'_, AppState>) -> Result<Workspace, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(snapshot.clone())
}

/// 写路径：在一个事务里写库；提交成功后重建快照并整体替换；返回受影响的对象。
/// 失败（校验 / 不存在 / 数据库）时直接返回错误，快照保持最后一次成功提交的内容。
fn write_task(
    state: &AppState,
    f: impl FnOnce(&mut Db, &str) -> Result<Task, StorageError>,
) -> Result<Task, IpcError> {
    let now = SystemClock.stamp();
    let mut db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    let task = f(&mut db, &now).map_err(IpcError::from)?;
    let workspace = db.load_workspace().map_err(IpcError::from)?;
    let mut snapshot = state
        .snapshot
        .write()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    *snapshot = workspace;
    Ok(task)
}

async fn run_write(
    app: AppHandle,
    f: impl FnOnce(&mut Db, &str) -> Result<Task, StorageError> + Send + 'static,
) -> Result<Task, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        write_task(&state, f)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))?
}

/// 新建任务（一行 INSERT）。标题校验失败返回 `validation`（含 field 与 message）。
///
/// 主窗口自己创建时照旧不广播（它按返回的任务本地更新）。从别的窗口创建（快速捕获窗）时主窗口不知道
/// 数据变了：提交后广播 `workspace-changed`，主窗口据此刷新列表（技术方案 §26.2）。
#[tauri::command]
pub async fn task_create(
    app: AppHandle,
    window: tauri::WebviewWindow,
    input: NewTask,
) -> Result<Task, IpcError> {
    let from_main = window.label() == "main";
    let task = run_write(app.clone(), move |db, now| db.create_task(&input, now)).await?;
    if !from_main {
        emit_workspace_changed(&app);
    }
    Ok(task)
}

/// 改任务标题与描述（详情里的显式保存）；内容未变时不写行、不动 `updated_at`。
#[tauri::command]
pub async fn task_update(
    app: AppHandle,
    id: String,
    title: String,
    description: String,
) -> Result<Task, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let outcome = db.update_task_outcome(&id, &title, &description, now)?;
        Ok((outcome.task, outcome.changed))
    })
    .await
}

/// 完成（`done = true`）或重新打开（`done = false`）。
#[tauri::command]
pub async fn task_set_status(app: AppHandle, id: String, done: bool) -> Result<Task, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let outcome = db.set_task_status_outcome(&id, done, now)?;
        Ok((outcome.task, outcome.changed))
    })
    .await
}

/// 改期（`date = Some`）或取消安排（`date = None`）；作用于同一个任务 `id`。
#[tauri::command]
pub async fn task_set_date(
    app: AppHandle,
    id: String,
    date: Option<NaiveDate>,
) -> Result<Task, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let outcome = db.set_task_date_outcome(&id, date, now)?;
        Ok((outcome.task, outcome.changed))
    })
    .await
}

/// 移入回收站（只写 `deleted_at`，不删关系）；广播 `workspace-changed` 让设置窗口的回收站视图同步。
#[tauri::command]
pub async fn task_trash(app: AppHandle, id: String) -> Result<Task, IpcError> {
    let (out, changed) = run_snapshot_write_outcome(app.clone(), move |db, now| {
        let outcome = db.trash_task_outcome(&id, now)?;
        Ok((outcome.task, outcome.changed))
    })
    .await?;
    if changed {
        emit_workspace_changed(&app);
    }
    Ok(out)
}

// ---------- 笔记（P-04，S3） ----------

/// 笔记页默认列表（P-04）：未在回收站的笔记按更新时间倒序；正文摘录按需从存储读取（正文不入快照）。
#[tauri::command]
pub fn view_notes(state: State<'_, AppState>) -> Result<NotesView, IpcError> {
    // 持有 DB 锁直到快照读取完成：写路径是「DB 锁 → 提交 → 重建并替换快照」，
    // 因此摘录缓存与快照不会读到不同代数据（P1）。
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    let excerpts: HashMap<String, String> = db
        .list_note_excerpts()
        .map_err(IpcError::from)?
        .into_iter()
        .collect();
    // 行在快照读锁内组装完：ordered_live_notes 借着快照给引用、不克隆摘要（§35）；
    // DB 锁照旧持到快照读取结束，摘录缓存与快照不会读到不同代数据（P1）。
    let rows: Vec<NoteListRow> = {
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        ordered_live_notes(&snapshot)
            .iter()
            .map(|note| {
                let excerpt = excerpts.get(&note.id).cloned().unwrap_or_default();
                NoteListRow::from_parts(note, excerpt)
            })
            .collect()
    };
    drop(db);
    Ok(NotesView { rows })
}

/// 读取笔记全文（含正文，按需加载）；不存在或已在回收站返回 `not_found`。
#[tauri::command]
pub fn note_get(state: State<'_, AppState>, id: String) -> Result<Note, IpcError> {
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    match db.get_note(&id).map_err(IpcError::from)? {
        Some(note) if !note.is_trashed() => Ok(note),
        _ => Err(IpcError {
            code: "not_found",
            message: "笔记不存在或已移入回收站".to_string(),
            field: None,
            rule: None,
        }),
    }
}

/// 笔记搜索（4.6）：标题或正文匹配（SQLite LIKE，ASCII 大小写不敏感），只返回未在回收站笔记的摘要 + 片段；只读。
#[tauri::command]
pub async fn note_search(app: AppHandle, query: String) -> Result<Vec<NoteSearchHit>, IpcError> {
    // 搜索 SQL 放到阻塞工作线程，避免占用 IPC 线程；数据库锁竞争仍由 SQLite 串行化。
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.search_notes(&query).map_err(IpcError::from)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台搜索笔记失败：{e}")))?
}

#[cfg(debug_assertions)]
static DEBUG_FAIL_NOTE_SAVE: AtomicBool = AtomicBool::new(false);

/// 仅调试构建：让后续 `note_update` 返回 storage 错误，用于真机验证 AC-15（保存失败离开保护）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_fail_note_save(enabled: bool) {
    DEBUG_FAIL_NOTE_SAVE.store(enabled, Ordering::SeqCst);
}

#[cfg(debug_assertions)]
static DEBUG_DRY_OPEN: AtomicBool = AtomicBool::new(false);
#[cfg(debug_assertions)]
static DEBUG_LAST_OPENED: Mutex<Option<String>> = Mutex::new(None);

/// 仅调试构建：外链「试运行」——校验通过后只记录 URL、不真的拉起浏览器，供真机测试点击链接的拦截路径。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_dry_open_external(enabled: bool) {
    DEBUG_DRY_OPEN.store(enabled, Ordering::SeqCst);
    if let Ok(mut last) = DEBUG_LAST_OPENED.lock() {
        *last = None;
    }
}

/// 仅调试构建：取出并清空试运行记录的外链 URL。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_take_opened_external() -> Option<String> {
    DEBUG_LAST_OPENED
        .lock()
        .ok()
        .and_then(|mut last| last.take())
}

/// 写路径（笔记 / 关联，S3、S4）：同任务写路径；`f` 返回 (结果, 是否重建快照)——
/// 自动保存空转（内容未变）或解除不存在的关系时不重建快照。失败时快照保持最后一次成功提交的内容。
/// 导入（`import.rs`）也走这里：整批写完再重建一次快照。
pub(crate) async fn run_snapshot_write_outcome<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&mut Db, &str) -> Result<(T, bool), StorageError> + Send + 'static,
) -> Result<(T, bool), IpcError> {
    tauri::async_runtime::spawn_blocking(move || write_on_blocking_thread(&app, f))
        .await
        .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))?
}

/// [`run_snapshot_write_outcome`] 的阻塞部分：本来就在阻塞线程里的时候直接调（账号导入按批写入）。
pub(crate) fn write_on_blocking_thread<T>(
    app: &AppHandle,
    f: impl FnOnce(&mut Db, &str) -> Result<(T, bool), StorageError>,
) -> Result<(T, bool), IpcError> {
    let state = app.state::<AppState>();
    let now = SystemClock.stamp();
    let mut db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    let (out, dirty) = f(&mut db, &now).map_err(IpcError::from)?;
    if dirty {
        let workspace = db.load_workspace().map_err(IpcError::from)?;
        let mut snapshot = state
            .snapshot
            .write()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        *snapshot = workspace;
    }
    Ok((out, dirty))
}

async fn run_snapshot_write<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&mut Db, &str) -> Result<(T, bool), StorageError> + Send + 'static,
) -> Result<T, IpcError> {
    Ok(run_snapshot_write_outcome(app, f).await?.0)
}

/// 新建笔记（空标题 / 空正文合法；标题去首尾空白）。
/// 带 `link_task_id` 时为“从任务新建笔记并关联”（7.2）：笔记与关联在同一事务里（AC-18、AC-22）。
/// `notebook_id` 是目标笔记本（§31）：缺省 / 为空 / 不存在时进默认笔记本。
#[tauri::command]
pub async fn note_create(
    app: AppHandle,
    title: String,
    body: String,
    link_task_id: Option<String>,
    notebook_id: Option<String>,
) -> Result<Note, IpcError> {
    run_snapshot_write(app, move |db, now| match link_task_id {
        Some(task_id) => {
            check_debug_fail_link_write()?;
            let created =
                db.create_note_linked(&task_id, &title, &body, now, notebook_id.as_deref())?;
            Ok((created.note, true))
        }
        None => match notebook_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(id) => Ok((db.create_note_in(id, &title, &body, now)?, true)),
            None => Ok((db.create_note(&title, &body, now)?, true)),
        },
    })
    .await
}

// ---------- 笔记本与标签（§31）：移动与改名不动 updated_at（元数据不是内容） ----------

/// 新建笔记本：同名（去首尾空白后）已存在返回 validation 错误。
#[tauri::command]
pub async fn notebook_create(app: AppHandle, name: String) -> Result<Notebook, IpcError> {
    run_snapshot_write(app, move |db, now| {
        Ok((db.notebook_create(&name, now)?, true))
    })
    .await
}

/// 重命名笔记本；同名冲突返回 validation 错误。
#[tauri::command]
pub async fn notebook_rename(app: AppHandle, id: String, name: String) -> Result<(), IpcError> {
    run_snapshot_write(app, move |db, _now| {
        db.notebook_rename(&id, &name)?;
        Ok(((), true))
    })
    .await
}

/// 删除笔记本：里面的笔记（含回收站里的）全部移入默认笔记本；返回移入的条数。
#[tauri::command]
pub async fn notebook_delete(app: AppHandle, id: String) -> Result<usize, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let moved = db.notebook_delete(&id, now)?;
        Ok((moved, true))
    })
    .await
}

/// 把笔记移到另一个笔记本（不动 `updated_at`）。
#[tauri::command]
pub async fn note_move(
    app: AppHandle,
    note_id: String,
    notebook_id: String,
) -> Result<NoteSummary, IpcError> {
    run_snapshot_write(app, move |db, _now| {
        Ok((db.note_move(&note_id, &notebook_id)?, true))
    })
    .await
}

/// 整组替换一篇笔记的标签（不存在的就地创建）；返回最终标签名。
#[tauri::command]
pub async fn note_tags_set(
    app: AppHandle,
    note_id: String,
    tags: Vec<String>,
) -> Result<Vec<String>, IpcError> {
    run_snapshot_write(app, move |db, now| {
        Ok((db.note_tags_set(&note_id, &tags, now)?, true))
    })
    .await
}

/// 重命名标签：所有贴着它的笔记跟着变（标签行只有一份名字）。
#[tauri::command]
pub async fn tag_rename(app: AppHandle, id: String, name: String) -> Result<(), IpcError> {
    run_snapshot_write(app, move |db, _now| {
        db.tag_rename(&id, &name)?;
        Ok(((), true))
    })
    .await
}

/// 删除标签：把它从所有笔记上摘除，不动笔记本身。
#[tauri::command]
pub async fn tag_delete(app: AppHandle, id: String) -> Result<(), IpcError> {
    run_snapshot_write(app, move |db, _now| {
        db.tag_delete(&id)?;
        Ok(((), true))
    })
    .await
}

// ---------- 双向关联（P-02 详情关联区 / P-04 关联条，S4） ----------

#[cfg(debug_assertions)]
static DEBUG_FAIL_LINK_WRITE: AtomicBool = AtomicBool::new(false);

/// 仅调试构建：让关联写命令（link_add / task_create_linked / 带关联的 note_create）
/// 在写库前返回 storage 错误，用于真机验证 AC-22 的失败路径（不留下新对象或单向关联）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_fail_link_write(enabled: bool) {
    DEBUG_FAIL_LINK_WRITE.store(enabled, Ordering::SeqCst);
}

fn check_debug_fail_link_write() -> Result<(), StorageError> {
    #[cfg(debug_assertions)]
    if DEBUG_FAIL_LINK_WRITE.load(Ordering::SeqCst) {
        return Err(StorageError::Database("模拟写入失败（调试）".to_string()));
    }
    Ok(())
}

/// 任务详情的「关联笔记」区（4.8）：可见关联笔记（更新时间倒序）+ 回收站隐藏计数。
#[tauri::command]
pub fn view_task_links(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<TaskLinksView, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_task_links(&snapshot, &task_id))
}

/// 笔记关联条（4.8）：可见关联任务（未完成在前、已完成在后）+ 回收站隐藏计数。
/// §33 起另带两组笔记 ↔ 笔记信息：链接到这篇的笔记（反向链接，来自 `note_links` 索引）与
/// 提到这篇但还没链接的笔记（未链接提及，`mentions`）。笔记不存在或已在回收站时返回空视图。
#[tauri::command]
pub async fn view_note_links(app: AppHandle, note_id: String) -> Result<NoteLinksView, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        // 快照锁只用来算任务关联与「哪些笔记还活着」；先释放再拿数据库锁（与写路径的加锁顺序不交叉）
        let (mut view, live_notes, has_note) = {
            let state = app.state::<AppState>();
            let snapshot = state
                .snapshot
                .read()
                .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
            let has_note = snapshot
                .notes
                .iter()
                .any(|n| n.id == note_id && !n.is_trashed());
            let live: std::collections::HashSet<String> = snapshot
                .notes
                .iter()
                .filter(|n| !n.is_trashed())
                .map(|n| n.id.clone())
                .collect();
            (project_note_links(&snapshot, &note_id), live, has_note)
        };
        if !has_note {
            return Ok(NoteLinksView::default());
        }
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        let (incoming, _outgoing) = db.note_links_around(&note_id).map_err(IpcError::from)?;
        for link in incoming {
            view.note_links.push(LinkedNote {
                link_id: link.id,
                // 来源笔记在回收站（或快照里已找不到）→ 面板标灰，不能当成可跳转的活链接
                broken: !live_notes.contains(&link.from_note_id),
                note_id: link.from_note_id,
                anchor: link.anchor,
            });
        }
        view.mentions = db.note_mentions(&note_id).map_err(IpcError::from)?;
        Ok(view)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台读取任务失败：{e}")))?
}

/// 把来源笔记正文里第一处指向目标笔记的提及（`《标题》` 优先、其次裸标题）改写成 Markdown 笔记链接（§33）。
/// 走 `update_note` 路径：旧内容记入历史版本、更新 `updated_at`、同步链接索引。目标标题以库里为准。
#[tauri::command]
pub async fn note_link_add(
    app: AppHandle,
    note_id: String,
    target_id: String,
) -> Result<bool, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let target = db.get_note(&target_id)?.ok_or(StorageError::NotFound)?;
        if target.is_trashed() {
            return Err(StorageError::NotFound);
        }
        let changed = db.note_link_add(&note_id, &target_id, &target.title, now)?;
        Ok((changed, changed))
    })
    .await
}

/// 解除一条笔记链接（§33）：把来源笔记正文里指向目标的那处 Markdown 链接还原成链接文字，同样记历史版本。
#[tauri::command]
pub async fn note_link_remove(app: AppHandle, link_id: String) -> Result<bool, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let removed = db.note_link_remove(&link_id, now)?;
        Ok((removed, removed))
    })
    .await
}

/// 已保存的搜索（§33）：读取 `meta.saved_searches` 的 JSON 数组文本（缺省 / 损坏时返回 `[]`）。
#[tauri::command]
pub async fn saved_searches_get(app: AppHandle) -> Result<String, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        let raw = db.meta_get("saved_searches").map_err(IpcError::from)?;
        Ok::<String, IpcError>(match raw {
            Some(text) if saved_searches_json_valid(&text) => text,
            _ => "[]".to_string(),
        })
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台读取任务失败：{e}")))?
}

/// 保存已保存的搜索（§33）：整个 JSON 数组替换写入 `meta.saved_searches`（只校验形状，不重建快照）。
#[tauri::command]
pub async fn saved_searches_set(app: AppHandle, json: String) -> Result<(), IpcError> {
    if !saved_searches_json_valid(&json) {
        return Err(IpcError {
            code: "validation",
            message: "已保存的搜索必须是有效的 JSON 数组（每项带非空 id 与 name，最多 100 条）。"
                .to_string(),
            field: None,
            rule: None,
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.meta_set("saved_searches", &json).map_err(IpcError::from)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))?
}

/// 已保存的搜索的 JSON 形状校验：数组、至多 100 条、每项是带非空字符串 id 与 name 的对象、文本不超过 64 KiB。
fn saved_searches_json_valid(text: &str) -> bool {
    if text.len() > 64 * 1024 {
        return false;
    }
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(text)
    else {
        return false;
    };
    if items.len() > 100 {
        return false;
    }
    items.iter().all(|item| {
        let Some(obj) = item.as_object() else {
            return false;
        };
        matches!(obj.get("id").and_then(|v| v.as_str()), Some(id) if !id.trim().is_empty())
            && matches!(obj.get("name").and_then(|v| v.as_str()), Some(name) if !name.trim().is_empty())
    })
}

/// 关联任务与笔记（7.4、5.3-4）：已关联返回 `already_linked`，不报错、仍只有一条；两端须存在且在回收站外。
#[tauri::command]
pub async fn link_add(
    app: AppHandle,
    task_id: String,
    note_id: String,
) -> Result<LinkOutcome, IpcError> {
    run_snapshot_write(app, move |db, now| {
        check_debug_fail_link_write()?;
        Ok((db.link(&task_id, &note_id, now)?, true))
    })
    .await
}

/// 解除关联（5.3-2）：只删关系行，不删对象、不改正文；返回是否真的删掉了一条关系。
#[tauri::command]
pub async fn link_remove(
    app: AppHandle,
    task_id: String,
    note_id: String,
) -> Result<bool, IpcError> {
    run_snapshot_write(app, move |db, _now| {
        let removed = db.unlink(&task_id, &note_id)?;
        Ok((removed, removed))
    })
    .await
}

/// 从笔记新建任务并关联（7.3）：计划日期可选（缺省无日期），原笔记正文不变；任务与关联同一事务（AC-19、AC-22）。
#[tauri::command]
pub async fn task_create_linked(
    app: AppHandle,
    note_id: String,
    title: String,
    planned_date: Option<NaiveDate>,
) -> Result<Task, IpcError> {
    run_snapshot_write(app, move |db, now| {
        check_debug_fail_link_write()?;
        let created = db.create_task_linked(&note_id, &title, planned_date, now)?;
        Ok((created.task, true))
    })
    .await
}

/// 自动保存 / 更新笔记标题与正文：内容未变时不写行、不动 `updated_at`；超限返回 `validation`（已保存内容不变）。
#[tauri::command]
pub async fn note_update(
    app: AppHandle,
    id: String,
    title: String,
    body: String,
) -> Result<Note, IpcError> {
    run_snapshot_write(app, move |db, now| {
        #[cfg(debug_assertions)]
        if DEBUG_FAIL_NOTE_SAVE.load(Ordering::SeqCst) {
            return Err(StorageError::Database("模拟写入失败（调试）".to_string()));
        }
        let outcome = db.update_note(&id, &title, &body, now)?;
        Ok((outcome.note, outcome.changed))
    })
    .await
}

/// 某篇笔记的历史版本摘要列表（按时间倒序，不含正文）。
#[tauri::command]
pub fn note_revisions(
    state: State<'_, AppState>,
    note_id: String,
) -> Result<Vec<NoteRevisionSummary>, IpcError> {
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    db.list_note_revisions(&note_id).map_err(IpcError::from)
}

/// 读取某个历史版本的完整内容（标题、正文与当时时间）。
#[tauri::command]
pub fn note_revision_get(
    state: State<'_, AppState>,
    note_id: String,
    revision_id: String,
) -> Result<NoteRevision, IpcError> {
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    db.get_note_revision(&note_id, &revision_id)
        .map_err(IpcError::from)
}

/// 把笔记恢复到历史版本：恢复前的当前内容自动记为新的历史版本（可再次恢复回来）。
#[tauri::command]
pub async fn note_revision_restore(
    app: AppHandle,
    note_id: String,
    revision_id: String,
) -> Result<Note, IpcError> {
    run_snapshot_write(app, move |db, now| {
        let outcome = db.restore_note_revision(&note_id, &revision_id, now)?;
        Ok((outcome.note, outcome.changed))
    })
    .await
}

/// 把笔记移入回收站（只写 `deleted_at`，不动关系、不删行）；广播 `workspace-changed` 让设置窗口的回收站视图同步。
#[tauri::command]
pub async fn note_trash(app: AppHandle, id: String) -> Result<NoteSummary, IpcError> {
    let out = run_snapshot_write(app.clone(), move |db, now| {
        Ok((db.trash_note(&id, now)?, true))
    })
    .await?;
    emit_workspace_changed(&app);
    Ok(out)
}

/// 预览渲染结果：受限 HTML，加上原文里被降级的内容说明（图片 / 原始 HTML；没有则为空）。表格正常渲染（技术方案 §26.4）。
#[derive(Debug, Clone, Serialize)]
pub struct NotePreview {
    pub html: String,
    pub notices: Vec<String>,
}

/// 把 Markdown 原文渲染为受限安全 HTML（chronote-markdown：只输出白名单元素；图片只留替代文字、
/// 链接仅 http/https、原始 HTML 丢弃；不执行脚本、不加载外部资源）。
/// 同时报告被降级的内容（技术方案 §24.5）：预览不再静默地少掉一块。
#[tauri::command]
pub async fn note_preview(markdown: String) -> Result<NotePreview, IpcError> {
    // Markdown 渲染放到阻塞线程，避免长正文预览阻塞窗口线程（P3/P6）。
    tauri::async_runtime::spawn_blocking(move || {
        let rendered = chronote_markdown::render_reported(&markdown);
        NotePreview {
            html: rendered.html,
            notices: rendered.notices,
        }
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台渲染预览失败：{e}")))
}

/// 打开预览里的外链：只允许 http / https，交给系统浏览器（不在应用内导航；用户点击时才发生）。
#[tauri::command]
pub fn open_external_link(app: AppHandle, url: String) -> Result<(), IpcError> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let scheme_ok = (lower.starts_with("http://") && trimmed.len() > "http://".len())
        || (lower.starts_with("https://") && trimmed.len() > "https://".len());
    if !scheme_ok || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(IpcError {
            code: "validation",
            message: "只能打开 http 或 https 链接".to_string(),
            field: None,
            rule: None,
        });
    }
    #[cfg(debug_assertions)]
    if DEBUG_DRY_OPEN.load(Ordering::SeqCst) {
        if let Ok(mut last) = DEBUG_LAST_OPENED.lock() {
            *last = Some(trimmed.to_string());
        }
        return Ok(());
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| IpcError::storage(format!("无法打开链接：{e}")))
}

// ---------- 回收站与设置窗口（S6） ----------

/// 回收站视图（6.7、技术方案 6）：任务 / 笔记分别按删除时间倒序；空标题笔记显示“未命名笔记”。
#[tauri::command]
pub fn view_trash(state: State<'_, AppState>) -> Result<TrashView, IpcError> {
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
    Ok(project_trash(&snapshot))
}

/// 数据目录、库结构版本、主题偏好（`meta.theme`，缺省 system）、最近一次备份成功时间（`meta.last_backup_at`）、
/// 「关闭主窗口时收进托盘」（`meta.tray_close_to_tray`，缺省开；技术方案 §23）与笔记页布局记忆
/// （`meta.notes_rail_open` / `meta.notes_rail_w`；技术方案 §34，`None` = 从未设置，前端按默认处理）。
#[derive(Debug, Clone, Serialize)]
pub struct SettingsInfo {
    pub theme: String,
    pub data_dir: String,
    pub schema_version: String,
    pub last_backup_at: Option<String>,
    pub app_version: String,
    pub close_to_tray: bool,
    pub notes_rail_open: Option<bool>,
    pub notes_rail_width: Option<u32>,
}

/// 主题字面量归一：未知值按默认「跟随系统」处理（不回写库）。
fn normalize_theme(raw: &str) -> String {
    match raw {
        "light" | "dark" | "system" => raw.to_string(),
        _ => "system".to_string(),
    }
}

/// `meta.tray_close_to_tray` 的读取口径：只有显式存了 `"0"` 才是关闭；缺省或其它值一律按开
/// （旧库没有这个键，升级后应保持「关闭即收进托盘」的默认行为）。
fn close_to_tray_from_meta(raw: Option<&str>) -> bool {
    raw != Some("0")
}

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Result<SettingsInfo, IpcError> {
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    let theme = db
        .meta_get("theme")
        .map_err(IpcError::from)?
        .map(|t| normalize_theme(&t))
        .unwrap_or_else(|| "system".to_string());
    let last_backup_at = db.meta_get("last_backup_at").map_err(IpcError::from)?;
    let close_to_tray = close_to_tray_from_meta(
        db.meta_get("tray_close_to_tray")
            .map_err(IpcError::from)?
            .as_deref(),
    );
    let schema_version = db
        .schema_version()
        .map_err(IpcError::from)?
        .unwrap_or_default();
    // 笔记页布局记忆（§34）：没存过的键返回 None，前端用窗口宽度 / 190 的默认。
    let notes_rail_open = db
        .meta_get("notes_rail_open")
        .map_err(IpcError::from)?
        .map(|v| v != "0");
    let notes_rail_width = db
        .meta_get("notes_rail_w")
        .map_err(IpcError::from)?
        .and_then(|v| v.parse::<u32>().ok());
    Ok(SettingsInfo {
        theme,
        data_dir: state.data_dir.display().to_string(),
        schema_version,
        last_backup_at,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        close_to_tray,
        notes_rail_open,
        notes_rail_width,
    })
}

/// 保存笔记页布局（技术方案 §34）：侧栏（笔记本 / 标签栏）开合与笔记本栏宽度（150–420）。
/// 只写传入的那一项；都是 `None` 时不写库、直接返回成功。
#[tauri::command]
pub async fn notes_layout_set(
    app: AppHandle,
    rail_open: Option<bool>,
    rail_width: Option<u32>,
) -> Result<(), IpcError> {
    if let Some(width) = rail_width {
        if !(150..=420).contains(&width) {
            return Err(IpcError {
                code: "validation",
                message: "笔记本栏宽度超出范围（150–420）。".to_string(),
                field: None,
                rule: None,
            });
        }
    }
    if rail_open.is_none() && rail_width.is_none() {
        return Ok(());
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        if let Some(open) = rail_open {
            db.meta_set("notes_rail_open", if open { "1" } else { "0" })
                .map_err(IpcError::from)?;
        }
        if let Some(width) = rail_width {
            db.meta_set("notes_rail_w", &width.to_string())
                .map_err(IpcError::from)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))?
}

/// 保存主窗口当前位置 / 大小 / 最大化状态到 `meta.win_geometry`（技术方案 §34）。
/// 前端在隐藏 / 销毁窗口前调用：托盘「退出」走销毁路径，窗口没了以后事件侧的保存读不到窗口。
/// 读几何失败（如最小化）静默成功——防抖保存已经留有上一次的位置。
#[tauri::command]
pub fn window_geometry_save(window: tauri::WebviewWindow) -> Result<(), IpcError> {
    crate::window_state::save_window(&window);
    Ok(())
}

/// 保存「关闭主窗口时收进托盘」到 `meta.tray_close_to_tray`（单事务），并广播 `tray-close-changed`
/// 让主窗口即时采用新的关闭行为（主窗口的 `onCloseRequested` 按它决定隐藏还是销毁）。
#[tauri::command]
pub async fn tray_close_set(app: AppHandle, enabled: bool) -> Result<bool, IpcError> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.meta_set("tray_close_to_tray", if enabled { "1" } else { "0" })
            .map_err(IpcError::from)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    let _ = app.emit("tray-close-changed", enabled);
    Ok(enabled)
}

/// 保存主题偏好（system / light / dark）到 `meta.theme`（单事务），并广播 `theme-changed` 让所有窗口即时换主题。
#[tauri::command]
pub async fn theme_set(app: AppHandle, theme: String) -> Result<String, IpcError> {
    if !matches!(theme.as_str(), "system" | "light" | "dark") {
        return Err(IpcError {
            code: "validation",
            message: "主题只能是 system、light 或 dark".to_string(),
            field: None,
            rule: None,
        });
    }
    let app2 = app.clone();
    let value = theme.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.meta_set("theme", &value).map_err(IpcError::from)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    let _ = app.emit("theme-changed", theme.clone());
    Ok(theme)
}

/// 打开设置独立窗口（900×640，最小 700×460）：已打开则带到前台并切换视图；否则创建并登记待取请求。
#[tauri::command]
pub async fn open_settings(
    app: AppHandle,
    view: Option<String>,
    trash_kind: Option<String>,
) -> Result<(), IpcError> {
    let req = SettingsOpenRequest {
        view: view.filter(|v| {
            // 2026-12-26 起不再有独立的「更新」分区：更新检查并进「关于」（ui-design S21）。
            matches!(
                v.as_str(),
                "general" | "data" | "trash" | "appearance" | "agent" | "about"
            )
        }),
        trash_kind: trash_kind.filter(|v| matches!(v.as_str(), "task" | "note")),
    };
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        if req.view.is_some() || req.trash_kind.is_some() {
            let _ = app.emit_to("settings", "settings-open", req.clone());
        }
        return Ok(());
    }
    {
        let state = app.state::<AppState>();
        if let Ok(mut pending) = state.pending_settings.lock() {
            *pending = Some(req);
        };
    }
    let built = WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("index.html".into()))
        .title("设置")
        .inner_size(900.0, 640.0)
        .min_inner_size(700.0, 460.0)
        .decorations(false)
        .resizable(true)
        .center()
        .build();
    match built {
        Ok(win) => {
            let _ = win.set_focus();
            Ok(())
        }
        Err(e) => {
            {
                let state = app.state::<AppState>();
                if let Ok(mut pending) = state.pending_settings.lock() {
                    *pending = None;
                };
            }
            Err(IpcError::storage(format!("无法打开设置窗口：{e}")))
        }
    }
}

/// 设置窗口启动后取走待处理的打开请求（取后清空）。
#[tauri::command]
pub fn settings_take_open(state: State<'_, AppState>) -> SettingsOpenRequest {
    state
        .pending_settings
        .lock()
        .ok()
        .and_then(|mut p| p.take())
        .unwrap_or_default()
}

fn emit_workspace_changed(app: &AppHandle) {
    let _ = app.emit("workspace-changed", ());
}

/// 从回收站恢复任务（只清 `deleted_at`）：重建快照并通知主窗口刷新。
#[tauri::command]
pub async fn task_restore(app: AppHandle, id: String) -> Result<Task, IpcError> {
    let (out, changed) = run_snapshot_write_outcome(app.clone(), move |db, _now| {
        let outcome = db.restore_task_outcome(&id)?;
        Ok((outcome.task, outcome.changed))
    })
    .await?;
    if changed {
        emit_workspace_changed(&app);
    }
    Ok(out)
}

/// 永久删除回收站里的任务（只删该任务及其关联；笔记保留）。不在回收站的对象拒绝永久删除。
#[tauri::command]
pub async fn task_purge(app: AppHandle, id: String) -> Result<(), IpcError> {
    {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        match snapshot.tasks.iter().find(|t| t.id == id) {
            None => {
                return Err(IpcError {
                    code: "not_found",
                    message: "任务不存在".to_string(),
                    field: None,
                    rule: None,
                });
            }
            Some(t) if t.deleted_at.is_none() => {
                return Err(IpcError {
                    code: "conflict",
                    message: "只能永久删除回收站里的任务".to_string(),
                    field: None,
                    rule: None,
                });
            }
            Some(_) => {}
        }
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.purge_task(&id).map_err(IpcError::from)?;
        let workspace = db.load_workspace().map_err(IpcError::from)?;
        let mut snapshot = state
            .snapshot
            .write()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        *snapshot = workspace;
        Ok::<(), IpcError>(())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    emit_workspace_changed(&app);
    Ok(())
}

/// 从回收站恢复笔记（只清 `deleted_at`）：重建快照并通知主窗口刷新。
#[tauri::command]
pub async fn note_restore(app: AppHandle, id: String) -> Result<NoteSummary, IpcError> {
    let out = run_snapshot_write(app.clone(), move |db, _now| {
        let restored = db.restore_note(&id)?;
        Ok((restored, true))
    })
    .await?;
    emit_workspace_changed(&app);
    Ok(out)
}

/// 永久删除回收站里的笔记（只删该笔记及其关联；任务保留）。不在回收站的对象拒绝永久删除。
#[tauri::command]
pub async fn note_purge(app: AppHandle, id: String) -> Result<(), IpcError> {
    {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        match snapshot.notes.iter().find(|n| n.id == id) {
            None => {
                return Err(IpcError {
                    code: "not_found",
                    message: "笔记不存在".to_string(),
                    field: None,
                    rule: None,
                });
            }
            Some(n) if n.deleted_at.is_none() => {
                return Err(IpcError {
                    code: "conflict",
                    message: "只能永久删除回收站里的笔记".to_string(),
                    field: None,
                    rule: None,
                });
            }
            Some(_) => {}
        }
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.purge_note(&id).map_err(IpcError::from)?;
        let workspace = db.load_workspace().map_err(IpcError::from)?;
        let mut snapshot = state
            .snapshot
            .write()
            .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
        *snapshot = workspace;
        Ok::<(), IpcError>(())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    emit_workspace_changed(&app);
    Ok(())
}

// ---------- 备份与恢复（S7，技术方案 §7） ----------

/// 备份成功的返回：文件路径、完成时间与记录数量。
#[derive(Debug, Clone, Serialize)]
pub struct BackupCreatedView {
    pub path: String,
    pub created_at: String,
    pub counts: BackupCounts,
}

/// 恢复成功的返回：恢复前备份位置（恢复向导为空库时可跳过，故可空）、恢复时间与数量。
#[derive(Debug, Clone, Serialize)]
pub struct BackupRestoredView {
    pub pre_restore_backup_path: Option<String>,
    pub restored_at: String,
    pub counts: BackupCounts,
}

/// 启动状态：是否需要进入恢复向导（数据无法打开、原文件已改名保留）。
#[derive(Debug, Clone, Serialize)]
pub struct StartupStatus {
    pub recovery_required: bool,
    pub quarantined_files: Vec<String>,
}

fn require_backup_path(path: &str) -> Result<PathBuf, IpcError> {
    if path.trim().is_empty() {
        return Err(IpcError {
            code: "validation",
            message: "请选择备份文件位置".to_string(),
            field: None,
            rule: None,
        });
    }
    Ok(PathBuf::from(path))
}

/// 恢复前备份默认保存在所选备份同目录：`chronote-before-restore-YYYYMMDD-HHMMSS.json`（本地时间）。
fn before_restore_path(backup_path: &Path) -> PathBuf {
    let dir = backup_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut n = 1u32;
    loop {
        let name = if n == 1 {
            format!("chronote-before-restore-{stamp}.json")
        } else {
            format!("chronote-before-restore-{stamp}-{n}.json")
        };
        let candidate = dir.join(name);
        if !candidate.exists() || n > 10_000 {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(debug_assertions)]
static DEBUG_FAIL_BACKUP: AtomicBool = AtomicBool::new(false);
#[cfg(debug_assertions)]
static DEBUG_FAIL_PRE_RESTORE: AtomicBool = AtomicBool::new(false);
#[cfg(debug_assertions)]
static DEBUG_BACKUP_DELAY_MS: AtomicU64 = AtomicU64::new(0);
#[cfg(debug_assertions)]
static DEBUG_DIALOG_PATH: Mutex<Option<String>> = Mutex::new(None);

/// 仅调试构建：让后续 `backup_create` 返回失败（验证 AC-34：不更新最近备份时间、不留文件）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_fail_backup(enabled: bool) {
    DEBUG_FAIL_BACKUP.store(enabled, Ordering::SeqCst);
}

/// 仅调试构建：让后续 `backup_restore` 在生成恢复前备份时返回失败（验证 AC-33）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_fail_pre_restore(enabled: bool) {
    DEBUG_FAIL_PRE_RESTORE.store(enabled, Ordering::SeqCst);
}

/// 仅调试构建：给备份 / 恢复加一段可观察的耗时（真机验证「正在备份… / 正在恢复…」进行中面板）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_backup_delay(ms: u64) {
    DEBUG_BACKUP_DELAY_MS.store(ms, Ordering::SeqCst);
}

/// 仅调试构建：预设下一次文件对话框的返回值（让自动化测试走通真实保存 / 打开流程而不弹系统对话框）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_set_dialog_path(path: String) {
    if let Ok(mut slot) = DEBUG_DIALOG_PATH.lock() {
        *slot = Some(path);
    }
}

/// 仅调试构建：取出并清空预设的文件对话框路径；未预设返回 None（前端改为打开真实对话框）。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_take_dialog_path() -> Option<String> {
    DEBUG_DIALOG_PATH
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

fn debug_backup_delay() {
    #[cfg(debug_assertions)]
    {
        let ms = DEBUG_BACKUP_DELAY_MS.load(Ordering::SeqCst);
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms.min(10_000)));
        }
    }
}

/// 完整备份（技术方案 7.2）：读取一致快照 → 写临时文件并同步 → 改名；失败不更新 `last_backup_at`。
#[tauri::command]
pub async fn backup_create(app: AppHandle, path: String) -> Result<BackupCreatedView, IpcError> {
    let target = require_backup_path(&path)?;
    let app2 = app.clone();
    let created = tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        debug_backup_delay();
        #[cfg(debug_assertions)]
        if DEBUG_FAIL_BACKUP.load(Ordering::SeqCst) {
            return Err(IpcError::storage("模拟备份写入失败（调试）"));
        }
        let now = SystemClock.stamp();
        // 锁内只捕获一致数据；序列化、校验和与文件写入在锁外进行（P6）。
        let (capture, epoch) = {
            let mut db = state
                .db
                .lock()
                .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
            let epoch = state.backup_epoch.load(Ordering::SeqCst);
            let capture = db.capture_backup().map_err(IpcError::from)?;
            (capture, epoch)
        };
        let created = capture
            .write(&target, &now, env!("CARGO_PKG_VERSION"))
            .map_err(IpcError::from)?;
        // 恢复可能已发生：旧备份不得覆盖恢复后的成功元数据。
        if state.backup_epoch.load(Ordering::SeqCst) == epoch {
            let mut db = state
                .db
                .lock()
                .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
            db.meta_set("last_backup_at", &now)
                .map_err(IpcError::from)?;
        }
        Ok::<BackupCreated, IpcError>(created)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台备份任务失败：{e}")))?;
    let created = created?;
    Ok(BackupCreatedView {
        path: created.path.display().to_string(),
        created_at: created.created_at,
        counts: created.counts,
    })
}

/// 检查备份文件（技术方案 7.3）：格式、版本、校验和、字段与关联完整性；只读，不改当前数据。
#[tauri::command]
pub async fn backup_inspect(path: String) -> Result<BackupCounts, IpcError> {
    let target = require_backup_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        debug_backup_delay();
        inspect_backup_file(&target).map_err(IpcError::from)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台检查任务失败：{e}")))?
}

/// 从备份恢复（技术方案 7.4）：再次检查 → 生成恢复前备份（失败则停止）→ 单事务整体替换 →
/// 重建快照 → 广播 `workspace-restored` 让主窗口回到今日页。
#[tauri::command]
pub async fn backup_restore(
    app: AppHandle,
    path: String,
    skip_pre_restore: Option<bool>,
) -> Result<BackupRestoredView, IpcError> {
    let target = require_backup_path(&path)?;
    let skip = skip_pre_restore.unwrap_or(false);
    let pre_path = if skip {
        None
    } else {
        Some(before_restore_path(&target))
    };
    let app2 = app.clone();
    let outcome: RestoreOutcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        // 进入恢复维护区：让正在进行的旧备份失效，不能在其结束后覆盖恢复后的元数据。
        state.backup_epoch.fetch_add(1, Ordering::SeqCst);
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        debug_backup_delay();
        #[cfg(debug_assertions)]
        if !skip && DEBUG_FAIL_PRE_RESTORE.load(Ordering::SeqCst) {
            return Err(IpcError::storage("模拟恢复前备份失败（调试）"));
        }
        let now = SystemClock.stamp();
        let outcome = db
            .restore_backup(
                &target,
                pre_path.as_deref(),
                &now,
                env!("CARGO_PKG_VERSION"),
            )
            .map_err(IpcError::from)?;
        let workspace = db.load_workspace().map_err(IpcError::from)?;
        {
            let mut snapshot = state
                .snapshot
                .write()
                .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
            *snapshot = workspace;
        }
        if skip {
            if let Ok(mut recovery) = state.recovery.lock() {
                *recovery = None;
            }
        }
        state.backup_epoch.fetch_add(1, Ordering::SeqCst);
        Ok::<RestoreOutcome, IpcError>(outcome)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台恢复任务失败：{e}")))??;
    let _ = app.emit("workspace-restored", ());
    Ok(BackupRestoredView {
        pre_restore_backup_path: outcome
            .pre_restore_backup_path
            .map(|p| p.display().to_string()),
        restored_at: outcome.restored_at,
        counts: outcome.counts,
    })
}

/// 启动状态：数据无法打开并已改名保留原文件时 `recovery_required = true`。
#[tauri::command]
pub fn startup_status(state: State<'_, AppState>) -> Result<StartupStatus, IpcError> {
    let recovery = state
        .recovery
        .lock()
        .map_err(|_| IpcError::storage("启动状态暂不可用"))?;
    match recovery.as_ref() {
        Some(info) => Ok(StartupStatus {
            recovery_required: true,
            quarantined_files: info.quarantined_files.clone(),
        }),
        None => Ok(StartupStatus {
            recovery_required: false,
            quarantined_files: Vec::new(),
        }),
    }
}

/// 启动时无法打开数据：保存一份恢复信息（在 lib.rs 的 setup 里使用）。
pub fn recovery_info(quarantined_files: Vec<String>) -> RecoveryInfo {
    RecoveryInfo { quarantined_files }
}

/// 备份 / 恢复前请求主窗口完成待保存编辑（技术方案 5.4 的 `flushOrAsk()`，跨窗口版）：
/// 向主窗口发 `flush-request`（携带 request_id），等待主窗口经 `flush_respond` 回应是否允许继续。
#[tauri::command]
pub async fn flush_main(app: AppHandle) -> Result<bool, IpcError> {
    flush_main_window(&app).await
}

/// 跨窗口保存协调（备份 / 恢复 / 在线更新共用）：请求主窗口完成待保存编辑并等待回应。
pub async fn flush_main_window(app: &AppHandle) -> Result<bool, IpcError> {
    if app.get_webview_window("main").is_none() {
        return Ok(true);
    }
    let (id, rx) = {
        let state = app.state::<AppState>();
        let id = state.next_flush_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        state
            .pending_flush
            .lock()
            .map_err(|_| IpcError::storage("待处理请求暂不可用"))?
            .insert(id, tx);
        (id, rx)
    };
    if let Err(e) = app.emit_to("main", "flush-request", id) {
        if let Ok(mut pending) = app.state::<AppState>().pending_flush.lock() {
            pending.remove(&id);
        }
        return Err(IpcError::storage(format!("无法请求主窗口保存：{e}")));
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let allowed = rx
            .recv_timeout(std::time::Duration::from_secs(300))
            .unwrap_or(false);
        if let Ok(mut pending) = app2.state::<AppState>().pending_flush.lock() {
            pending.remove(&id);
        }
        allowed
    })
    .await
    .map_err(|e| IpcError::storage(format!("等待主窗口保存失败：{e}")))
}

/// 主窗口对 `flush-request` 的回应：`allowed = true` 继续备份 / 恢复，`false` 取消。
#[tauri::command]
pub fn flush_respond(
    state: State<'_, AppState>,
    request_id: u64,
    allowed: bool,
) -> Result<(), IpcError> {
    let sender = state
        .pending_flush
        .lock()
        .map_err(|_| IpcError::storage("待处理请求暂不可用"))?
        .remove(&request_id);
    if let Some(tx) = sender {
        let _ = tx.send(allowed);
    }
    Ok(())
}

/// 主窗口需要用户先处理未保存修改时，把它带到前台（由主窗口在弹出三选 / 保存面板前调用）。
#[tauri::command]
pub async fn focus_main_window(app: AppHandle) -> Result<(), IpcError> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    Ok(())
}

/// 让主窗口切到某个页面并叫到前台（技术方案 §29，设置窗口在导入完成后的「去笔记页看看」）：
/// 走托盘「前往」同一条链路——主窗口那边的监听器自带恢复向导与未保存编辑的保护。
/// 不认识的页面名没有任何效果。
#[tauri::command]
pub fn goto_page(app: AppHandle, page: String) -> Result<(), IpcError> {
    let page = page.trim();
    if page.is_empty() || page.len() > 32 || !page.chars().all(|c| c.is_ascii_lowercase()) {
        return Err(IpcError {
            code: "validation",
            message: format!("未知的页面：{page}"),
            field: None,
            rule: None,
        });
    }
    crate::tray::dispatch_menu_action(&app, &format!("goto:{page}"));
    Ok(())
}

// ---------- 性能测试钩子（S8；仅调试构建） ----------

#[cfg(debug_assertions)]
#[derive(Debug, Clone, Serialize)]
pub struct PerfSeedResult {
    pub tasks: usize,
    pub notes: usize,
    pub links: usize,
}

/// 仅调试构建：写入性能测试集（默认 10,000 任务 / 1,000 篇平均 5,000 字符笔记，单事务），
/// 重建快照。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn debug_seed_perf_data(
    app: AppHandle,
    tasks: Option<usize>,
    notes: Option<usize>,
) -> Result<PerfSeedResult, IpcError> {
    let task_count = tasks.unwrap_or(10_000);
    let note_count = notes.unwrap_or(1_000);
    if task_count == 0 || note_count == 0 || task_count > 50_000 || note_count > 5_000 {
        return Err(IpcError {
            code: "validation",
            message: "种子规模超出范围（任务 1..50000，笔记 1..5000）".to_string(),
            field: None,
            rule: None,
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        let now = SystemClock.stamp();
        let today = SystemClock.today_local();
        let report = db
            .seed_perf_data(task_count, note_count, &now, today)
            .map_err(IpcError::from)?;
        let workspace = db.load_workspace().map_err(IpcError::from)?;
        {
            let mut snapshot = state
                .snapshot
                .write()
                .map_err(|_| IpcError::storage("数据快照暂不可用"))?;
            *snapshot = workspace;
        }
        Ok(PerfSeedResult {
            tasks: report.tasks,
            notes: report.notes,
            links: report.links,
        })
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台种子任务失败：{e}")))?
}

/// 仅调试构建：连续测量快照装载（`load_workspace`）耗时（毫秒），用于 AC-38 的快照重建预算。
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn debug_bench_snapshot(
    app: AppHandle,
    iterations: Option<u32>,
) -> Result<Vec<f64>, IpcError> {
    let count = iterations.unwrap_or(30).min(200);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        let mut samples = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let started = std::time::Instant::now();
            let workspace = db.load_workspace().map_err(IpcError::from)?;
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(workspace);
        }
        Ok(samples)
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台快照测量失败：{e}")))?
}

#[cfg(test)]
mod tray_settings_tests {
    use super::close_to_tray_from_meta;

    #[test]
    fn close_to_tray_defaults_on_and_only_explicit_zero_disables() {
        // 旧库没有这个键：升级后保持「关闭即收进托盘」。
        assert!(close_to_tray_from_meta(None));
        assert!(close_to_tray_from_meta(Some("1")));
        assert!(!close_to_tray_from_meta(Some("0")));
        // 未知值不改变默认行为。
        assert!(close_to_tray_from_meta(Some("true")));
        assert!(close_to_tray_from_meta(Some("")));
    }
}
