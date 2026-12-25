//! 快速捕获（技术方案 §26.2）：全局热键 + 一个独立的小窗口——在任何一个应用里按下热键，
//! 写一句、回车，就记成今天的任务，不用切到主窗口。
//!
//! - 热键由 `tauri-plugin-global-shortcut` 注册，只在应用壳 Rust 侧使用（不引入插件的 JS API，
//!   能力清单不变）。开关存 `meta.capture_enabled`（缺省开），组合键存 `meta.capture_hotkey`
//!   （缺省 `Ctrl+Shift+Space`，设置里可改）。启动时注册；改设置时先注销旧的再注册新的；
//!   注册失败（多半是被别的程序占用）如实报告给设置窗口。
//! - 按下热键：窗口开着且有焦点就收起；开着但没有焦点（有草稿所以没自动收起，用户点去了别处）
//!   就把它叫回前台，草稿不丢。开关关着时不响应。
//! - 窗口标签 `capture`，与托盘菜单窗口同一套做法（`tray_menu.rs`）：首次使用才创建，放到异步任务里——
//!   热键事件的回调与主事件循环的其它回调一样，在里面同步建窗口会等自己、整个应用卡死。
//!   无边框、置顶、不进任务栏、不可缩放、初始隐藏。位置：鼠标所在显示器水平居中、靠上。
//! - 页面提交的任务走与主窗口相同的 `task_create`（`commands.rs`）：不是主窗口调用时它广播
//!   `workspace-changed`，主窗口据此刷新列表。
//!
//! 恢复向导期间（数据无法打开）不初始化本模块：没有登记运行态，热键不注册，命令一律不做任何事。
//! 界面在 `ui/src/capture/CaptureApp.tsx`，能力清单 `capabilities/capture.json` 只有事件监听。

use std::str::FromStr;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{
    Code, GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState,
};

use crate::error::IpcError;
use crate::state::AppState;

/// 窗口标签（能力清单 `capabilities/capture.json` 按它授权）。
pub const LABEL: &str = "capture";
/// 打开 / 叫回捕获窗的事件名（只发给捕获窗口）：页面据此复位状态并把焦点放回输入框。
pub const OPEN_EVENT: &str = "capture-open";
/// 缺省热键。
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";

const META_ENABLED: &str = "capture_enabled";
const META_HOTKEY: &str = "capture_hotkey";
/// 热键文本的长度上限：正常的组合键远短于此，超长的直接判为无效（不写进库）。
const MAX_HOTKEY_LEN: usize = 64;

/// 窗口尺寸（逻辑像素）。内容固定（一行输入框 + 一行提示），不随内容改变。
const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 84.0;
/// 窗口顶边与显示器工作区顶边的距离（逻辑像素）。
const TOP_GAP: f64 = 64.0;

/// 热键此刻的实际状态（serde 的 `state` 标签与前端 `CaptureHotkeyStatus` 一致）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum HotkeyStatus {
    /// 已注册生效
    Active,
    /// 开关关着（不注册、不响应）
    Off,
    /// 组合键无法解析，或不合本功能的约束
    Invalid { reason: String },
    /// 系统拒绝注册（多半是被别的程序占用）
    Taken { reason: String },
}

/// 快速捕获的设置与热键状态（命令 `capture_settings_get` / `capture_settings_set` 的返回）。
#[derive(Debug, Clone, Serialize)]
pub struct CaptureSettings {
    pub enabled: bool,
    /// 保存的是什么就返回什么（可能是无效的）。
    pub hotkey: String,
    pub status: HotkeyStatus,
}

/// 快速捕获的运行态。
#[derive(Default)]
pub struct CaptureState {
    inner: Mutex<CaptureInner>,
    /// 捕获窗口句柄（还没创建过为 None）。
    ///
    /// 不放进 `CaptureInner`：那个结构体是纯数据，单元测试要直接构造它；而持有窗口句柄的类型会把整套窗口
    /// 代码的析构函数拉进测试程序，测试程序随即因为缺少应用清单在启动时崩溃（见文末测试模块的说明）。
    window: Mutex<Option<WebviewWindow>>,
    /// 串行化「注销旧的、注册新的」：改设置、启动与更新安装失败后的恢复不会撞车。
    applying: Mutex<()>,
}

#[derive(Default)]
struct CaptureInner {
    /// 设置（启动时从 meta 读出，改设置时更新）。
    settings: Stored,
    /// 此刻已注册生效的热键文本；None = 没有注册任何热键。
    registered: Option<String>,
    /// 最近一次被系统拒绝注册的热键文本。
    failed: Option<String>,
    /// 页面已加载并调用过 `capture_ready`：此后显示不会露出空白。
    ready: bool,
    /// 用户此刻要它开着（尚未收起）。首次创建窗口的几百毫秒里也为 true。
    open: bool,
}

#[derive(Default)]
struct Stored {
    enabled: bool,
    hotkey: String,
}

fn lock(state: &CaptureState) -> MutexGuard<'_, CaptureInner> {
    // 锁只会因持锁线程 panic 而中毒；状态都是普通字段，中毒后继续用比让快速捕获从此打不开更稳妥。
    state
        .inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_window(state: &CaptureState) -> MutexGuard<'_, Option<WebviewWindow>> {
    state
        .window
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 捕获窗口句柄（还没创建过为 None）。
fn window(state: &CaptureState) -> Option<WebviewWindow> {
    lock_window(state).clone()
}

/// `meta.capture_enabled` 的读取口径：只有显式存了 `"0"` 才是关；缺省或其它值一律按开。
fn enabled_from_meta(raw: Option<&str>) -> bool {
    raw != Some("0")
}

/// 热键文本：没存过或是空白时用缺省值。原样返回、不在这里归一——合法与否由 `parse_hotkey` 判定。
fn hotkey_from_meta(raw: Option<&str>) -> String {
    raw.map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(DEFAULT_HOTKEY)
        .to_string()
}

fn load(db: &chronote_storage::Db) -> Result<Stored, chronote_storage::StorageError> {
    let enabled = enabled_from_meta(db.meta_get(META_ENABLED)?.as_deref());
    let hotkey = hotkey_from_meta(db.meta_get(META_HOTKEY)?.as_deref());
    Ok(Stored { enabled, hotkey })
}

/// 主键是不是修饰键本身。
fn is_modifier_code(code: Code) -> bool {
    matches!(
        code,
        Code::ControlLeft
            | Code::ControlRight
            | Code::ShiftLeft
            | Code::ShiftRight
            | Code::AltLeft
            | Code::AltRight
            | Code::MetaLeft
            | Code::MetaRight
    )
}

/// 解析热键文本，并加上本功能的约束：至少一个修饰键 + 一个非修饰键的主键。
///
/// 单个按键（如 `Space`）global-hotkey 也认，但注册成全局热键会让这个键在所有程序里都用不了，必须拒绝。
/// 解析是纯函数，不启动应用也能单测。
fn parse_hotkey(text: &str) -> Result<Shortcut, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("没有设置组合键".to_string());
    }
    let shortcut = Shortcut::from_str(text)
        .map_err(|_| format!("无法识别「{text}」：写成「修饰键 + 主键」，例如 Ctrl+Shift+K"))?;
    if shortcut.mods.is_empty() {
        return Err(format!(
            "「{text}」没有修饰键：全局热键至少要带 Ctrl / Alt / Shift / Super 之一，否则这个键在所有程序里都用不了"
        ));
    }
    if is_modifier_code(shortcut.key) {
        return Err(format!("「{text}」的主键不能是修饰键"));
    }
    Ok(shortcut)
}

/// 「被占用」的说明：`failed` 是系统拒绝注册的那个组合键。
fn taken_reason(failed: &str) -> String {
    format!("无法注册 {failed}：可能已被其它程序占用，请换一个组合键")
}

/// 按运行态推出热键状态。
fn status_of(inner: &CaptureInner) -> HotkeyStatus {
    if !inner.settings.enabled {
        return HotkeyStatus::Off;
    }
    match parse_hotkey(&inner.settings.hotkey) {
        Err(reason) => HotkeyStatus::Invalid { reason },
        Ok(_) => {
            if inner.registered.as_deref() == Some(inner.settings.hotkey.as_str()) {
                HotkeyStatus::Active
            } else {
                // 走到这里说明系统拒绝了注册（`apply` 没能把它记成已注册）。
                let failed = inner
                    .failed
                    .clone()
                    .unwrap_or_else(|| inner.settings.hotkey.clone());
                HotkeyStatus::Taken {
                    reason: taken_reason(&failed),
                }
            }
        }
    }
}

fn settings_of(inner: &CaptureInner) -> CaptureSettings {
    CaptureSettings {
        enabled: inner.settings.enabled,
        hotkey: inner.settings.hotkey.clone(),
        status: status_of(inner),
    }
}

/// 启动时调用：读出设置、登记运行态、注册热键。读设置失败时只记日志，快速捕获整体不可用，
/// 不影响主流程。
pub fn init(app: &AppHandle) {
    let state = app.state::<AppState>();
    let stored = {
        let db = match state.db.lock() {
            Ok(db) => db,
            Err(_) => {
                crate::logging::error("数据库连接暂不可用，未注册快速捕获热键");
                return;
            }
        };
        match load(&db) {
            Ok(stored) => stored,
            Err(error) => {
                crate::logging::error(&format!("读取快速捕获设置失败，未注册热键：{error}"));
                return;
            }
        }
    };
    app.manage(CaptureState {
        inner: Mutex::new(CaptureInner {
            settings: stored,
            ..CaptureInner::default()
        }),
        window: Mutex::new(None),
        applying: Mutex::new(()),
    });
    let status = apply(app);
    if let HotkeyStatus::Taken { reason } | HotkeyStatus::Invalid { reason } = &status {
        crate::logging::warn(&format!("快速捕获热键未生效：{reason}"));
    }
}

/// `apply` 的结果：新的热键是关着、无效、注册成功，还是被系统拒绝（带上被拒绝的组合键）。
enum Outcome {
    Off,
    Invalid(String),
    Registered,
    Failed(String),
}

/// 按设置重新注册热键（启动、改设置、更新安装失败后恢复时调用）：先注销已注册的，再按开关与组合键注册新的。
/// 返回此刻的状态。
///
/// 插件把实际的注册 / 注销派发到主线程并等待结果：在主线程上调用时直接执行，不会等自己。等待期间不占着
/// 运行态的锁，主线程上的代码任何时候都不会被这里的调用挡住。
pub fn apply(app: &AppHandle) -> HotkeyStatus {
    let Some(state) = app.try_state::<CaptureState>() else {
        return HotkeyStatus::Off;
    };
    let _serial = state
        .applying
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (enabled, hotkey) = {
        let inner = lock(&state);
        (inner.settings.enabled, inner.settings.hotkey.clone())
    };
    if let Err(error) = app.global_shortcut().unregister_all() {
        crate::logging::warn(&format!("注销快速捕获热键失败：{error}"));
    }
    let outcome = if !enabled {
        Outcome::Off
    } else {
        match parse_hotkey(&hotkey) {
            Err(reason) => Outcome::Invalid(reason),
            Ok(shortcut) => match app.global_shortcut().register(shortcut) {
                Ok(()) => Outcome::Registered,
                Err(error) => {
                    crate::logging::warn(&format!("注册快速捕获热键 {hotkey} 失败：{error}"));
                    Outcome::Failed(hotkey.clone())
                }
            },
        }
    };
    let mut inner = lock(&state);
    inner.registered = None;
    inner.failed = None;
    match outcome {
        Outcome::Off => HotkeyStatus::Off,
        Outcome::Invalid(reason) => HotkeyStatus::Invalid { reason },
        Outcome::Registered => {
            inner.registered = Some(hotkey);
            HotkeyStatus::Active
        }
        Outcome::Failed(failed) => {
            inner.failed = Some(failed.clone());
            HotkeyStatus::Taken {
                reason: taken_reason(&failed),
            }
        }
    }
}

/// 进程结束前注销热键（应用退出与在线升级的退出钩子共用）。不碰运行态的锁。
pub fn cleanup(app: &AppHandle) {
    if app.try_state::<CaptureState>().is_none() {
        return;
    }
    if let Err(error) = app.global_shortcut().unregister_all() {
        crate::logging::warn(&format!("退出时注销快速捕获热键失败：{error}"));
    }
}

/// 热键事件（global-hotkey 的事件线程上调用）：只在按下时处理。
pub fn on_hotkey(app: &AppHandle, _shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    toggle(app);
}

/// 热键按下（真实热键与走查钩子走同一个入口）：没开着就打开；开着且有焦点就收起；开着但没有焦点
/// （有草稿所以没自动收起，用户点去了别处）就把它叫回前台——草稿还在，接着写。
fn toggle(app: &AppHandle) {
    let Some(state) = app.try_state::<CaptureState>() else {
        return;
    };
    let shown = {
        let inner = lock(&state);
        if !inner.settings.enabled {
            return;
        }
        inner.open
    };
    if !shown {
        open(app);
        return;
    }
    match window(&state) {
        // 窗口还在创建中（首次使用）：再按一次当作取消。
        None => hide(app),
        Some(window) => {
            if window.is_focused().unwrap_or(false) {
                hide(app);
            } else {
                reveal(&window);
            }
        }
    }
}

/// 显示捕获窗（热键、命令面板与设置里的「试一下」都走这里）。
fn open(app: &AppHandle) {
    let Some(state) = app.try_state::<CaptureState>() else {
        return;
    };
    lock(&state).open = true;
    match window(&state) {
        Some(window) => reveal(&window),
        None => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                match ensure_window(&handle) {
                    Ok(window) => reveal(&window),
                    Err(error) => {
                        crate::logging::error(&format!("无法创建快速捕获窗口：{error}"));
                        // 记成「没开着」，下次按热键会重新尝试创建。
                        hide(&handle);
                    }
                }
            });
        }
    }
}

/// 收起捕获窗（窗口留着，下次即开；输入框里的草稿由页面保留）。
pub fn hide(app: &AppHandle) {
    let Some(state) = app.try_state::<CaptureState>() else {
        return;
    };
    lock(&state).open = false;
    if let Some(window) = window(&state) {
        let _ = window.hide();
    }
}

/// 页面加载完成：此后可以显示；如果用户已经要它开着（窗口还在加载），现在补上。
fn ready(app: &AppHandle) {
    let state = app.state::<CaptureState>();
    let open = {
        let mut inner = lock(&state);
        inner.ready = true;
        inner.open
    };
    if open {
        if let Some(window) = window(&state) {
            show(&window);
        }
    }
}

/// 定位并显示（窗口已存在）：每次都重新贴到鼠标所在的显示器。页面未就绪时先不显示，由 `ready` 补上。
fn reveal(window: &WebviewWindow) {
    let app = window.app_handle();
    let Some(state) = app.try_state::<CaptureState>() else {
        return;
    };
    let (open, ready) = {
        let inner = lock(&state);
        (inner.open, inner.ready)
    };
    // 建窗口的这几百毫秒里用户又按了一次热键（收起）：不再显示。
    if !open {
        return;
    }
    place(window);
    // 让页面复位状态并把焦点放回输入框。
    if let Err(error) = window.emit(OPEN_EVENT, ()) {
        crate::logging::error(&format!("通知快速捕获窗口打开失败：{error}"));
    }
    if ready {
        show(window);
    }
}

fn ensure_window(app: &AppHandle) -> Result<WebviewWindow, tauri::Error> {
    let state = app.state::<CaptureState>();
    // 创建期间占着窗口的锁：并发的两次打开只有一次真的建窗口，后一次等到结果后直接复用。
    // 主线程上的代码不碰这把锁，这里等主线程建窗口不会被挡住。
    let mut slot = lock_window(&state);
    if let Some(window) = slot.as_ref() {
        return Ok(window.clone());
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("时简快速捕获")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focused(false)
        .inner_size(WIDTH, HEIGHT)
        .build()?;
    *slot = Some(window.clone());
    Ok(window)
}

fn show(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// 把窗口放在鼠标所在显示器的工作区顶部水平居中，不越出左右边界；读不到显示器时居中当前显示器。
fn place(window: &WebviewWindow) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let (width, height) = (WIDTH * scale, HEIGHT * scale);
    let _ = window.set_size(PhysicalSize::new(width, height));
    // 无边框窗口在 Windows 上仍带一圈看不见的边框：按客户区相对外框的偏移补偿（与托盘菜单同一个函数），
    // 让看得见的面板落在预期的位置。
    let (dx, dy) = crate::tray_menu::frame_offset(window);
    let cursor = window.cursor_position().ok();
    let monitor = cursor
        .and_then(|point| window.monitor_from_point(point.x, point.y).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        let _ = window.center();
        return;
    };
    let area = monitor.work_area();
    let left = f64::from(area.position.x);
    let top = f64::from(area.position.y);
    let extent = f64::from(area.size.width);
    let x = (left + (extent - width) / 2.0).clamp(left, (left + extent - width).max(left));
    let y = top + TOP_GAP * scale;
    let _ = window.set_position(PhysicalPosition::new(x - dx, y - dy));
}

// ---------- 应用命令 ----------

#[tauri::command]
pub fn capture_settings_get(app: AppHandle) -> CaptureSettings {
    match app.try_state::<CaptureState>() {
        Some(state) => settings_of(&lock(&state)),
        None => CaptureSettings {
            enabled: false,
            hotkey: DEFAULT_HOTKEY.to_string(),
            status: HotkeyStatus::Off,
        },
    }
}

/// 保存开关与热键（两个 meta 键各一个事务），随即按新设置重新注册，返回实际状态。
/// 组合键不做预校验：无效的照样保存，状态里如实显示「无效」（设置窗口据此提示）。
#[tauri::command]
pub async fn capture_settings_set(
    app: AppHandle,
    enabled: bool,
    hotkey: String,
) -> Result<CaptureSettings, IpcError> {
    let hotkey = hotkey.trim().to_string();
    let invalid = |message: &str| IpcError {
        code: "validation",
        message: message.to_string(),
        field: None,
        rule: None,
    };
    if hotkey.is_empty() {
        return Err(invalid("热键不能为空"));
    }
    if hotkey.chars().count() > MAX_HOTKEY_LEN {
        return Err(invalid("热键文本过长"));
    }
    if app.try_state::<CaptureState>().is_none() {
        return Err(IpcError::storage("快速捕获尚未就绪"));
    }
    let handle = app.clone();
    let value = hotkey.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let mut db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.meta_set(META_ENABLED, if enabled { "1" } else { "0" })
            .map_err(IpcError::from)?;
        db.meta_set(META_HOTKEY, &value).map_err(IpcError::from)?;
        Ok::<(), IpcError>(())
    })
    .await
    .map_err(|e| IpcError::storage(format!("后台写入任务失败：{e}")))??;
    {
        let state = app.state::<CaptureState>();
        lock(&state).settings = Stored { enabled, hotkey };
    }
    apply(&app);
    // 注册结果已经记进运行态，这里连同状态一起返回。
    let state = app.state::<CaptureState>();
    let settings = settings_of(&lock(&state));
    Ok(settings)
}

/// 显示捕获窗（命令面板与设置里的「试一下」调用；打开与热键走同一条路径）。
///
/// 开关关着时整个功能都不可用——热键不注册，入口也不打开，免得设置里关了、面板里又能叫出来。
#[tauri::command]
pub fn capture_open(app: AppHandle) -> Result<(), IpcError> {
    let enabled = app
        .try_state::<CaptureState>()
        .is_some_and(|state| lock(&state).settings.enabled);
    if !enabled {
        return Err(IpcError {
            code: "validation",
            message: "快速捕获已关闭：可以在 设置 → 常规 里重新打开。".to_string(),
            field: None,
            rule: None,
        });
    }
    open(&app);
    Ok(())
}

/// 收起捕获窗（页面在提交成功、按 Esc，或输入框为空时失焦后调用）。
#[tauri::command]
pub fn capture_hide(app: AppHandle) {
    hide(&app);
}

/// 页面加载完成：此后显示不会露出空白（首次创建窗口期间用户已经按过热键的话，现在补上）。
#[tauri::command]
pub fn capture_ready(app: AppHandle) {
    ready(&app);
}

// ---------- 真机走查钩子（仅调试构建） ----------

/// 仅调试构建：模拟热键按下（走与真实热键相同的 `toggle`）。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_capture_hotkey(app: AppHandle) {
    toggle(&app);
}

/// 仅调试构建：快速捕获的设置、热键状态与窗口状态。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_capture_state(app: AppHandle) -> serde_json::Value {
    let Some(state) = app.try_state::<CaptureState>() else {
        return serde_json::json!({ "initialized": false });
    };
    let (settings, open, ready) = {
        let inner = lock(&state);
        (settings_of(&inner), inner.open, inner.ready)
    };
    // 查询窗口状态要等主线程回答，放在运行态的锁之外。
    let window = window(&state).map(|window| {
        let position = window
            .inner_position()
            .map(|p| serde_json::json!({ "x": p.x, "y": p.y }))
            .unwrap_or(serde_json::Value::Null);
        let size = window
            .inner_size()
            .map(|s| serde_json::json!({ "width": s.width, "height": s.height }))
            .unwrap_or(serde_json::Value::Null);
        serde_json::json!({
            "ready": ready,
            "visible": window.is_visible().unwrap_or(false),
            "focused": window.is_focused().unwrap_or(false),
            "position": position,
            "size": size,
        })
    });
    let mut value = serde_json::to_value(settings).unwrap_or(serde_json::Value::Null);
    if let serde_json::Value::Object(map) = &mut value {
        map.insert("initialized".into(), serde_json::json!(true));
        map.insert("open".into(), serde_json::json!(open));
        map.insert("window".into(), window.unwrap_or(serde_json::Value::Null));
    }
    value
}

/// 单元测试只构造纯数据（`CaptureInner`）。
///
/// 不要在测试里构造持有 `WebviewWindow` 的结构体：测试程序只编译能从测试函数到达的代码，带窗口句柄的
/// 类型会把整套窗口代码的析构函数拉进来，其中的 `TaskDialogIndirect` 只在公共控件 v6 里存在——测试程序
/// 没有应用清单（tauri-build 只给应用本体链），启动时以 `STATUS_ENTRYPOINT_NOT_FOUND` 退出，
/// 这个 crate 的全部单元测试都跑不起来。
#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::Modifiers;

    fn inner_with(
        enabled: bool,
        hotkey: &str,
        registered: Option<&str>,
        failed: Option<&str>,
    ) -> CaptureInner {
        CaptureInner {
            settings: Stored {
                enabled,
                hotkey: hotkey.to_string(),
            },
            registered: registered.map(str::to_string),
            failed: failed.map(str::to_string),
            ready: false,
            open: false,
        }
    }

    #[test]
    fn enabled_is_on_unless_explicitly_turned_off() {
        assert!(enabled_from_meta(None));
        assert!(enabled_from_meta(Some("1")));
        assert!(enabled_from_meta(Some("")));
        assert!(!enabled_from_meta(Some("0")));
    }

    #[test]
    fn hotkey_falls_back_to_default_when_missing_or_blank() {
        assert_eq!(hotkey_from_meta(None), DEFAULT_HOTKEY);
        assert_eq!(hotkey_from_meta(Some("   ")), DEFAULT_HOTKEY);
        assert_eq!(hotkey_from_meta(Some(" Ctrl+Alt+K ")), "Ctrl+Alt+K");
    }

    #[test]
    fn default_hotkey_parses() {
        let shortcut = parse_hotkey(DEFAULT_HOTKEY).unwrap();
        assert_eq!(shortcut.key, Code::Space);
        assert!(shortcut.mods.contains(Modifiers::CONTROL));
        assert!(shortcut.mods.contains(Modifiers::SHIFT));
    }

    #[test]
    fn hotkey_text_is_case_insensitive() {
        assert_eq!(parse_hotkey("ctrl+shift+k").unwrap().key, Code::KeyK);
        assert_eq!(parse_hotkey("Alt+F4").unwrap().key, Code::F4);
    }

    /// 单个按键 global-hotkey 也认，但注册成全局热键会让这个键在所有程序里都用不了——必须拒绝。
    #[test]
    fn hotkeys_without_a_modifier_are_rejected() {
        for text in ["Space", "K", "F4", "Enter"] {
            let error = parse_hotkey(text).expect_err(text);
            assert!(error.contains("修饰键"), "{text}: {error}");
        }
    }

    #[test]
    fn malformed_hotkeys_are_rejected() {
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("   ").is_err());
        assert!(parse_hotkey("Ctrl+Shift").is_err(), "只有修饰键");
        assert!(parse_hotkey("Ctrl+C+A").is_err(), "两个主键");
        assert!(parse_hotkey("Ctrl+ShiftLeft").is_err(), "主键是修饰键");
        assert!(parse_hotkey("Ctrl+NotAKey").is_err());
    }

    #[test]
    fn status_follows_settings_and_registration() {
        // 开关关着时一律是「已关闭」，哪怕组合键无效。
        assert_eq!(
            status_of(&inner_with(false, "Space", None, None)),
            HotkeyStatus::Off
        );
        assert_eq!(
            status_of(&inner_with(true, "Space", None, None)),
            HotkeyStatus::Invalid {
                reason: "「Space」没有修饰键：全局热键至少要带 Ctrl / Alt / Shift / Super 之一，否则这个键在所有程序里都用不了".to_string()
            }
        );
        assert_eq!(
            status_of(&inner_with(
                true,
                "Ctrl+Shift+K",
                Some("Ctrl+Shift+K"),
                None
            )),
            HotkeyStatus::Active
        );
        // 没能注册（或注册的还是旧组合键）一律算「被占用」，说明里带上被拒绝的组合键。
        assert_eq!(
            status_of(&inner_with(
                true,
                "Ctrl+Shift+K",
                None,
                Some("Ctrl+Shift+K")
            )),
            HotkeyStatus::Taken {
                reason: "无法注册 Ctrl+Shift+K：可能已被其它程序占用，请换一个组合键".to_string()
            }
        );
        assert_eq!(
            status_of(&inner_with(true, "Ctrl+Alt+K", Some("Ctrl+Shift+K"), None)),
            HotkeyStatus::Taken {
                reason: "无法注册 Ctrl+Alt+K：可能已被其它程序占用，请换一个组合键".to_string()
            }
        );
    }

    /// 状态经 IPC 送给前端的形状必须与 `contract.ts` 的 `CaptureHotkeyStatus` 一致（`state` 标签）。
    #[test]
    fn status_serializes_with_state_tag() {
        assert_eq!(
            serde_json::to_value(HotkeyStatus::Active).unwrap(),
            serde_json::json!({ "state": "active" })
        );
        assert_eq!(
            serde_json::to_value(HotkeyStatus::Off).unwrap(),
            serde_json::json!({ "state": "off" })
        );
        assert_eq!(
            serde_json::to_value(HotkeyStatus::Invalid {
                reason: "r".to_string()
            })
            .unwrap(),
            serde_json::json!({ "state": "invalid", "reason": "r" })
        );
        assert_eq!(
            serde_json::to_value(HotkeyStatus::Taken {
                reason: "r".to_string()
            })
            .unwrap(),
            serde_json::json!({ "state": "taken", "reason": "r" })
        );
    }
}
