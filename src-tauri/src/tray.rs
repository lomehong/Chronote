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
//! - 退出前显式移除托盘图标：`app.exit` 不运行析构，否则任务栏会留下幽灵图标。在线升级的退出不经过
//!   `exit_app`：收尾挂在更新器的 `on_before_exit` 钩子上（`updater::before_exit`，技术方案 §24.1）。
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
    if app.default_window_icon().is_none() {
        crate::logging::error("没有可用的应用图标，未创建系统托盘");
        return Ok(());
    }
    // 菜单窗口按需创建，运行态先登记好（命令与托盘事件都要用它）。
    app.manage(crate::tray_menu::MenuState::default());
    let Some(tray) = build_tray(app.handle())? else {
        return Ok(());
    };
    app.manage(TrayState {
        tray: Mutex::new(Some(tray)),
    });
    Ok(())
}

/// 按固定参数创建托盘图标（`setup` 与 `restore` 共用）；没有可用应用图标时返回 None。
/// 必须在主线程调用：图标的事件窗口属于创建它的线程，应用的主事件循环只在主线程上跑，
/// 换线程创建的图标收不到点击。
fn build_tray(app: &AppHandle) -> tauri::Result<Option<TrayIcon>> {
    let Some(icon) = app.default_window_icon().cloned() else {
        return Ok(None);
    };
    let builder = tray_builder(icon);
    builder.build(app).map(Some)
}

/// 托盘图标的固定参数。图标参数写成 `Image<'_>`（与 tauri 的 `.icon(…)` 相同）：写成 `Image<'static>` 时，
/// 在持有非 `'static` 借用的函数里调用它会让借用检查误报「借用逃逸」（Rust 1.98 实测）。
fn tray_builder(icon: tauri::image::Image<'_>) -> TrayIconBuilder<tauri::Wry> {
    // 不给托盘挂原生菜单（`menu`）：右键只产生事件，由 on_tray_event 打开应用自己的菜单窗口。
    TrayIconBuilder::with_id("chronote-tray")
        .show_menu_on_left_click(false)
        .icon(icon)
        .tooltip("时简 Chronote")
        .on_tray_icon_event(|tray, event| on_tray_event(tray.app_handle(), event))
}

/// 进程结束前的统一收尾（不含退出动作）：移除托盘图标 → 注销快速捕获热键 → 停浏览器 → 停助手进程。
/// 退出应用（`exit_app`）与在线升级的退出钩子（`updater::before_exit`）共用，两条路径做同样的清理。
/// 需要在主线程上调用：托盘句柄的析构要销毁它自己的隐藏窗口，Windows 不允许跨线程 `DestroyWindow`。
pub fn cleanup(app: &AppHandle) {
    remove(app);
    crate::capture::cleanup(app);
    crate::web::shutdown(app);
    crate::agent_process::stop(app);
}

/// 应用退出前的统一收尾：移除托盘图标 → 停浏览器 → 停助手进程 → 退出。
pub fn exit_app(app: &AppHandle) {
    cleanup(app);
    app.exit(0);
}

/// 在主线程上执行 `f` 并等待结果（最多 3 秒）。派发失败或主线程超时未处理时返回 None——
/// 超时时 `f` 仍会在主线程稍后执行，只是调用方不再等待。在主线程上调用不会死锁：
/// 运行时发现在主线程，会直接执行 `f`。
pub fn run_on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    if app
        .run_on_main_thread(move || {
            let _ = tx.send(f());
        })
        .is_err()
    {
        return None;
    }
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok()
}

/// 把托盘图标恢复回来：更新安装失败后调用——退出钩子已经把图标移除，而应用还要继续运行，
/// 不恢复的话「关闭收进托盘」的用户就找不到入口了。图标还在、从没创建过托盘或没有可用图标时
/// 什么都不做。必须在主线程调用（见 `build_tray`）。
pub fn restore(app: &AppHandle) -> tauri::Result<()> {
    let Some(state) = app.try_state::<TrayState>() else {
        return Ok(());
    };
    {
        let slot = match state.tray.lock() {
            Ok(guard) => guard,
            Err(_) => return Ok(()),
        };
        if slot.is_some() {
            return Ok(());
        }
    }
    // 创建图标期间不占着状态锁；创建完再放回去，重复恢复时只保留一个。
    let Some(tray) = build_tray(app)? else {
        return Ok(());
    };
    if let Ok(mut slot) = state.tray.lock() {
        if slot.is_none() {
            *slot = Some(tray);
        }
    }
    Ok(())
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

/// 菜单动作，由菜单项 id 解析而来。解析是纯函数，不启动应用也能单测。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    QuickAdd,
    Settings,
    Quit,
    GoTo(&'static str),
}

/// 把菜单项 id 解析成动作：`show` / `quick-add` / `goto:<page>` / `settings` / `quit`；其它值返回 None。
pub fn parse_menu_action(id: &str) -> Option<TrayCommand> {
    match id {
        "show" => Some(TrayCommand::Show),
        "quick-add" => Some(TrayCommand::QuickAdd),
        "settings" => Some(TrayCommand::Settings),
        "quit" => Some(TrayCommand::Quit),
        other => other
            .strip_prefix("goto:")
            .and_then(|page| PAGES.iter().find(|(known, _)| *known == page))
            .map(|(page, _)| TrayCommand::GoTo(page)),
    }
}

/// 菜单项 id 是否合法。菜单窗口经 IPC 报告的 id 先过这一关，其它值一律忽略。
pub fn is_menu_id(id: &str) -> bool {
    parse_menu_action(id).is_some()
}

/// 菜单项被选中。`id` 须先经 `is_menu_id` 校验（调试钩子与本模块内部调用直接传入已知 id）；
/// 解析不出动作的 id 在这里也不会有任何效果。
pub fn dispatch_menu_action(app: &AppHandle, id: &str) {
    match parse_menu_action(id) {
        Some(TrayCommand::Show) => show_main(app),
        Some(TrayCommand::QuickAdd) => {
            show_main(app);
            send_action(app, json!({ "action": "quick-add" }));
        }
        Some(TrayCommand::Settings) => {
            if in_recovery(app) {
                show_main(app);
                return;
            }
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = crate::commands::open_settings(handle.clone(), None, None).await
                {
                    crate::logging::error(&format!("从托盘打开设置失败：{}", error.message));
                }
            });
        }
        Some(TrayCommand::Quit) => request_quit(app),
        Some(TrayCommand::GoTo(page)) => {
            show_main(app);
            send_action(app, json!({ "action": "goto", "page": page }));
        }
        None => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_parse_to_commands() {
        assert_eq!(parse_menu_action("show"), Some(TrayCommand::Show));
        assert_eq!(parse_menu_action("quick-add"), Some(TrayCommand::QuickAdd));
        assert_eq!(parse_menu_action("settings"), Some(TrayCommand::Settings));
        assert_eq!(parse_menu_action("quit"), Some(TrayCommand::Quit));
        assert_eq!(
            parse_menu_action("goto:today"),
            Some(TrayCommand::GoTo("today"))
        );
        assert_eq!(
            parse_menu_action("goto:agent"),
            Some(TrayCommand::GoTo("agent"))
        );
    }

    #[test]
    fn unknown_menu_ids_are_rejected() {
        for id in [
            "",
            "goto",
            "goto:",
            "goto:settings",
            "goto:Today",
            " show",
            "show ",
            "quit!",
            "GOTO:today",
            "goto:today:x",
        ] {
            assert!(parse_menu_action(id).is_none(), "{id} 不应被识别为菜单动作");
            assert!(!is_menu_id(id), "{id} 不应是合法的菜单 id");
        }
    }

    /// 调试钩子报告的菜单 id 清单里，除「前往」分组本身的 `goto`（不带页面，只用于界面分组）之外，
    /// 每一项都必须能解析成动作——走查靠这份清单核对菜单条目。
    #[test]
    #[cfg(debug_assertions)]
    fn every_debug_menu_id_is_valid() {
        let ids = menu_ids();
        let actions: Vec<&String> = ids.iter().filter(|id| id.as_str() != "goto").collect();
        assert_eq!(actions.len(), 10);
        for id in actions {
            assert!(is_menu_id(id), "{id}");
        }
        assert!(!is_menu_id("goto"));
    }
}
