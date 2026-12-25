//! 托盘右键菜单（技术方案 §23.2）：应用自己的无边框置顶小窗口，不用 Win32 原生弹出菜单。
//!
//! 为什么不用原生菜单（tray-icon / muda 的 `TrackPopupMenu`）：它在主线程里跑一个阻塞式的模态消息循环，
//! 菜单打开期间主事件循环停摆——托盘点击、IPC 响应、窗口恢复全部排队等它结束；而在 Windows 11 新版上，
//! 图标收在「^」隐藏区时，这个菜单会进入「显示着但收不到输入、点别处也关不掉」的状态，应用随之卡死
//! （v0.2.4 实际发生）。自己的窗口没有模态循环：菜单怎么异常都只是一个小窗口没关，应用照常响应。
//!
//! - 首次右键时才创建窗口（约几百毫秒，页面加载完由 `tray_menu_ready` 报告就绪），之后常驻隐藏、即开即用。
//! - 位置：贴在托盘图标（隐藏区图标为「^」按钮）矩形上方右对齐，不越出所在显示器。
//! - 关闭：选中一项、Esc、失焦；页面在未获焦且指针移出时也会请求关闭（`tray_menu_close`）。
//! - 选中后的动作与原生菜单时期完全相同（`tray::dispatch_menu_action`）。
//!
//! 菜单窗口是普通的 `WebviewWindow`（标签 `tray-menu`），界面在 `ui/src/tray/TrayMenuApp.tsx`。

use std::sync::{Mutex, MutexGuard};

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

/// 菜单窗口标签（能力清单 `capabilities/tray-menu.json` 按它授权）。
pub const LABEL: &str = "tray-menu";
/// 打开 / 重置菜单界面的事件名（只发给菜单窗口）。
pub const OPEN_EVENT: &str = "tray-menu-open";

/// 窗口宽度（逻辑像素）。高度由页面按内容报告（`tray_menu_resize`）。
const WIDTH: f64 = 216.0;
const INITIAL_HEIGHT: f64 = 188.0;
/// 页面报告高度的合法范围（逻辑像素），防止异常值把窗口撑满屏幕。
const MIN_HEIGHT: f64 = 120.0;
const MAX_HEIGHT: f64 = 520.0;
/// 菜单底边与托盘图标（或「^」按钮）顶边之间的间隙（物理像素）。
const GAP: f64 = 8.0;

/// 托盘菜单窗口的运行态。
#[derive(Default)]
pub struct MenuState {
    inner: Mutex<MenuInner>,
}

#[derive(Default)]
struct MenuInner {
    window: Option<WebviewWindow>,
    /// 页面已加载并调用过 `tray_menu_ready`：此后 `show` 不会露出空白。
    ready: bool,
    /// 用户此刻打开着菜单（尚未选中、尚未关闭）。
    open: bool,
    /// 窗口在本次打开期间拿到过焦点：此后失焦才关闭，避免显示瞬间的失焦事件把菜单关掉。
    had_focus: bool,
    /// 菜单的锚点（物理像素）：左上角的横坐标、底边的纵坐标（右键时的光标位置）。
    anchor: Option<(f64, f64)>,
    /// 页面最近报告的高度（逻辑像素）；0 表示尚未报告。
    height: f64,
}

fn lock(state: &MenuState) -> MutexGuard<'_, MenuInner> {
    // 锁只会因持锁线程 panic 而中毒；状态都是普通字段，中毒后继续用比让托盘菜单从此打不开更稳妥。
    state
        .inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 右键托盘图标：打开（或重新定位并置前）菜单。
///
/// `anchor` 是菜单的锚点（物理像素）：左上角的横坐标、底边的纵坐标——与原生托盘菜单一致，
/// 菜单的左边贴着光标、底边落在光标上；放不下时由 `place` 收进显示器。
pub fn open(app: &AppHandle, anchor: (f64, f64)) {
    let state = app.state::<MenuState>();
    let existing = lock(&state).window.clone();
    match existing {
        Some(window) => reveal(app, &window, anchor),
        None => {
            // 首次右键才创建窗口。创建必须在主事件循环的回调之外等待（在主线程的命令 / 事件处理里
            // 同步建窗口会等自己，整个应用卡死），所以放到异步任务里：建好后再定位并显示。
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                match ensure_window(&handle) {
                    Ok(window) => reveal(&handle, &window, anchor),
                    Err(error) => crate::logging::error(&format!("无法创建托盘菜单窗口：{error}")),
                }
            });
        }
    }
}

/// 定位并显示菜单窗口（窗口已存在）。页面未就绪时先不显示，由 `tray_menu_ready` 补上。
fn reveal(app: &AppHandle, window: &WebviewWindow, anchor: (f64, f64)) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let state = app.state::<MenuState>();
    let (size, ready) = {
        let mut inner = lock(&state);
        inner.open = true;
        inner.had_focus = false;
        let height = if inner.height > 0.0 {
            inner.height
        } else {
            INITIAL_HEIGHT
        };
        inner.anchor = Some(anchor);
        ((WIDTH * scale, height * scale), inner.ready)
    };
    place(window, anchor, size);
    // 重置界面状态（收起「前往」、焦点回到第一项）。
    if let Err(error) = window.emit(OPEN_EVENT, ()) {
        crate::logging::error(&format!("通知托盘菜单打开失败：{error}"));
    }
    if ready {
        show(window);
    }
}

/// 菜单项被选中（页面经 `tray_menu_select` 报告）：先收起菜单，再执行与原生菜单时期相同的动作。
pub fn select(app: &AppHandle, id: &str) {
    close(app);
    crate::tray::dispatch_menu_action(app, id);
}

/// 收起菜单（窗口留着，下次即开）。
pub fn close(app: &AppHandle) {
    let state = app.state::<MenuState>();
    let window = {
        let mut inner = lock(&state);
        inner.open = false;
        inner.had_focus = false;
        inner.window.clone()
    };
    if let Some(window) = window {
        let _ = window.hide();
    }
}

/// 页面加载完成：此后可以显示；如果用户已经右键过（窗口还在加载），现在补上。
pub fn ready(app: &AppHandle) {
    let state = app.state::<MenuState>();
    let (open, window) = {
        let mut inner = lock(&state);
        inner.ready = true;
        (inner.open, inner.window.clone())
    };
    if let Some(window) = window {
        if open {
            show(&window);
        }
    }
}

/// 页面报告内容高度（逻辑像素）：调整窗口大小并保持贴靠在托盘图标上方。
pub fn resize(app: &AppHandle, height: f64) {
    let height = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
    let state = app.state::<MenuState>();
    let target = {
        let mut inner = lock(&state);
        if (inner.height - height).abs() < 0.5 {
            return;
        }
        inner.height = height;
        (inner.anchor, inner.window.clone())
    };
    if let (Some(anchor), Some(window)) = target {
        let scale = window.scale_factor().unwrap_or(1.0);
        place(&window, anchor, (WIDTH * scale, height * scale));
    }
}

fn ensure_window(app: &AppHandle) -> Result<WebviewWindow, tauri::Error> {
    let state = app.state::<MenuState>();
    let existing = lock(&state).window.clone();
    if let Some(window) = existing {
        return Ok(window);
    }
    // 在主线程里直接创建（托盘事件在主循环里处理）；与应用里的设置窗口用同一套构建方式。
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("时简托盘菜单")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focused(false)
        .inner_size(WIDTH, INITIAL_HEIGHT)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(focused) = event {
            on_focus(&handle, *focused);
        }
    });
    lock(&state).window = Some(window.clone());
    Ok(window)
}

fn show(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// 失焦即关闭（点到了别处、切到了别的应用）；但只有本次打开期间拿到过焦点才这样做——
/// 从后台应用弹出时 Windows 可能不给焦点，那时菜单靠「指针移出」与选项自身关闭。
fn on_focus(app: &AppHandle, focused: bool) {
    let state = app.state::<MenuState>();
    let should_close = {
        let mut inner = lock(&state);
        if focused {
            inner.had_focus = true;
            false
        } else {
            let closing = inner.open && inner.had_focus;
            inner.had_focus = false;
            closing
        }
    };
    if should_close {
        close(app);
    }
}

/// 把菜单放在锚点处（可见面板的左边贴锚点横坐标、底边落在锚点纵坐标上方），不越出锚点所在显示器。
fn place(window: &WebviewWindow, anchor: (f64, f64), size: (f64, f64)) {
    let (width, height) = size;
    let _ = window.set_size(PhysicalSize::new(width, height));
    // 无边框窗口在 Windows 上仍带一圈看不见的边框（外框比客户区大一圈）：按客户区相对外框的偏移补偿，
    // 让看得见的面板贴到锚点，而不是让看不见的外框去贴。
    let (dx, dy) = frame_offset(window);
    let mut x = anchor.0 - dx;
    let mut y = anchor.1 - GAP - height - dy;
    if let Ok(Some(monitor)) = window.monitor_from_point(anchor.0, anchor.1) {
        let origin = monitor.position();
        let extent = monitor.size();
        let left = f64::from(origin.x) - dx;
        let right = f64::from(origin.x + extent.width as i32) - dx;
        x = x.clamp(left, (right - width).max(left));
        y = y.max(f64::from(origin.y) - dy);
    }
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// 客户区左上角相对外框左上角的偏移（物理像素）；读不到时按 0 处理。快速捕获窗口（`capture.rs`）定位时共用。
pub(crate) fn frame_offset(window: &WebviewWindow) -> (f64, f64) {
    match (window.outer_position(), window.inner_position()) {
        (Ok(outer), Ok(inner)) => (f64::from(inner.x - outer.x), f64::from(inner.y - outer.y)),
        _ => (0.0, 0.0),
    }
}

// ---------- 应用命令（菜单页面调用） ----------

#[tauri::command]
pub fn tray_menu_ready(app: AppHandle) {
    ready(&app);
}

/// 菜单页面选中一项。`id` 与原生菜单时期相同（`show` / `quick-add` / `goto:<page>` / `settings` / `quit`），
/// 其它值一律忽略。
#[tauri::command]
pub fn tray_menu_select(app: AppHandle, id: String) {
    if !crate::tray::is_menu_id(&id) {
        return;
    }
    select(&app, &id);
}

#[tauri::command]
pub fn tray_menu_close(app: AppHandle) {
    close(&app);
}

#[tauri::command]
pub fn tray_menu_resize(app: AppHandle, height: f64) {
    if height.is_finite() && height > 0.0 {
        resize(&app, height);
    }
}

// ---------- 真机走查钩子（仅调试构建） ----------

/// 仅调试构建：菜单窗口的状态。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_menu_state(app: AppHandle) -> serde_json::Value {
    let state = app.state::<MenuState>();
    let (ready, open, window) = {
        let inner = lock(&state);
        (inner.ready, inner.open, inner.window.clone())
    };
    match window {
        Some(window) => serde_json::json!({
            "created": true,
            "ready": ready,
            "open": open,
            "visible": window.is_visible().unwrap_or(false),
            "focused": window.is_focused().unwrap_or(false),
            "position": window.inner_position().map(|p| serde_json::json!({ "x": p.x, "y": p.y })).unwrap_or(serde_json::Value::Null),
            "size": window.inner_size().map(|s| serde_json::json!({ "width": s.width, "height": s.height })).unwrap_or(serde_json::Value::Null),
        }),
        None => serde_json::json!({ "created": false, "ready": ready, "open": open }),
    }
}
