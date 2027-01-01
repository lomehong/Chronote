//! Agent 共享工具层（内置 AI 助手与本地 MCP 共用一套定义与执行语义）。
//!
//! 约定：
//! - 所有写操作复用与 IPC 命令相同的写路径：锁 `Db` → `BEGIN IMMEDIATE` 事务 → 成功后重建快照；
//!   失败不动快照；成功后广播 `workspace-changed`，主窗口即时刷新。
//! - 普通读写直接执行；移入回收站 / 永久删除（`trash_*` / `purge_*`）必须经主窗口确认卡片允许后才执行。
//! - 参数一律校验；错误以 `ToolError` 返回给模型 / MCP 客户端，不伪造成功。

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use chrono::NaiveDate;
use chronote_core::clock::{Clock, SystemClock};
use chronote_core::task::NewTask;
use chronote_core::views::notes::{live_notes_refs as live_notes, NoteListRow};
use chronote_core::views::overview::workspace_overview;
use chronote_core::views::plan::{view_plan_day, view_plan_week};
use chronote_core::views::review::view_review;
use chronote_core::views::today::view_today;
use chronote_storage::{Db, StorageError};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::error::IpcError;
use crate::state::{AppState, ConfirmationInfo, PendingConfirmation};

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

#[derive(Debug, Clone)]
pub struct ToolError {
    pub message: String,
}

impl ToolError {
    pub fn new(message: impl Into<String>) -> ToolError {
        ToolError {
            message: message.into(),
        }
    }
}

impl From<IpcError> for ToolError {
    fn from(err: IpcError) -> Self {
        ToolError::new(err.message)
    }
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

/// 供内置模型与 MCP `tools/list` 使用的工具清单（名称、说明与 JSON Schema）。
pub fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "get_today",
            description: "查看今日视图：今天日期、今日待办、待续任务与今日已完成（只读）。",
            input_schema: schema(json!({}), &[]),
        },
        ToolDef {
            name: "workspace_overview",
            description: "一次看清整个工作区（只读，第四批 §27）：今天日期、今日待办 / 待续 / 已完成数、未来三天安排数、无日期任务数、最近七天完成数、笔记总数与最近 5 篇笔记、回收站条数。回答「现在整体情况如何」「给我一份今日简报」这类问题时先调用它，一次替代多次逐项查询。",
            input_schema: schema(json!({}), &[]),
        },
        ToolDef {
            name: "list_tasks",
            description: "列出任务（只读）。默认只列未完成且未在回收站的任务；status 可选 todo / done / all；可按标题/描述搜索与计划日期范围过滤。日期格式 YYYY-MM-DD。",
            input_schema: schema(
                json!({
                    "status": { "type": "string", "enum": ["todo", "done", "all"], "description": "任务状态筛选，默认 todo" },
                    "search": { "type": "string", "description": "按标题或描述搜索（不区分 ASCII 大小写）" },
                    "planned_from": { "type": "string", "description": "计划日期下界 YYYY-MM-DD（含）" },
                    "planned_to": { "type": "string", "description": "计划日期上界 YYYY-MM-DD（含）" },
                    "include_trashed": { "type": "boolean", "description": "是否包含回收站里的任务，默认 false" },
                    "limit": { "type": "integer", "description": "最多返回条数（1-200），默认 50" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "get_task",
            description: "读取单个任务详情及其关联笔记摘要（只读）。",
            input_schema: schema(
                json!({ "task_id": { "type": "string", "description": "任务 ID" } }),
                &["task_id"],
            ),
        },
        ToolDef {
            name: "list_notes",
            description: "列出未在回收站的笔记摘要（只读）；带 search 时按标题与正文搜索并返回片段。",
            input_schema: schema(
                json!({
                    "search": { "type": "string", "description": "可选：搜索标题与正文" },
                    "limit": { "type": "integer", "description": "最多返回条数（1-100），默认 20" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "get_note",
            description: "读取单篇笔记全文（Markdown）及其关联任务（只读）。",
            input_schema: schema(
                json!({ "note_id": { "type": "string", "description": "笔记 ID" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "get_note_outline",
            description: "读取一篇笔记的标题大纲（只读，§33）：按原文顺序返回各章节的 level（1-6，对应 Markdown 的 # 个数）与标题文字。要写 #h= 章节链接前先用它拿到准确的章节标题。",
            input_schema: schema(
                json!({ "note_id": { "type": "string", "description": "笔记 ID" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "get_plan",
            description: "查看计划日视图或周视图（只读）。date 缺省为今天。",
            input_schema: schema(
                json!({
                    "date": { "type": "string", "description": "任意一天 YYYY-MM-DD，缺省今天" },
                    "mode": { "type": "string", "enum": ["day", "week"], "description": "day 按日；week 所在自然周（默认）" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "get_review",
            description: "查看某段日期的回顾：已完成任务、新建笔记、待继续计划与摘要（只读）。默认最近七天。",
            input_schema: schema(
                json!({
                    "from": { "type": "string", "description": "起始日 YYYY-MM-DD（含），缺省为 to 往前 6 天" },
                    "to": { "type": "string", "description": "结束日 YYYY-MM-DD（含），缺省今天" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "create_task",
            description: "新建任务。标题 1-200 字；描述最多 2000 字；planned_date 可选（YYYY-MM-DD，缺省不安排）。",
            input_schema: schema(
                json!({
                    "title": { "type": "string", "description": "任务标题" },
                    "description": { "type": "string", "description": "可选描述" },
                    "planned_date": { "type": "string", "description": "可选计划日期 YYYY-MM-DD" }
                }),
                &["title"],
            ),
        },
        ToolDef {
            name: "update_task",
            description: "修改任务标题和/或描述（只改传入的字段）。",
            input_schema: schema(
                json!({
                    "task_id": { "type": "string", "description": "任务 ID" },
                    "title": { "type": "string", "description": "新的标题" },
                    "description": { "type": "string", "description": "新的描述" }
                }),
                &["task_id"],
            ),
        },
        ToolDef {
            name: "set_task_status",
            description: "完成（done = true）或重新打开（done = false）一个任务。",
            input_schema: schema(
                json!({
                    "task_id": { "type": "string", "description": "任务 ID" },
                    "done": { "type": "boolean", "description": "true 标记完成；false 重新打开" }
                }),
                &["task_id", "done"],
            ),
        },
        ToolDef {
            name: "set_task_date",
            description: "给任务改期（planned_date = YYYY-MM-DD）或取消安排（planned_date = null）；日期不变时不会改动任务。",
            input_schema: schema(
                json!({
                    "task_id": { "type": "string", "description": "任务 ID" },
                    "planned_date": { "type": ["string", "null"], "description": "YYYY-MM-DD 或 null" }
                }),
                &["task_id", "planned_date"],
            ),
        },
        ToolDef {
            name: "create_note",
            description: "新建笔记；可选 link_task_id 表示从该任务新建笔记并关联（同一事务）。",
            input_schema: schema(
                json!({
                    "title": { "type": "string", "description": "标题（可为空）" },
                    "body": { "type": "string", "description": "Markdown 正文" },
                    "link_task_id": { "type": "string", "description": "可选：关联到一个未在回收站的任务" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "update_note",
            description: "修改笔记标题和/或正文（只改传入的字段）。",
            input_schema: schema(
                json!({
                    "note_id": { "type": "string", "description": "笔记 ID" },
                    "title": { "type": "string", "description": "新的标题" },
                    "body": { "type": "string", "description": "新的 Markdown 正文" }
                }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "link_task_note",
            description: "关联一个任务与一篇笔记（已关联时保持一条关系，不报错）。",
            input_schema: schema(
                json!({
                    "task_id": { "type": "string" },
                    "note_id": { "type": "string" }
                }),
                &["task_id", "note_id"],
            ),
        },
        ToolDef {
            name: "unlink_task_note",
            description: "解除任务与笔记的关联（只删关系，不删对象）。",
            input_schema: schema(
                json!({
                    "task_id": { "type": "string" },
                    "note_id": { "type": "string" }
                }),
                &["task_id", "note_id"],
            ),
        },
        ToolDef {
            name: "create_task_linked",
            description: "从一篇笔记新建任务并关联，计划日期可选（YYYY-MM-DD）。",
            input_schema: schema(
                json!({
                    "note_id": { "type": "string", "description": "来源笔记 ID" },
                    "title": { "type": "string", "description": "新任务标题" },
                    "planned_date": { "type": "string", "description": "可选计划日期 YYYY-MM-DD" }
                }),
                &["note_id", "title"],
            ),
        },
        ToolDef {
            name: "restore_task",
            description: "把任务从回收站恢复（清空删除标记与时间）。",
            input_schema: schema(
                json!({ "task_id": { "type": "string" } }),
                &["task_id"],
            ),
        },
        ToolDef {
            name: "restore_note",
            description: "把笔记从回收站恢复（清空删除标记与时间）。",
            input_schema: schema(
                json!({ "note_id": { "type": "string" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "trash_task",
            description: "把任务移入回收站（高风险：需要用户在确认卡片中允许后才会执行；关联与笔记不会被删除）。",
            input_schema: schema(
                json!({ "task_id": { "type": "string" } }),
                &["task_id"],
            ),
        },
        ToolDef {
            name: "trash_note",
            description: "把笔记移入回收站（高风险：需要用户在确认卡片中允许后才会执行；关联与任务不会被删除）。",
            input_schema: schema(
                json!({ "note_id": { "type": "string" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "purge_task",
            description: "永久删除回收站里的任务及其关联（高风险：需要用户确认；不可恢复，笔记保留）。",
            input_schema: schema(
                json!({ "task_id": { "type": "string" } }),
                &["task_id"],
            ),
        },
        ToolDef {
            name: "purge_note",
            description: "永久删除回收站里的笔记及其关联（高风险：需要用户确认；不可恢复，任务保留）。",
            input_schema: schema(
                json!({ "note_id": { "type": "string" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "list_note_revisions",
            description: "查看一篇未在回收站笔记的历史版本列表（只读）。每次保存会自动把旧内容留作历史版本；返回按时间倒序的摘要（不含正文）。",
            input_schema: schema(
                json!({ "note_id": { "type": "string", "description": "笔记 ID" } }),
                &["note_id"],
            ),
        },
        ToolDef {
            name: "get_note_revision",
            description: "读取某个历史版本的完整标题与正文（只读）。先用 list_note_revisions 取得 revision_id。",
            input_schema: schema(
                json!({
                    "note_id": { "type": "string", "description": "笔记 ID" },
                    "revision_id": { "type": "string", "description": "历史版本 ID" }
                }),
                &["note_id", "revision_id"],
            ),
        },
        ToolDef {
            name: "restore_note_revision",
            description: "把笔记恢复到某个历史版本；恢复前的当前内容会自动保存为新的历史版本，可再次恢复回来。",
            input_schema: schema(
                json!({
                    "note_id": { "type": "string", "description": "笔记 ID" },
                    "revision_id": { "type": "string", "description": "要恢复的历史版本 ID" }
                }),
                &["note_id", "revision_id"],
            ),
        },
        ToolDef {
            name: "web_search",
            description: "联网搜索网页（只读，免密钥）：返回标题、链接与摘要（最多 10 条，默认 5 条）。适合查询最新信息、新闻、天气、资料线索；需要正文细节时再用 web_fetch 打开具体链接。",
            input_schema: schema(
                json!({
                    "query": { "type": "string", "description": "搜索关键词（最多 300 字）" },
                    "count": { "type": "integer", "description": "返回条数（1-10），默认 5" }
                }),
                &["query"],
            ),
        },
        ToolDef {
            name: "web_fetch",
            description: "读取公开网页的正文（只读）：把 HTML 转为纯文本并返回标题、最终地址与正文节选（默认最多 8000 字，可设 max_chars 至 20000）。只能访问公网 http/https（80/443 端口），不能访问本机或内网地址；需脚本渲染的页面请改用 browser_* 工具。",
            input_schema: schema(
                json!({
                    "url": { "type": "string", "description": "http 或 https 网页地址" },
                    "max_chars": { "type": "integer", "description": "最多返回的正文字符数（500-20000），默认 8000" }
                }),
                &["url"],
            ),
        },
        ToolDef {
            name: "browser_navigate",
            description: "在助手专用的本机浏览器（Microsoft Edge / Google Chrome）中打开一个 http/https 网页，返回标题、最终地址与正文节选。首次调用会在后台启动专用浏览器窗口（独立配置目录，看不到用户日常浏览器的登录态与标签页）；之后用 browser_snapshot 查看页面文字与带编号的元素。",
            input_schema: schema(
                json!({ "url": { "type": "string", "description": "要打开的 http/https 网页地址" } }),
                &["url"],
            ),
        },
        ToolDef {
            name: "browser_snapshot",
            description: "查看助手浏览器当前页面的标题、地址、正文节选与可见交互元素列表（带编号，格式如 [3] link \"名称\" -> 链接 / [4] input:text \"占位\"）。点击或输入前必须先调用它取得最新编号。",
            input_schema: schema(json!({}), &[]),
        },
        ToolDef {
            name: "browser_click",
            description: "点击助手浏览器当前页面中指定编号的元素（编号来自最近一次 browser_snapshot），并等待页面稳定。",
            input_schema: schema(
                json!({ "index": { "type": "integer", "description": "browser_snapshot 返回的元素编号（从 1 开始）" } }),
                &["index"],
            ),
        },
        ToolDef {
            name: "browser_type",
            description: "在助手浏览器当前页面中指定编号的输入框 / 文本域里填写文字；submit=true 时提交（触发表单提交或回车），常用于搜索框。",
            input_schema: schema(
                json!({
                    "index": { "type": "integer", "description": "browser_snapshot 返回的输入框编号（从 1 开始）" },
                    "text": { "type": "string", "description": "要填写的文字（最多 2000 字）" },
                    "submit": { "type": "boolean", "description": "填写后是否提交，默认 false" }
                }),
                &["index", "text"],
            ),
        },
        ToolDef {
            name: "browser_scroll",
            description: "在助手浏览器当前页面中向上或向下滚动若干页，返回滚动位置与页面总高度。",
            input_schema: schema(
                json!({
                    "direction": { "type": "string", "enum": ["up", "down"], "description": "滚动方向" },
                    "pages": { "type": "integer", "description": "滚动页数（1-5），默认 1" }
                }),
                &["direction"],
            ),
        },
        ToolDef {
            name: "browser_close",
            description: "关闭助手启动的专用浏览器窗口（只关闭助手自己启动的实例，不影响用户日常浏览器）。操作完成或用户要求时调用。",
            input_schema: schema(json!({}), &[]),
        },
    ]
}

/// 工具分组："web"（联网检索 / 网页读取）、"browser"（本机浏览器）、""（本机任务与笔记）。
fn tool_group(name: &str) -> &'static str {
    if name == "web_search" || name == "web_fetch" {
        "web"
    } else if name.starts_with("browser_") {
        "browser"
    } else {
        ""
    }
}

/// 根据设置开关过滤后的工具清单（供助手工具网关、MCP tools/list 使用）。
pub fn visible_tool_defs(state: &AppState) -> Vec<ToolDef> {
    let web = crate::agent::web_tools_enabled(state);
    let browser = crate::agent::browser_tools_enabled(state);
    tool_defs()
        .into_iter()
        .filter(|def| match tool_group(def.name) {
            "web" => web,
            "browser" => browser,
            _ => true,
        })
        .collect()
}

// ---------- 参数解析 ----------

fn arg_str(args: &Value, key: &str) -> Result<String, ToolError> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
        Some(Value::String(_)) => Err(ToolError::new(format!("参数 {key} 不能为空"))),
        Some(_) => Err(ToolError::new(format!("参数 {key} 必须是字符串"))),
        None => Err(ToolError::new(format!("缺少参数 {key}"))),
    }
}

fn arg_opt_str(args: &Value, key: &str) -> Result<Option<String>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(ToolError::new(format!("参数 {key} 必须是字符串"))),
    }
}

fn arg_opt_id(args: &Value, key: &str) -> Result<Option<String>, ToolError> {
    match arg_opt_str(args, key)? {
        Some(s) if s.trim().is_empty() => Err(ToolError::new(format!("参数 {key} 不能为空"))),
        other => Ok(other),
    }
}

fn arg_bool(args: &Value, key: &str) -> Result<bool, ToolError> {
    match args.get(key) {
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ToolError::new(format!("参数 {key} 必须是布尔值"))),
        None => Err(ToolError::new(format!("缺少参数 {key}"))),
    }
}

fn arg_opt_bool(args: &Value, key: &str) -> Result<bool, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ToolError::new(format!("参数 {key} 必须是布尔值"))),
    }
}

fn parse_iso_date(raw: &str, key: &str) -> Result<NaiveDate, ToolError> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| ToolError::new(format!("参数 {key} 的日期格式应为 YYYY-MM-DD：{raw}")))
}

fn arg_opt_date(args: &Value, key: &str) -> Result<Option<NaiveDate>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(parse_iso_date(s, key)?)),
        Some(_) => Err(ToolError::new(format!(
            "参数 {key} 必须是 YYYY-MM-DD 字符串"
        ))),
    }
}

fn arg_limit(args: &Value, default: usize, max: usize) -> usize {
    args.get("limit")
        .and_then(Value::as_u64)
        .map(|n| usize::try_from(n).unwrap_or(max))
        .unwrap_or(default)
        .clamp(1, max)
}

fn iso(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

fn to_value<T: Serialize>(value: &T) -> Result<Value, ToolError> {
    serde_json::to_value(value).map_err(|e| ToolError::new(format!("结果序列化失败：{e}")))
}

// ---------- 共享访问 ----------

pub fn db_meta_get(state: &AppState, key: &str) -> Result<Option<String>, IpcError> {
    let db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    db.meta_get(key).map_err(IpcError::from)
}

pub fn db_meta_set(state: &AppState, key: &str, value: &str) -> Result<(), IpcError> {
    let mut db = state
        .db
        .lock()
        .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
    db.meta_set(key, value).map_err(IpcError::from)
}

pub fn emit_workspace_changed(app: &AppHandle) {
    let _ = app.emit("workspace-changed", ());
}

fn with_write<T>(
    app: &AppHandle,
    f: impl FnOnce(&mut Db, &str) -> Result<(T, bool), StorageError>,
) -> Result<T, ToolError> {
    let state = app.state::<AppState>();
    let now = SystemClock.stamp();
    let (out, dirty) = {
        let mut db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        let (out, dirty) = f(&mut db, &now).map_err(|e| ToolError::from(IpcError::from(e)))?;
        if dirty {
            let workspace = db
                .load_workspace()
                .map_err(|e| ToolError::from(IpcError::from(e)))?;
            let mut snapshot = state
                .snapshot
                .write()
                .map_err(|_| ToolError::new("数据快照暂不可用"))?;
            *snapshot = workspace;
        }
        (out, dirty)
    };
    if dirty {
        emit_workspace_changed(app);
    }
    Ok(out)
}

// ---------- 高危操作确认 ----------

fn confirm_action(
    app: &AppHandle,
    source: &str,
    tool: &str,
    title: String,
    detail: &str,
) -> Result<(), ToolError> {
    let state = app.state::<AppState>();
    let id = format!(
        "cf-{}",
        state.next_confirm_id.fetch_add(1, Ordering::SeqCst)
    );
    let (tx, rx) = mpsc::channel::<bool>();
    let info = ConfirmationInfo {
        id: id.clone(),
        source: source.to_string(),
        tool: tool.to_string(),
        title,
        detail: detail.to_string(),
        created_at: SystemClock.stamp(),
    };
    {
        let mut map = state
            .pending_confirmations
            .lock()
            .map_err(|_| ToolError::new("确认队列暂不可用"))?;
        map.insert(
            id.clone(),
            PendingConfirmation {
                info: info.clone(),
                sender: tx,
            },
        );
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("agent-confirmation", info);
    let approved = matches!(rx.recv_timeout(Duration::from_secs(180)), Ok(true));
    if let Ok(mut map) = state.pending_confirmations.lock() {
        map.remove(&id);
    }
    let _ = app.emit("agent-confirmation-closed", id);
    if approved {
        Ok(())
    } else {
        Err(ToolError::new("用户拒绝了该操作（或确认超时），未执行"))
    }
}

/// 记录用户对确认卡片的决定（允许 / 拒绝），唤醒等待中的工具调用线程。
pub fn resolve_confirmation(state: &AppState, id: &str, approved: bool) -> Result<(), IpcError> {
    let pending = state
        .pending_confirmations
        .lock()
        .map_err(|_| IpcError::storage("确认队列暂不可用"))?
        .remove(id);
    match pending {
        Some(entry) => {
            let _ = entry.sender.send(approved);
            Ok(())
        }
        None => Err(IpcError {
            code: "not_found",
            message: "确认请求不存在或已处理".to_string(),
            field: None,
            rule: None,
        }),
    }
}

pub fn list_pending_confirmations(state: &AppState) -> Vec<ConfirmationInfo> {
    state
        .pending_confirmations
        .lock()
        .map(|map| map.values().map(|entry| entry.info.clone()).collect())
        .unwrap_or_default()
}

// ---------- 读工具 ----------

fn read_today(app: &AppHandle) -> Result<Value, ToolError> {
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    to_value(&view_today(&snapshot, &SystemClock))
}

/// 工作区概览（第四批 §27）：口径在 chronote-core 的 `views::overview`，一次调用替代 3~5 次。
fn read_workspace_overview(app: &AppHandle) -> Result<Value, ToolError> {
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    to_value(&workspace_overview(&snapshot, &SystemClock))
}

fn list_tasks(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let status = arg_opt_str(args, "status")?.unwrap_or_else(|| "todo".to_string());
    if !matches!(status.as_str(), "todo" | "done" | "all") {
        return Err(ToolError::new("参数 status 只能是 todo、done 或 all"));
    }
    let search = arg_opt_str(args, "search")?
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let planned_from = arg_opt_date(args, "planned_from")?;
    let planned_to = arg_opt_date(args, "planned_to")?;
    let include_trashed = arg_opt_bool(args, "include_trashed")?;
    let limit = arg_limit(args, 50, 200);
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    let mut matched: Vec<&chronote_core::task::Task> = snapshot
        .tasks
        .iter()
        .filter(|t| include_trashed || t.deleted_at.is_none())
        .filter(|t| match status.as_str() {
            "todo" => t.status == chronote_core::task::TaskStatus::Todo,
            "done" => t.status == chronote_core::task::TaskStatus::Done,
            _ => true,
        })
        .filter(|t| {
            if planned_from.is_none() && planned_to.is_none() {
                return true;
            }
            match t.planned_date {
                Some(d) => {
                    planned_from.is_none_or(|from| d >= from) && planned_to.is_none_or(|to| d <= to)
                }
                None => false,
            }
        })
        .filter(|t| {
            if search.is_empty() {
                return true;
            }
            t.title.to_lowercase().contains(&search)
                || t.description.to_lowercase().contains(&search)
        })
        .collect();
    matched.sort_by(|a, b| {
        (
            a.planned_date.is_none(),
            a.planned_date,
            a.created_at.as_str(),
            a.id.as_str(),
        )
            .cmp(&(
                b.planned_date.is_none(),
                b.planned_date,
                b.created_at.as_str(),
                b.id.as_str(),
            ))
    });
    let total = matched.len();
    let shown: Vec<&chronote_core::task::Task> = matched.into_iter().take(limit).collect();
    Ok(json!({
        "total": total,
        "returned": shown.len(),
        "tasks": to_value(&shown)?
    }))
}

fn get_task(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    let task = snapshot
        .tasks
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| ToolError::new(format!("任务不存在：{id}")))?;
    let linked_ids: Vec<&str> = snapshot
        .links
        .iter()
        .filter(|l| l.task_id == id)
        .map(|l| l.note_id.as_str())
        .collect();
    let notes: Vec<&chronote_core::note::NoteSummary> = snapshot
        .notes
        .iter()
        .filter(|n| linked_ids.contains(&n.id.as_str()))
        .collect();
    Ok(json!({
        "task": to_value(task)?,
        "linked_notes": to_value(&notes)?
    }))
}

fn list_notes(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let search = arg_opt_str(args, "search")?
        .unwrap_or_default()
        .trim()
        .to_string();
    let limit = arg_limit(args, 20, 100);
    if !search.is_empty() {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        let (total, shown) = db
            .search_notes_limited(&search, limit)
            .map_err(|e| ToolError::from(IpcError::from(e)))?;
        return Ok(json!({
            "total": total,
            "returned": shown.len(),
            "notes": to_value(&shown)?
        }));
    }
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
    let excerpts: HashMap<String, String> = db
        .list_note_excerpts()
        .map_err(|e| ToolError::from(IpcError::from(e)))?
        .into_iter()
        .collect();
    // 行在快照读锁内组装完：live_notes 借着快照给引用、不克隆摘要（§35）；DB 锁持到快照读取结束
    let (total, rows): (usize, Vec<NoteListRow>) = {
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        let ordered = live_notes(&snapshot);
        let total = ordered.len();
        let rows = ordered
            .iter()
            .take(limit)
            .map(|note| {
                NoteListRow::from_parts(note, excerpts.get(&note.id).cloned().unwrap_or_default())
            })
            .collect();
        (total, rows)
    };
    drop(db);
    Ok(json!({
        "total": total,
        "returned": rows.len(),
        "notes": to_value(&rows)?
    }))
}

fn get_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let note = {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        match db
            .get_note(&id)
            .map_err(|e| ToolError::from(IpcError::from(e)))?
        {
            Some(n) if !n.is_trashed() => n,
            _ => return Err(ToolError::new(format!("笔记不存在或已移入回收站：{id}"))),
        }
    };
    let linked_tasks: Vec<chronote_core::task::Task> = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        let task_ids: Vec<&str> = snapshot
            .links
            .iter()
            .filter(|l| l.note_id == id)
            .map(|l| l.task_id.as_str())
            .collect();
        snapshot
            .tasks
            .iter()
            .filter(|t| task_ids.contains(&t.id.as_str()))
            .cloned()
            .collect()
    };
    Ok(json!({
        "note": to_value(&note)?,
        "linked_tasks": to_value(&linked_tasks)?
    }))
}

fn get_note_outline(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let note = {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        match db
            .get_note(&id)
            .map_err(|e| ToolError::from(IpcError::from(e)))?
        {
            Some(n) if !n.is_trashed() => n,
            _ => return Err(ToolError::new(format!("笔记不存在或已移入回收站：{id}"))),
        }
    };
    let headings = chronote_markdown::outline(&note.body);
    Ok(json!({
        "note_id": id,
        "title": note.title,
        "headings": to_value(&headings)?,
    }))
}

fn get_plan(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let date = arg_opt_date(args, "date")?.unwrap_or_else(|| SystemClock.today_local());
    let mode = arg_opt_str(args, "mode")?.unwrap_or_else(|| "week".to_string());
    if !matches!(mode.as_str(), "day" | "week") {
        return Err(ToolError::new("参数 mode 只能是 day 或 week"));
    }
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    let plan = if mode == "day" {
        to_value(&view_plan_day(&snapshot, date))?
    } else {
        to_value(&view_plan_week(&snapshot, date))?
    };
    Ok(json!({ "date": iso(date), "mode": mode, "plan": plan }))
}

fn get_review(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let today = SystemClock.today_local();
    let to = arg_opt_date(args, "to")?.unwrap_or(today);
    let from = arg_opt_date(args, "from")?.unwrap_or(to - chrono::Duration::days(6));
    if from > to {
        return Err(ToolError::new("参数 from 不能晚于 to"));
    }
    let state = app.state::<AppState>();
    let snapshot = state
        .snapshot
        .read()
        .map_err(|_| ToolError::new("数据快照暂不可用"))?;
    to_value(&view_review(&snapshot, from, to, &SystemClock))
}

// ---------- 写工具 ----------

fn create_task(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let input = NewTask {
        title: arg_str(args, "title")?,
        description: arg_opt_str(args, "description")?.unwrap_or_default(),
        planned_date: arg_opt_date(args, "planned_date")?,
    };
    let task = with_write(app, |db, now| Ok((db.create_task(&input, now)?, true)))?;
    to_value(&task)
}

fn update_task(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let existing = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        match snapshot.tasks.iter().find(|t| t.id == id) {
            Some(t) if t.deleted_at.is_none() => (t.title.clone(), t.description.clone()),
            _ => return Err(ToolError::new(format!("任务不存在或已移入回收站：{id}"))),
        }
    };
    let title = arg_opt_str(args, "title")?.unwrap_or(existing.0);
    let description = arg_opt_str(args, "description")?.unwrap_or(existing.1);
    let task = with_write(app, |db, now| {
        let outcome = db.update_task_outcome(&id, &title, &description, now)?;
        Ok((outcome.task, outcome.changed))
    })?;
    to_value(&task)
}

fn set_task_status(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let done = arg_bool(args, "done")?;
    let task = with_write(app, |db, now| {
        let outcome = db.set_task_status_outcome(&id, done, now)?;
        Ok((outcome.task, outcome.changed))
    })?;
    to_value(&task)
}

fn set_task_date(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let date = match args.get("planned_date") {
        None => {
            return Err(ToolError::new(
                "缺少参数 planned_date（传 YYYY-MM-DD 改期，传 null 取消安排）",
            ))
        }
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(parse_iso_date(s, "planned_date")?),
        Some(_) => {
            return Err(ToolError::new(
                "参数 planned_date 必须是 YYYY-MM-DD 字符串或 null",
            ))
        }
    };
    let task = with_write(app, |db, now| {
        let outcome = db.set_task_date_outcome(&id, date, now)?;
        Ok((outcome.task, outcome.changed))
    })?;
    to_value(&task)
}

fn create_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let title = arg_opt_str(args, "title")?.unwrap_or_default();
    let body = arg_opt_str(args, "body")?.unwrap_or_default();
    let link_task_id = arg_opt_id(args, "link_task_id")?;
    let note = with_write(app, |db, now| match link_task_id.as_deref() {
        Some(task_id) => Ok((
            db.create_note_linked(task_id, &title, &body, now, None)?
                .note,
            true,
        )),
        None => Ok((db.create_note(&title, &body, now)?, true)),
    })?;
    to_value(&note)
}

fn update_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let existing = {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        match db
            .get_note(&id)
            .map_err(|e| ToolError::from(IpcError::from(e)))?
        {
            Some(n) if !n.is_trashed() => (n.title, n.body),
            _ => return Err(ToolError::new(format!("笔记不存在或已移入回收站：{id}"))),
        }
    };
    let title = arg_opt_str(args, "title")?.unwrap_or(existing.0);
    let body = arg_opt_str(args, "body")?.unwrap_or(existing.1);
    let note = with_write(app, |db, now| {
        let outcome = db.update_note(&id, &title, &body, now)?;
        Ok((outcome.note, outcome.changed))
    })?;
    to_value(&note)
}

fn link_task_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let task_id = arg_str(args, "task_id")?;
    let note_id = arg_str(args, "note_id")?;
    let outcome = with_write(app, |db, now| {
        let outcome = db.link(&task_id, &note_id, now)?;
        let changed = outcome == chronote_storage::LinkOutcome::Linked;
        Ok((outcome, changed))
    })?;
    Ok(json!({ "outcome": to_value(&outcome)? }))
}

fn unlink_task_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let task_id = arg_str(args, "task_id")?;
    let note_id = arg_str(args, "note_id")?;
    let removed = with_write(app, |db, _now| {
        let removed = db.unlink(&task_id, &note_id)?;
        Ok((removed, removed))
    })?;
    Ok(json!({ "removed": removed }))
}

fn create_task_linked(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let note_id = arg_str(args, "note_id")?;
    let title = arg_str(args, "title")?;
    let planned_date = arg_opt_date(args, "planned_date")?;
    let task = with_write(app, |db, now| {
        Ok((
            db.create_task_linked(&note_id, &title, planned_date, now)?
                .task,
            true,
        ))
    })?;
    to_value(&task)
}

fn restore_task(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let task = with_write(app, |db, _now| {
        let outcome = db.restore_task_outcome(&id)?;
        Ok((outcome.task, outcome.changed))
    })?;
    to_value(&task)
}

fn restore_note(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let note = with_write(app, |db, _now| Ok((db.restore_note(&id)?, true)))?;
    to_value(&note)
}

fn list_note_revisions(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let note_id = arg_str(args, "note_id")?;
    let revisions = {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        db.list_note_revisions(&note_id)
            .map_err(|e| ToolError::from(IpcError::from(e)))?
    };
    let total = revisions.len();
    Ok(json!({
        "note_id": note_id,
        "total": total,
        "revisions": to_value(&revisions)?,
    }))
}

fn get_note_revision(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let note_id = arg_str(args, "note_id")?;
    let revision_id = arg_str(args, "revision_id")?;
    let revision = {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| ToolError::new("数据库连接暂不可用"))?;
        db.get_note_revision(&note_id, &revision_id)
            .map_err(|e| ToolError::from(IpcError::from(e)))?
    };
    to_value(&revision)
}

fn restore_note_revision(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let note_id = arg_str(args, "note_id")?;
    let revision_id = arg_str(args, "revision_id")?;
    let note = with_write(app, |db, now| {
        let outcome = db.restore_note_revision(&note_id, &revision_id, now)?;
        Ok((outcome.note, outcome.changed))
    })?;
    to_value(&note)
}

// ---------- 高风险工具（确认后执行） ----------

fn trash_task(app: &AppHandle, args: &Value, source: &str) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let title = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        match snapshot.tasks.iter().find(|t| t.id == id) {
            None => return Err(ToolError::new(format!("任务不存在：{id}"))),
            Some(t) if t.deleted_at.is_some() => {
                return Err(ToolError::new("该任务已经在回收站里"))
            }
            Some(t) => t.title.clone(),
        }
    };
    confirm_action(
        app,
        source,
        "trash_task",
        format!("将任务「{title}」移入回收站"),
        "任务会从工作区隐藏，关联笔记不会被删除；之后可以在 设置 → 回收站 恢复。",
    )?;
    let task = with_write(app, |db, now| {
        let outcome = db.trash_task_outcome(&id, now)?;
        Ok((outcome.task, outcome.changed))
    })?;
    to_value(&task)
}

fn trash_note(app: &AppHandle, args: &Value, source: &str) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let title = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        match snapshot.notes.iter().find(|n| n.id == id) {
            None => return Err(ToolError::new(format!("笔记不存在：{id}"))),
            Some(n) if n.deleted_at.is_some() => {
                return Err(ToolError::new("该笔记已经在回收站里"))
            }
            Some(n) => n.display_title().to_string(),
        }
    };
    confirm_action(
        app,
        source,
        "trash_note",
        format!("将笔记「{title}」移入回收站"),
        "笔记会从列表隐藏，关联任务不会被删除；之后可以在 设置 → 回收站 恢复。",
    )?;
    let note = with_write(app, |db, now| Ok((db.trash_note(&id, now)?, true)))?;
    to_value(&note)
}

fn purge_task(app: &AppHandle, args: &Value, source: &str) -> Result<Value, ToolError> {
    let id = arg_str(args, "task_id")?;
    let title = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        match snapshot.tasks.iter().find(|t| t.id == id) {
            None => return Err(ToolError::new(format!("任务不存在：{id}"))),
            Some(t) if t.deleted_at.is_none() => {
                return Err(ToolError::new("只能永久删除回收站里的任务；请先移入回收站"))
            }
            Some(t) => t.title.clone(),
        }
    };
    confirm_action(
        app,
        source,
        "purge_task",
        format!("永久删除回收站里的任务「{title}」"),
        "此操作不可恢复：会删除这个任务及它与笔记的关联；笔记本身保留。",
    )?;
    with_write(app, |db, _now| {
        db.purge_task(&id)?;
        Ok(((), true))
    })?;
    Ok(json!({ "purged": true, "task_id": id }))
}

fn purge_note(app: &AppHandle, args: &Value, source: &str) -> Result<Value, ToolError> {
    let id = arg_str(args, "note_id")?;
    let title = {
        let state = app.state::<AppState>();
        let snapshot = state
            .snapshot
            .read()
            .map_err(|_| ToolError::new("数据快照暂不可用"))?;
        match snapshot.notes.iter().find(|n| n.id == id) {
            None => return Err(ToolError::new(format!("笔记不存在：{id}"))),
            Some(n) if n.deleted_at.is_none() => {
                return Err(ToolError::new("只能永久删除回收站里的笔记；请先移入回收站"))
            }
            Some(n) => n.display_title().to_string(),
        }
    };
    confirm_action(
        app,
        source,
        "purge_note",
        format!("永久删除回收站里的笔记「{title}」"),
        "此操作不可恢复：会删除这篇笔记及它与任务的关联；任务本身保留。",
    )?;
    with_write(app, |db, _now| {
        db.purge_note(&id)?;
        Ok(((), true))
    })?;
    Ok(json!({ "purged": true, "note_id": id }))
}

// ---------- 联网与浏览器工具（S13） ----------

fn web_search(_app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let query = arg_str(args, "query")?;
    let count = args
        .get("count")
        .and_then(Value::as_u64)
        .map(|n| usize::try_from(n).unwrap_or(10))
        .unwrap_or(5)
        .clamp(1, 10);
    crate::web::web_search(&query, Some(count)).map_err(ToolError::new)
}

fn web_fetch(_app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let url = arg_str(args, "url")?;
    let max_chars = args
        .get("max_chars")
        .and_then(Value::as_u64)
        .map(|n| usize::try_from(n).unwrap_or(8000));
    crate::web::web_fetch(&url, max_chars).map_err(ToolError::new)
}

fn browser_navigate(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let url = arg_str(args, "url")?;
    crate::web::browser_navigate(app, &url).map_err(ToolError::new)
}

fn browser_snapshot(app: &AppHandle, _args: &Value) -> Result<Value, ToolError> {
    crate::web::browser_snapshot(app).map_err(ToolError::new)
}

fn browser_click(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let index = arg_index(args, "index")?;
    crate::web::browser_click(app, index).map_err(ToolError::new)
}

fn browser_type(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let index = arg_index(args, "index")?;
    let text = match args.get("text") {
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(ToolError::new("参数 text 必须是字符串")),
        None => return Err(ToolError::new("缺少参数 text")),
    };
    let submit = arg_opt_bool(args, "submit")?;
    crate::web::browser_type(app, index, &text, submit).map_err(ToolError::new)
}

fn browser_scroll(app: &AppHandle, args: &Value) -> Result<Value, ToolError> {
    let direction = arg_str(args, "direction")?;
    let pages = args
        .get("pages")
        .and_then(Value::as_u64)
        .map(|n| usize::try_from(n).unwrap_or(5));
    crate::web::browser_scroll(app, &direction, pages).map_err(ToolError::new)
}

fn browser_close(app: &AppHandle, _args: &Value) -> Result<Value, ToolError> {
    let closed = crate::web::close_browser(app).map_err(ToolError::new)?;
    Ok(json!({
        "closed": closed,
        "note": if closed { "助手浏览器已关闭" } else { "当前没有由助手启动的浏览器" },
    }))
}

fn arg_index(args: &Value, key: &str) -> Result<u64, ToolError> {
    match args.get(key) {
        Some(Value::Number(n)) => n
            .as_u64()
            .ok_or_else(|| ToolError::new(format!("参数 {key} 必须是非负整数"))),
        Some(_) => Err(ToolError::new(format!("参数 {key} 必须是整数"))),
        None => Err(ToolError::new(format!("缺少参数 {key}"))),
    }
}

// ---------- 入口 ----------

/// 只读工具（供助手进程动态工具注册时标注 read-only；不改变确认与写入语义）。
pub fn is_read_only(name: &str) -> bool {
    matches!(
        name,
        "get_today"
            | "workspace_overview"
            | "list_tasks"
            | "get_task"
            | "list_notes"
            | "get_note"
            | "get_note_outline"
            | "list_note_revisions"
            | "get_note_revision"
            | "get_plan"
            | "get_review"
            | "web_search"
            | "web_fetch"
    )
}

/// 执行一个工具。`source` 是 `"assistant"` 或 `"mcp"`，仅用于确认卡片上显示来源。
pub fn execute_tool(
    app: &AppHandle,
    name: &str,
    args: &Value,
    source: &str,
) -> Result<Value, ToolError> {
    let empty = json!({});
    let args = if args.is_null() { &empty } else { args };
    if !args.is_object() {
        return Err(ToolError::new("工具参数必须是 JSON 对象"));
    }
    let state = app.state::<AppState>();
    match tool_group(name) {
        "web" if !crate::agent::web_tools_enabled(&state) => {
            return Err(ToolError::new(
                "联网工具已在 设置 → 助手 中关闭；请让用户在设置里开启「联网搜索与网页读取」",
            ))
        }
        "browser" if !crate::agent::browser_tools_enabled(&state) => {
            return Err(ToolError::new(
                "浏览器工具已在 设置 → 助手 中关闭；请让用户在设置里开启「本机浏览器操作」",
            ))
        }
        _ => {}
    }
    match name {
        "get_today" => read_today(app),
        "workspace_overview" => read_workspace_overview(app),
        "list_tasks" => list_tasks(app, args),
        "get_task" => get_task(app, args),
        "list_notes" => list_notes(app, args),
        "get_note" => get_note(app, args),
        "get_note_outline" => get_note_outline(app, args),
        "get_plan" => get_plan(app, args),
        "get_review" => get_review(app, args),
        "create_task" => create_task(app, args),
        "update_task" => update_task(app, args),
        "set_task_status" => set_task_status(app, args),
        "set_task_date" => set_task_date(app, args),
        "create_note" => create_note(app, args),
        "update_note" => update_note(app, args),
        "list_note_revisions" => list_note_revisions(app, args),
        "get_note_revision" => get_note_revision(app, args),
        "restore_note_revision" => restore_note_revision(app, args),
        "web_search" => web_search(app, args),
        "web_fetch" => web_fetch(app, args),
        "browser_navigate" => browser_navigate(app, args),
        "browser_snapshot" => browser_snapshot(app, args),
        "browser_click" => browser_click(app, args),
        "browser_type" => browser_type(app, args),
        "browser_scroll" => browser_scroll(app, args),
        "browser_close" => browser_close(app, args),
        "link_task_note" => link_task_note(app, args),
        "unlink_task_note" => unlink_task_note(app, args),
        "create_task_linked" => create_task_linked(app, args),
        "restore_task" => restore_task(app, args),
        "restore_note" => restore_note(app, args),
        "trash_task" => trash_task(app, args, source),
        "trash_note" => trash_note(app, args, source),
        "purge_task" => purge_task(app, args, source),
        "purge_note" => purge_note(app, args, source),
        other => Err(ToolError::new(format!("未知工具：{other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn get_note_outline_is_a_read_only_tool() {
        assert!(is_read_only("get_note_outline"));
        assert!(!is_read_only("create_note"));
        assert!(!is_read_only("note_link_add"));
    }

    #[test]
    fn tool_defs_are_unique_with_object_schemas() {
        let defs = tool_defs();
        let names: HashSet<&str> = defs.iter().map(|d| d.name).collect();
        assert_eq!(names.len(), defs.len(), "工具名不得重复");
        assert_eq!(defs.len(), 35);
        for def in &defs {
            assert!(!def.description.is_empty(), "{} 缺少说明", def.name);
            assert_eq!(
                def.input_schema["type"], "object",
                "{} schema 必须是 object",
                def.name
            );
            assert!(
                def.input_schema["properties"].is_object(),
                "{} schema 缺少 properties",
                def.name
            );
        }
        for required in [
            "get_today",
            "list_tasks",
            "get_task",
            "list_notes",
            "get_note",
            "get_note_outline",
            "create_task",
            "update_task",
            "set_task_status",
            "set_task_date",
            "create_note",
            "update_note",
            "list_note_revisions",
            "get_note_revision",
            "restore_note_revision",
            "web_search",
            "web_fetch",
            "browser_navigate",
            "browser_snapshot",
            "browser_click",
            "browser_type",
            "browser_scroll",
            "browser_close",
            "link_task_note",
            "unlink_task_note",
            "create_task_linked",
            "restore_task",
            "restore_note",
            "trash_task",
            "trash_note",
            "purge_task",
            "purge_note",
        ] {
            assert!(names.contains(required), "缺少工具 {required}");
        }
    }

    #[test]
    fn arg_helpers_validate_types() {
        let args = json!({"title": "写报告", "done": true, "limit": 999});
        assert_eq!(arg_str(&args, "title").unwrap(), "写报告");
        assert!(arg_str(&args, "title_blank").is_err());
        assert!(arg_bool(&args, "done").unwrap());
        assert!(arg_bool(&args, "title").is_err());
        assert_eq!(arg_limit(&args, 50, 200), 200);
        assert_eq!(arg_limit(&json!({}), 50, 200), 50);
        assert_eq!(
            parse_iso_date("2026-12-20", "date").unwrap().to_string(),
            "2026-12-20"
        );
        assert!(parse_iso_date("2026-13-01", "date").is_err());
        assert!(arg_opt_id(&json!({"task_id": "  "}), "task_id").is_err());
        assert!(arg_opt_id(&json!({"task_id": null}), "task_id")
            .unwrap()
            .is_none());
    }
}
