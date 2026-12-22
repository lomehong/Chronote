//! 系统托盘（技术方案 §23）：托盘图标 + 右键菜单。
//!
//! - 左键单击 / 双击：显示并聚焦主窗口（收进托盘靠关闭窗口，不靠再点图标，避免「点托盘时主窗口已失焦」造成的误判）。
//! - 菜单：显示主窗口 / 新建任务 / 前往（今日 · 任务 · 计划 · 笔记 · 回顾 · 助手）/ 设置 / 退出。
//! - 关闭主窗口是否收进托盘由前端按设置决定（`meta.tray_close_to_tray`，默认开）：这里不拦截关闭事件，
//!   前端在 `onCloseRequested` 里完成未保存内容判断后调用 `window.hide()`。
//! - 「退出」不直接结束进程：把主窗口叫到前台并广播 `tray-action { action: "quit" }`，由前端完成与关闭窗口
//!   相同的处理（详情未提交三选 / 笔记先落盘）后再销毁窗口——写路径与确认只有一套。
//! - 退出前显式移除托盘图标：`app.exit` 不运行析构，否则任务栏会留下幽灵图标。
//!
//! 只用 Rust 侧托盘 API，不引入托盘 / 菜单的 JS 权限；应用壳的权限清单不变。

use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
// 菜单 id 只给调试构建的走查钩子读（发布构建里没有读取方）。
#[cfg(debug_assertions)]
use tauri::State;

/// 托盘菜单动作广播给主窗口的事件名；载荷 `{ action: "quick-add" | "goto" | "quit", page?: string }`。
pub const ACTION_EVENT: &str = "tray-action";

/// 「前往」子菜单的页面：id 与前端 `PageId` 一致。
const PAGES: [(&str, &str); 6] = [
    ("today", "今日"),
    ("tasks", "任务"),
    ("plan", "计划"),
    ("notes", "笔记"),
    ("review", "回顾"),
    ("agent", "助手"),
];

/// 托盘句柄（与仅调试构建记录的菜单 id）。托盘句柄在退出前显式 drop，任务栏图标随之移除。
#[derive(Default)]
pub struct TrayState {
    tray: Mutex<Option<TrayIcon>>,
    #[cfg(debug_assertions)]
    menu_ids: Mutex<Vec<String>>,
}

/// 创建托盘图标与菜单；没有可用应用图标时跳过（不影响主流程）。
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon().cloned() else {
        eprintln!("[chronote] 没有可用的应用图标，未创建系统托盘");
        return Ok(());
    };
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let quick_add = MenuItem::with_id(app, "quick-add", "新建任务…", true, None::<&str>)?;
    let goto_items: Vec<MenuItem<tauri::Wry>> = PAGES
        .iter()
        .map(|(page, label)| {
            MenuItem::with_id(app, format!("goto:{page}"), *label, true, None::<&str>)
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let goto_refs: Vec<&dyn IsMenuItem<tauri::Wry>> = goto_items
        .iter()
        .map(|item| item as &dyn IsMenuItem<tauri::Wry>)
        .collect();
    let goto = Submenu::with_items(app, "前往", true, &goto_refs)?;
    let separator_top = PredefinedMenuItem::separator(app)?;
    let separator_bottom = PredefinedMenuItem::separator(app)?;
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出时简", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &quick_add,
            &goto,
            &separator_top,
            &settings,
            &separator_bottom,
            &quit,
        ],
    )?;
    let tray = TrayIconBuilder::with_id("chronote-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .icon(icon)
        .tooltip("时简 Chronote")
        .on_menu_event(|handle, event| on_menu_event(handle, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| on_tray_event(tray.app_handle(), event))
        .build(app)?;
    #[cfg(debug_assertions)]
    let menu_ids = Mutex::new(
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
        .concat(),
    );
    app.manage(TrayState {
        tray: Mutex::new(Some(tray)),
        #[cfg(debug_assertions)]
        menu_ids,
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

/// 菜单项被选中。`id` 与 `setup` 里的菜单 id 一致。
fn on_menu_event(app: &AppHandle, id: &str) {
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
        } => show_main(app),
        _ => {}
    }
}

// ---------- 真机走查钩子（仅调试构建）：走与真实托盘完全相同的处理路径 ----------

/// 仅调试构建：托盘是否创建成功、菜单有哪些 id，以及系统报告的图标位置
/// （`Shell_NotifyIconGetRect`：能拿到坐标说明系统已登记该图标，包括收在「^」隐藏区里的情况）。
/// 发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_info(state: State<'_, TrayState>) -> Value {
    let (created, rect) = match state.tray.lock() {
        Ok(slot) => match slot.as_ref() {
            Some(tray) => {
                let rect = match tray.rect() {
                    // Rect / Position / Size 都实现了 Serialize：按系统给的物理或逻辑坐标原样输出。
                    Ok(Some(rect)) => serde_json::to_value(rect).unwrap_or(Value::Null),
                    Ok(None) => Value::Null,
                    Err(error) => json!(format!("error: {error}")),
                };
                (true, rect)
            }
            None => (false, Value::Null),
        },
        Err(_) => (false, Value::Null),
    };
    let menu = state
        .menu_ids
        .lock()
        .map(|ids| ids.clone())
        .unwrap_or_default();
    json!({ "created": created, "menu": menu, "rect": rect })
}

/// 仅调试构建：模拟点选托盘菜单项（id 同真实菜单）。发布构建不含此命令。
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_tray_menu_action(app: AppHandle, id: String) {
    on_menu_event(&app, &id);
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
