//! 主窗口位置 / 大小 / 最大化状态的记忆（技术方案 §34，2027-01-01 所有者要求）。
//!
//! 存 `meta.win_geometry`（JSON，物理像素；meta 不进备份，换库 / 恢复后回到默认位置即可）。
//! 写入时机：移动 / 缩放事件防抖 800ms、窗口关闭请求（`CloseRequested`，此时前端还没来得及
//! 隐藏 / 销毁）、前端隐藏或销毁窗口前显式调用的 `window_geometry_save` 命令（托盘「退出」走
//! 销毁路径，`Destroyed` 事件里窗口已经没了，事件侧的保存来不及）、在线升级的 `before_exit`。
//! 恢复时机：setup 里数据库就绪之后、`show()` 之前（主窗口配置 `visible: false`，避免先按
//! 默认位置显示再跳一下）。恢复前校验窗口与任一显示器的相交范围，完全在屏幕外的位置丢弃，
//! 用回配置默认（1200×760 居中）——显示器拔掉 / 换布局后不至于找不到窗口。

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent,
};

use crate::AppState;

const META_KEY: &str = "win_geometry";
/// 防抖间隔：拖动 / 缩放过程中事件每帧都来，只在停顿后写一次 meta。
const SAVE_DEBOUNCE_MS: u64 = 800;
/// 恢复位置时，窗口与任一显示器相交部分必须两个方向都 ≥ 这个边长（物理像素），
/// 否则视为「整个在屏幕外」，丢弃保存的位置回默认（显示器拔掉 / 布局变了以后不至于找不到窗口）。
const MIN_VISIBLE_PX: i32 = 160;

/// 一条保存的窗口几何：外框位置与内部大小都是**物理像素**（和显示器 / `outer_position` 同一口径，
/// 不随 DPI 换算——恢复时原样 `set_position` / `set_size`，缩放比例变了也只差在原显示器上的大小）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Geometry {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    #[serde(default)]
    maximized: bool,
}

/// 显示器可见区域的纯数据形状（测试用；`Monitor` 本体不进测试，避免把窗口句柄拉进测试链接）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl MonitorRect {
    fn contains_part_of(&self, geom: &Geometry) -> bool {
        let left = geom.x.max(self.x);
        let top = geom.y.max(self.y);
        let right = (geom.x + geom.width).min(self.x + self.width);
        let bottom = (geom.y + geom.height).min(self.y + self.height);
        // 相交部分两个方向都要够宽：窗口贴着屏幕边缘只露出一条缝的恢复位置没有意义。
        right - left >= MIN_VISIBLE_PX && bottom - top >= MIN_VISIBLE_PX
    }
}

/// 解析 meta 里保存的几何 JSON：坏 JSON / 尺寸明显不对（< 400×300）返回 `None`。
fn parse_geometry(raw: &str) -> Option<Geometry> {
    let geom: Geometry = serde_json::from_str(raw).ok()?;
    if geom.width < 400 || geom.height < 300 || geom.width > 20_000 || geom.height > 20_000 {
        return None;
    }
    Some(geom)
}

/// 窗口矩形是否与任一显示器有足够大的相交部分。
fn visible_on_some_monitor(geom: &Geometry, monitors: &[MonitorRect]) -> bool {
    monitors.iter().any(|m| m.contains_part_of(geom))
}

fn monitor_rects(monitors: &[Monitor]) -> Vec<MonitorRect> {
    monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            MonitorRect {
                x: position.x,
                y: position.y,
                width: size.width as i32,
                height: size.height as i32,
            }
        })
        .collect()
}

/// 从窗口读当前几何（最小化时 Windows 给的是屏幕外的占位坐标，跳过不写，保留上一次的值）。
fn geometry_of(window: &WebviewWindow) -> Option<Geometry> {
    if window.is_minimized().unwrap_or(true) {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    Some(Geometry {
        x: position.x,
        y: position.y,
        width: size.width as i32,
        height: size.height as i32,
        maximized: window.is_maximized().unwrap_or(false),
    })
}

/// 把几何写进 `meta`（best-effort：数据库锁被写事务占着就放弃，等防抖 / 下一次事件再写）。
fn save(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    save_window(&window)
}

/// [`save`] 的窗口版本（命令与事件侧共用）。返回是否真的写了。
pub(crate) fn save_window(window: &WebviewWindow) -> bool {
    let Some(geom) = geometry_of(window) else {
        return false;
    };
    let Ok(json) = serde_json::to_string(&geom) else {
        return false;
    };
    let state = window.app_handle().state::<AppState>();
    let Ok(mut db) = state.db.try_lock() else {
        return false;
    };
    db.meta_set(META_KEY, &json).is_ok()
}

/// 关闭请求（`CloseRequested`）与退出钩子用的立即保存：锁被占就交给防抖任务稍后再写。
pub(crate) fn save_best_effort(app: &AppHandle) {
    if !save(app) {
        schedule_save(app);
    }
}

/// 移动 / 缩放事件的防抖保存：in-flight 标记保证同一时刻最多一个后台任务，
/// 任务执行时读的是**当时的**几何，所以拖动结束后的最终位置一定会被写进去。
fn schedule_save(app: &AppHandle) {
    static PENDING: OnceLock<Mutex<bool>> = OnceLock::new();
    let pending = PENDING.get_or_init(|| Mutex::new(false));
    {
        let mut guard = match pending.lock() {
            Ok(guard) => guard,
            // 锁被毒化（保存线程 panic 过）：当作没有 in-flight，重新安排。
            Err(poisoned) => poisoned.into_inner(),
        };
        if *guard {
            return;
        }
        *guard = true;
    }
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("chronote-window-geom-save".to_string())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(SAVE_DEBOUNCE_MS));
            // 锁被毒化也无所谓：标志丢失只会让下一次事件多排一次保存
            *pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = false;
            save(&handle);
        });
    if spawned.is_err() {
        // 起不了线程（极端）：退回立即同步写一次，别把保存整个丢掉。
        save(app);
        if let Ok(mut guard) = pending.lock() {
            *guard = false;
        }
    }
}

/// 主窗口事件的保存钩子（setup 里挂在 main 上）：移动 / 缩放防抖保存，关闭请求立即保存。
pub(crate) fn handle_event(window: &WebviewWindow, event: &WindowEvent) {
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => schedule_save(window.app_handle()),
        WindowEvent::CloseRequested { .. } => save_best_effort(window.app_handle()),
        _ => {}
    }
}

/// 启动恢复（setup 里、`show()` 之前调用）：读 `meta.win_geometry`，校验显示器相交范围后
/// 原样恢复位置与大小；保存过最大化则再最大化。无论走哪条路径最后都 `show()`——主窗口配置
/// 是 `visible: false`，不恢复也要把窗口显示出来。
pub fn restore(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let maximized = (|| -> Option<bool> {
        let state = app.state::<AppState>();
        let raw = {
            let db = state.db.lock().ok()?;
            db.meta_get(META_KEY).ok()?.unwrap_or_default()
        };
        let geom = parse_geometry(&raw)?;
        let monitors = monitor_rects(&app.available_monitors().ok()?);
        if !visible_on_some_monitor(&geom, &monitors) {
            crate::logging::info("上次保存的窗口位置不在当前任何显示器范围内，改用默认位置");
            return None;
        }
        window
            .set_position(PhysicalPosition::new(geom.x, geom.y))
            .ok()?;
        window
            .set_size(PhysicalSize::new(geom.width as u32, geom.height as u32))
            .ok()?;
        Some(geom.maximized)
    })() == Some(true);
    if maximized {
        let _ = window.maximize();
    }
    let _ = window.show();
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: MonitorRect = MonitorRect {
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };
    // 副屏在主屏左侧、负坐标（Windows 常见布局）
    const LEFT: MonitorRect = MonitorRect {
        x: -1920,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn geom(x: i32, y: i32, width: i32, height: i32) -> Geometry {
        Geometry {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn parse_geometry_accepts_valid_and_defaults_maximized() {
        let parsed =
            parse_geometry(r#"{"x":100,"y":50,"width":1200,"height":760}"#).expect("合法几何");
        assert_eq!(parsed.x, 100);
        assert_eq!(parsed.width, 1200);
        assert!(!parsed.maximized, "缺 maximized 字段按 false（旧数据兼容）");
        let with_max =
            parse_geometry(r#"{"x":0,"y":0,"width":1920,"height":1080,"maximized":true}"#)
                .expect("带 maximized");
        assert!(with_max.maximized);
    }

    #[test]
    fn parse_geometry_rejects_rubbish_and_bad_sizes() {
        assert!(parse_geometry("not json").is_none());
        assert!(parse_geometry(r#"{"x":0,"y":0}"#).is_none(), "缺尺寸");
        assert!(
            parse_geometry(r#"{"x":0,"y":0,"width":10,"height":760}"#).is_none(),
            "宽度荒谬"
        );
        assert!(
            parse_geometry(r#"{"x":0,"y":0,"width":99999,"height":760}"#).is_none(),
            "宽度超过上限"
        );
    }

    #[test]
    fn geometry_on_primary_monitor_is_visible() {
        assert!(visible_on_some_monitor(
            &geom(100, 100, 1200, 760),
            &[PRIMARY]
        ));
    }

    #[test]
    fn geometry_on_negative_origin_monitor_is_visible() {
        assert!(visible_on_some_monitor(
            &geom(-1800, 100, 1200, 760),
            &[PRIMARY, LEFT]
        ));
    }

    #[test]
    fn mostly_offscreen_is_rejected_but_a_good_sliver_is_kept() {
        // 只露出 100px（< 160）：窗口拖到屏幕边缘只留一条缝的位置不值得恢复
        assert!(!visible_on_some_monitor(
            &geom(2560 - 100, 0, 1200, 760),
            &[PRIMARY]
        ));
        // 露出 200px：算有效位置
        assert!(visible_on_some_monitor(
            &geom(2560 - 200, 0, 1200, 760),
            &[PRIMARY]
        ));
    }

    #[test]
    fn fully_offscreen_is_rejected() {
        assert!(!visible_on_some_monitor(
            &geom(99_999, 99_999, 1200, 760),
            &[PRIMARY, LEFT]
        ));
        assert!(!visible_on_some_monitor(
            &geom(-30_000, -30_000, 1200, 760),
            &[PRIMARY, LEFT]
        ));
    }

    #[test]
    fn vertical_sliver_is_rejected_too() {
        // 横向够宽但纵向只露出一条：同样不可用
        assert!(!visible_on_some_monitor(
            &geom(500, 1440 - 80, 1200, 760),
            &[PRIMARY]
        ));
    }
}
