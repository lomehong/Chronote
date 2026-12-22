//! 系统托盘（技术方案 §23）：托盘图标 + 右键菜单。
//!
//! - 左键单击 / 双击：显示并聚焦主窗口（收进托盘靠关闭窗口，不靠再点图标，避免「点托盘时主窗口已失焦」造成的误判）。
//! - 右键：打开应用自己的菜单窗口（`tray_menu.rs`；显示主窗口 / 新建任务 / 前往（今日 · 任务 · 计划 · 笔记 · 回顾 · 助手）/
//!   设置 / 退出）。**不用** tray-icon / muda 的原生弹出菜单：它的 `TrackPopupMenu` 在主线程里跑阻塞式的模态循环，
//!   菜单一进入异常状态（Windows 11 隐藏图标区里「显示着但点不动、关不掉」）整个应用就卡死——v0.2.4 实际发生。
//! - 关闭主窗口是否收进托盘由前端按设置决定（`meta.tray_close_to_tray`，默认开）：这里不拦截关闭事件，
//!   前端在 `onCloseRequested` 里完成未保存内容判断后调用 `window.hide()`。
//! - 「退出」不直接结束进程：把主窗口叫到前台并广播 `tray-action { action: "quit" }`，由前端完成与关闭窗口
//!   相同的处理（详情未提交三选 / 笔记先落盘）后再销毁窗口——写路径与确认只有一套。
//! - 退出前显式移除托盘图标：`app.exit` 不运行析构，否则任务栏会留下幽灵图标。
//!
//! 托盘与菜单动作都只在应用壳 Rust 侧实现，不引入托盘 / 菜单的 JS 权限；菜单窗口的能力清单只列事件监听。

use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
// 菜单 id 清单只给调试构建的走查钩子读（发布构建里没有读取方）。
#[cfg(debug_assertions)]
use tauri::State;

/// 托盘菜单动作广播给主窗口的事件名；载荷 `{ action: "quick-add" | "goto" | "quit", page?: string }`。
pub const ACTION_EVENT: &str = "tray-action";

/// 「前往」的页面：id 与前端 `PageId` 一致。
const PAGES: [(&str, &str); 6] = [
    ("today", "今日"),
    ("tasks", "任务"),
    ("plan", "计划"),
    ("notes", "笔记"),
    ("review", "回顾"),
    ("agent", "助手"),
];

/// 托盘句柄。托盘句柄在退出前显式 drop，任务栏图标随之移除。
#[derive(Default)]
pub struct TrayState {
    tray: Mutex<Option<TrayIcon>>,
}

/// 创建托盘图标；没有可用应用图标时跳过（不影响主流程）。
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon().cloned() else {
        eprintln!("[chronote] 没有可用的应用图标，未创建系统托盘");
        return Ok(());
    };
    // 菜单窗口按需创建，运行态先登记好（命令与托盘事件都要用它）。
    app.manage(crate::tray_menu::MenuState::default());
    // 不给托盘挂原生菜单（`menu`）：右键只产生事件，由 on_tray_event 打开应用自己的菜单窗口。
    let tray = TrayIconBuilder::with_id("chronote-tray")
        .show_menu_on_left_click(false)
        .icon(icon)
        .tooltip("时简 Chronote")
        .on_tray_icon_event(|tray, event| on_tray_event(tray.app_handle(), event))
        .build(app)?;
    app.manage(TrayState {
        tray: Mutex::new(Some(tray)),
    });
    Ok(())
}

/// 应用退出前的统一收尾：移除托盘图标 → 停浏览器 → 停助手进程 → 退出。
pub fn exit_app(app: &AppHandle) {
    remove(app);
    crate::web::shutdown(app);
    crate::agent_process::stop(app);
    app.exit(0);
}

/// 显式移除托盘图标（没有创建过或已移除时什么都不做）。
///
/// 必须在进程结束前显式调用：`app.exit` / `app.restart` 结束进程时不保证运行析构，
/// 而托盘图标只有在句柄 drop 时才会 `NIM_DELETE`（tray-icon 0.25.1 `Drop for TrayIcon`），
/// 否则任务栏会留下幽灵图标。在线升级重启前同样要调用。
pub fn remove(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayState>() {
        if let Ok(mut slot) = state.tray.lock() {
            slot.take();
        }
    }
}

/// 恢复向导期间（数据无法打开）：向导只有「恢复备份 / 退出」，设置与页面跳转都不可用。
fn in_recovery(app: &AppHandle) -> bool {
    app.try_state::<crate::state::AppState>()
        .and_then(|state| {
            state
                .recovery
                .lock()
                .ok()
                .map(|recovery| recovery.is_some())
        })
        .unwrap_or(false)
}

/// 显示并聚焦主窗口（从托盘唤起、最小化还原、被遮住时置前）。
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn send_action(app: &AppHandle, payload: Value) {
    let _ = app.emit_to("main", ACTION_EVENT, payload);
}

/// 菜单项 id 是否合法：`show` / `quick-add` / `goto:<page>` / `settings` / `quit`。
/// 菜单窗口经 IPC 报告的 id 先过这一关，其它值一律忽略。
pub fn is_menu_id(id: &str) -> bool {
    if matches!(id, "show" | "quick-add" | "settings" | "quit") {
        return true;
    }
    id.strip_prefix("goto:")
        .is_some_and(|page| PAGES.iter().any(|(known, _)| *known == page))
}

/// 菜单项被选中。`id` 须先经 `is_menu_id` 校验（调试钩子与本模块内部调用直接传入已知 id）。
pub fn dispatch_menu_action(app: &AppHandle, id: &str) {
    match id {
        "show" => show_main(app),
        "quick-add" => {
            show_main(app);
            send_action(app, json!({ "action": "quick-add" }));
        }
        "settings" => {
            if in_recovery(app) {
                show_main(app);
                return;
            }
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = crate::commands::open_settings(handle.clone(), None, None).await
                {
                    eprintln!("[chronote] 从托盘打开设置失败：{}", error.message);
                }
            });
        }
        "quit" => request_quit(app),
        other => {
            if let Some(page) = other.strip_prefix("goto:") {
                show_main(app);
                send_action(app, json!({ "action": "goto", "page": page }));
            }
        }
    }
}

/// 「退出」：主窗口还在就交给前端走未保存内容处理；没有主窗口（启动失败 / 已销毁）才直接退出。
fn request_quit(app: &AppHandle) {
    if app.get_webview_window("main").is_some() {
        // 处理过程中可能弹出三选 / 保存面板，窗口必须在前台。
        show_main(app);
        send_action(app, json!({ "action": "quit" }));
        return;
    }
    exit_app(app);
}

fn on_tray_event(app: &AppHandle, event: TrayIconEvent) {
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            // 左键是「把窗口叫出来」：菜单（如果开着）一并收起。
            crate::tray_menu::close(app);
            show_main(app);
        }
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            rect,
            position,
            ..
        } => open_menu(app, menu_anchor(position, &rect)),
        _ => {}
    }
}

/// 右键托盘图标：打开菜单窗口。恢复向导期间（数据无法打开）没有菜单可用，只把向导叫到前台——
/// 真实的托盘事件与调试钩子都走这一个入口。
fn open_menu(app: &AppHandle, anchor: (f64, f64)) {
    if in_recovery(app) {
        show_main(app);
    } else {
        crate::tray_menu::open(app, anchor);
    }
}

/// 菜单锚点：右键时的光标位置（tray-icon 给的是物理坐标）；拿不到光标时退回图标矩形的左上角。
fn menu_anchor(position: tauri::PhysicalPosition<f64>, rect: &tauri::Rect) -> (f64, f64) {
    if position.x > 0.0 || position.y > 0.0 {
        return (position.x, position.y);
    }
    let origin: tauri::PhysicalPosition<i32> = rect.position.to_physical(1.0);
    (f64::from(origin.x), f64::from(origin.y))
}

// ---------- 真机走查钩子（仅调试构建）：走与真实托盘完全相同的处理路径 ----------

/// 调试构建记录的菜单 id 清单（与菜单页面 `TrayMenuApp` 的条目一致），供走查核对。
#[cfg(debug_assertions)]
fn menu_ids() -> Vec<String> {
    [
        vec![
            "show".to_string(),
            "quick-add".to_string(),
            "goto".to_string(),
        ],
        PAGES
            .iter()
            .map(|(page, _)| format!("goto:{page}"))
            .collect::<Vec<_>>(),
        vec!["settings".to_string(), "quit".to_string()],
    ]
    .concat()
}

/// 当前托盘图标的矩形（`Shell_NotifyIconGetRect`；收在「^」隐藏区时返回的是「^」按钮的矩形）。仅调试钩子使用。
#[cfg(debug_assertions)]
fn tray_rect(state: &TrayState) -> Option<tauri::Rect> {
    let tray = {
        let guard = state.tray.lock().ok()?;
        guard.as_ref()?.clone()
    };
    tray.rect().ok().flatten()
}

/// 仅调试构建：托盘是否创建成功、菜单有哪些 id，以及系统报告的图标位置。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_info(state: State<'_, TrayState>) -> Value {
    let created = state.tray.lock().ok().is_some_and(|slot| slot.is_some());
    let rect = match tray_rect(&state) {
        Some(rect) => serde_json::to_value(rect).unwrap_or(Value::Null),
        None => Value::Null,
    };
    json!({ "created": created, "menu": menu_ids(), "rect": rect })
}

/// 仅调试构建：模拟右键托盘图标（走与真实右键相同的路径：打开菜单窗口；没有光标信息时
/// 以图标矩形的左上角为锚点）。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_open_menu(app: AppHandle, state: State<'_, TrayState>) -> bool {
    match tray_rect(&state) {
        Some(rect) => {
            open_menu(
                &app,
                menu_anchor(tauri::PhysicalPosition::new(0.0, 0.0), &rect),
            );
            true
        }
        None => false,
    }
}

/// 仅调试构建：模拟点选托盘菜单项（id 同真实菜单；不经过菜单窗口）。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_menu_action(app: AppHandle, id: String) {
    if is_menu_id(&id) {
        dispatch_menu_action(&app, &id);
    }
}

/// 仅调试构建：模拟左键单击托盘图标。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_click(app: AppHandle) {
    show_main(&app);
}

/// 仅调试构建：主窗口当前的可见 / 聚焦 / 最小化状态（走查「关闭收进托盘」时窗口已隐藏，
/// 但 WebView2 仍在运行，可以从页面里调用）。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_main_window_state(app: AppHandle) -> Value {
    match app.get_webview_window("main") {
        Some(window) => json!({
            "exists": true,
            "visible": window.is_visible().unwrap_or(false),
            "focused": window.is_focused().unwrap_or(false),
            "minimized": window.is_minimized().unwrap_or(false),
        }),
        None => json!({ "exists": false }),
    }
}
