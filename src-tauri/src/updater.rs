//! 在线升级（Tauri Updater）：启动后自动检查、自动下载校验、自动安装并重启。
//!
//! 安全与数据保护：
//! - 只信任 `tauri.conf.json` 配置的官方发布端点（GitHub Releases `latest.json`）与内置公钥；
//!   更新包必须通过 minisign 签名校验才会安装。前端不直接联网。
//! - 安装前通过 `flush_main_window` 请求主窗口完成未保存编辑（复用备份 / 恢复的跨窗口保存握手）；
//!   若用户取消保存流程，则中止本次安装并如实记录错误，不静默丢弃内容。
//! - 设置 `meta.updates_auto` 控制是否启动后自动检查（默认开启）；手动「检查更新」始终可用。
//! - Windows 上安装由 Tauri Updater 启动 NSIS 安装器（passive：仅显示进度条，无需交互），
//!   应用随后退出，安装器以 `/R` 自动重新启动新版本。退出收尾（移除托盘图标、停浏览器与助手进程）
//!   挂在更新器的 `on_before_exit` 钩子上（`build_updater` → `before_exit`）：插件启动安装器后直接结束进程，
//!   `install()` 之后的代码在 Windows 上走不到（技术方案 §24.1）。

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chronote_core::clock::{Clock, SystemClock};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::commands::flush_main_window;
use crate::error::IpcError;
use crate::state::AppState;
use crate::tools::{db_meta_get, db_meta_set};

const META_AUTO_UPDATE: &str = "updates_auto";
const META_LAST_CHECK: &str = "updates_last_check_at";

/// 发布页面：更新失败时手动下载安装包、回滚旧版本的入口。地址只放在 Rust 侧（`ui/src` 不出现 URL 字面量）；
/// 与 `tauri.conf.json` 里 `plugins.updater` 的端点同源。
const RELEASES_PAGE: &str = "https://github.com/lomehong/Chronote/releases";

/// 自动检查间隔（6 小时）；调试构建可用 `CHRONOTE_UPDATE_INTERVAL_MS` 缩短以便测试。
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// 启动后首次自动检查延迟；避免与首屏加载抢时间。
const INITIAL_DELAY: Duration = Duration::from_secs(4);

/// 更新请求建立连接的上限。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// 更新请求连续收不到数据的上限（卡死即失败，不拖到总超时）。
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
/// 单次更新请求总时长兜底：慢速链路上只要持续推进就能下完，不再用 300 秒硬上限掐断。
const REQUEST_TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// 下载遇到网络层错误（连接失败 / 超时 / 被重置 / 非 2xx）时的总尝试次数。
const DOWNLOAD_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    pub current_version: String,
    pub auto_update: bool,
    /// idle | checking | up_to_date | available | downloading | installing | error
    pub state: String,
    pub available_version: Option<String>,
    pub notes: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    /// 0..1；总大小未知时为 None
    pub progress: Option<f64>,
    pub message: String,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    /// 本次检查 / 安装是否由用户手动触发（自动检查的失败不弹主窗口错误提示）
    pub manual: bool,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        UpdateStatus {
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            auto_update: true,
            state: "idle".to_string(),
            available_version: None,
            notes: None,
            downloaded_bytes: 0,
            total_bytes: None,
            progress: None,
            message: "尚未检查更新".to_string(),
            last_checked_at: None,
            last_error: None,
            manual: false,
        }
    }
}

fn update_error(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "update_error",
        message: message.into(),
        field: None,
        rule: None,
    }
}

/// 把错误链每一层的原因串起来。reqwest 的顶层文案只有「error sending request for url (…)」，
/// 真正原因（连接超时 / 连接被重置 / DNS 失败）在 `source()` 里，不展开用户无从判断。
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut parts = vec![error.to_string()];
    let mut source = error.source();
    while let Some(current) = source {
        let text = current.to_string();
        if !parts.contains(&text) {
            parts.push(text);
        }
        source = current.source();
    }
    parts.join(" ← ")
}

/// 是否为网络层错误（请求没发出去 / 没读完 / 非 2xx）：可以重试，并给用户网络提示；
/// 签名、解析类错误不重试、不提示网络。
fn is_network_error(error: &tauri_plugin_updater::Error) -> bool {
    matches!(
        error,
        tauri_plugin_updater::Error::Reqwest(_) | tauri_plugin_updater::Error::Network(_)
    )
}

/// 是否为签名校验错误（签名与内置公钥不匹配 / 签名格式不对）：不重试，提示用户安装包未被安装。
fn is_signature_error(error: &tauri_plugin_updater::Error) -> bool {
    matches!(
        error,
        tauri_plugin_updater::Error::Minisign(_)
            | tauri_plugin_updater::Error::Base64(_)
            | tauri_plugin_updater::Error::SignatureUtf8(_)
    )
}

/// 面向用户的更新错误文案：展开根因；网络层错误与签名错误分别附带说明。
fn describe_update_error(prefix: &str, error: &tauri_plugin_updater::Error) -> String {
    let mut text = format!("{prefix}：{}", error_chain(error));
    if is_network_error(error) {
        text.push_str(
            "（请检查网络或系统代理后重试；仍失败可到 GitHub Releases 页面手动下载安装包）",
        );
    } else if is_signature_error(error) {
        text.push_str("（安装包未通过内置公钥的签名校验，已拒绝安装；请稍后重试或从 GitHub Releases 重新下载）");
    }
    text
}

/// 安装阶段的错误文案：说明更新没有安装、应用仍可继续使用，以及接下来可以怎么做。
fn describe_install_error(error: &tauri_plugin_updater::Error) -> String {
    format!(
        "安装更新失败：{}（更新没有安装，应用仍可继续使用；可以稍后重新检查更新，或到发布页面手动下载安装包。\
         如果系统弹出过权限确认并且被取消了，请重试并在提示时选择允许）",
        error_chain(error)
    )
}

/// 更新器启动安装器之前的退出收尾（`UpdaterBuilder::on_before_exit` 钩子，Windows）：移除托盘图标、注销
/// 快速捕获的全局热键、停掉助手浏览器与助手进程——与 `tray::exit_app` 相同的清理（`tray::cleanup`），
/// 只是进程的结束由插件负责（`install()` 随后 `std::process::exit(0)`，放在它后面的代码走不到）。
/// 助手进程必须停：`chronote-agent.exe` 是安装器要覆盖的文件之一。安装失败时应用继续运行，
/// 调用方把托盘图标与热键恢复回来（§26.2）。
///
/// 钩子在后台线程上运行，而托盘与它的隐藏窗口属于主线程，所以收尾派回主线程并等待（最多 3 秒）；
/// 主线程没接手就在当前线程做：进程马上结束，最坏只是那个隐藏窗口来不及销毁。
pub fn before_exit(app: &AppHandle) {
    let handle = app.clone();
    if crate::tray::run_on_main(app, move || crate::tray::cleanup(&handle)).is_some() {
        crate::logging::info(
            "在线升级退出收尾完成（主线程）：已移除托盘图标、注销快速捕获热键、关闭助手浏览器、停止助手进程",
        );
    } else {
        crate::logging::warn("在线升级退出收尾：主线程没有接手，在当前线程收尾");
        crate::tray::cleanup(app);
    }
}

fn status_snapshot(state: &AppState) -> UpdateStatus {
    state
        .update
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

fn publish(app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) -> UpdateStatus {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut guard = match state.update.lock() {
            Ok(guard) => guard,
            Err(_) => return UpdateStatus::default(),
        };
        f(&mut guard);
        guard.clone()
    };
    let _ = app.emit("update-status", snapshot.clone());
    snapshot
}

fn initial_delay() -> Duration {
    #[cfg(debug_assertions)]
    if let Ok(raw) = std::env::var("CHRONOTE_UPDATE_INITIAL_DELAY_MS") {
        if let Ok(ms) = raw.trim().parse::<u64>() {
            return Duration::from_millis(ms.min(60_000));
        }
    }
    INITIAL_DELAY
}

fn check_interval() -> Duration {
    #[cfg(debug_assertions)]
    if let Ok(raw) = std::env::var("CHRONOTE_UPDATE_INTERVAL_MS") {
        if let Ok(ms) = raw.trim().parse::<u64>() {
            return Duration::from_millis(ms.clamp(1_000, 6 * 60 * 60 * 1000));
        }
    }
    CHECK_INTERVAL
}

fn auto_update_enabled(state: &AppState) -> bool {
    db_meta_get(state, META_AUTO_UPDATE)
        .ok()
        .flatten()
        .map(|value| value != "0")
        .unwrap_or(true)
}

/// 应用启动时调用：同步自动更新开关并启动后台自动检查循环。
pub fn init(app: &AppHandle) {
    let state = app.state::<AppState>();
    let auto = auto_update_enabled(&state);
    let last_checked = db_meta_get(&state, META_LAST_CHECK).ok().flatten();
    if let Ok(mut status) = state.update.lock() {
        status.auto_update = auto;
        status.last_checked_at = last_checked;
    }
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(initial_delay()).await;
        loop {
            // 搭更新循环的便车：应用常驻托盘好几天时，每醒来一次检查一次当天该不该做本地快照。
            crate::auto_backup::run_if_due(&app_handle);
            let (auto, recovery_required) = {
                let state = app_handle.state::<AppState>();
                let auto = state
                    .update
                    .lock()
                    .map(|status| status.auto_update)
                    .unwrap_or(false);
                let recovery = state
                    .recovery
                    .lock()
                    .map(|info| info.is_some())
                    .unwrap_or(false);
                (auto, recovery)
            };
            if auto && !recovery_required {
                let _ = run_cycle(&app_handle, false).await;
            }
            tokio::time::sleep(check_interval()).await;
        }
    });
}

fn build_updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, IpcError> {
    // 代理：更新请求用 reqwest 的默认代理策略，跟随系统 / 环境代理
    // （由根 Cargo.toml 里 reqwest 的 `system-proxy` feature 提供，结构守卫盯着）。
    // 超时不设单一总时长：连不上或卡死尽快失败，慢速但持续推进的下载允许慢慢下完。
    let exit_handle = app.clone();
    let builder = app
        .updater_builder()
        // Windows：插件启动安装器后直接结束进程——退出收尾挂在 on_before_exit 上（技术方案 §24.1）。
        .on_before_exit(move || before_exit(&exit_handle))
        .timeout(REQUEST_TOTAL_TIMEOUT)
        .configure_client(|client| {
            client
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(STALL_TIMEOUT)
        });
    #[cfg(debug_assertions)]
    let builder = {
        let mut builder = builder;
        // 仅调试构建：允许自动化用本地 mock 更新源验证完整流程（http 仅调试构建放行）。
        if let Ok(raw) = std::env::var("CHRONOTE_UPDATE_ENDPOINT") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let url = url::Url::parse(trimmed)
                    .map_err(|e| update_error(format!("更新端点地址不合法：{e}")))?;
                builder = builder
                    .endpoints(vec![url])
                    .map_err(|e| update_error(format!("更新失败：{e}")))?;
            }
        }
        if let Ok(raw) = std::env::var("CHRONOTE_UPDATE_PUBKEY") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                builder = builder.pubkey(trimmed.to_string());
            }
        }
        builder
    };
    builder
        .build()
        .map_err(|e| update_error(format!("更新失败：{e}")))
}

/// 执行一次检查 → 下载 → 校验 → 保存协调 → 安装 → 重启。
/// 手动触发时错误以 `Err` 返回；自动触发时错误写入状态并返回状态，不打扰调用方。
pub async fn run_cycle(app: &AppHandle, manual: bool) -> Result<UpdateStatus, IpcError> {
    let state = app.state::<AppState>();
    if state
        .update_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        if manual {
            return Err(IpcError {
                code: "update_busy",
                message: "正在检查或安装更新，请稍候".to_string(),
                field: None,
                rule: None,
            });
        }
        return Ok(status_snapshot(&state));
    }
    let result = run_cycle_inner(app, manual).await;
    state.update_running.store(false, Ordering::SeqCst);
    match result {
        Ok(status) => Ok(status),
        Err(err) => {
            let message = err.message.clone();
            let snapshot = publish(app, |status| {
                status.state = "error".to_string();
                status.last_error = Some(message.clone());
                status.message = message;
                status.progress = None;
            });
            if manual {
                Err(err)
            } else {
                Ok(snapshot)
            }
        }
    }
}

async fn run_cycle_inner(app: &AppHandle, manual: bool) -> Result<UpdateStatus, IpcError> {
    publish(app, |status| {
        status.manual = manual;
        status.state = "checking".to_string();
        status.message = "正在检查更新…".to_string();
        status.available_version = None;
        status.notes = None;
        status.downloaded_bytes = 0;
        status.total_bytes = None;
        status.progress = None;
        status.last_error = None;
    });

    let updater = build_updater(app)?;
    let checked = updater
        .check()
        .await
        .map_err(|e| update_error(describe_update_error("检查更新失败", &e)))?;
    let checked_at = SystemClock.stamp();
    let state = app.state::<AppState>();
    let _ = db_meta_set(&state, META_LAST_CHECK, &checked_at);

    let Some(update) = checked else {
        return Ok(publish(app, |status| {
            status.state = "up_to_date".to_string();
            status.available_version = None;
            status.notes = None;
            status.downloaded_bytes = 0;
            status.total_bytes = None;
            status.progress = None;
            status.last_error = None;
            status.last_checked_at = Some(checked_at);
            status.message = "当前已是最新版本".to_string();
        }));
    };

    let version = update.version.clone();
    let notes = update.body.clone();
    publish(app, |status| {
        status.state = "available".to_string();
        status.available_version = Some(version.clone());
        status.notes = notes.clone();
        status.downloaded_bytes = 0;
        status.total_bytes = None;
        status.progress = None;
        status.last_checked_at = Some(checked_at.clone());
        status.message = format!("发现新版本 v{version}，准备自动更新…");
    });
    publish(app, |status| {
        status.state = "downloading".to_string();
        status.message = format!("正在下载更新 v{version}…");
    });

    let bytes = download_with_retry(app, &update, &version).await?;

    let total_bytes = bytes.len() as u64;
    publish(app, |status| {
        status.state = "installing".to_string();
        status.downloaded_bytes = total_bytes;
        status.total_bytes = Some(total_bytes);
        status.progress = Some(1.0);
        status.message = format!("正在准备安装更新 v{version}…");
    });

    // 安装会退出应用：先让主窗口完成未保存编辑（保存失败 / 用户取消则不安装）。
    let allowed = flush_main_window(app)
        .await
        .map_err(|e| update_error(format!("更新未安装：{}", e.message)))?;
    if !allowed {
        return Err(IpcError {
            code: "update_cancelled",
            message: "更新未安装：主窗口还有未保存的修改未被处理".to_string(),
            field: None,
            rule: None,
        });
    }

    publish(app, |status| {
        status.state = "installing".to_string();
        status.message = format!("正在安装更新 v{version}，应用即将重启…");
    });

    // Windows：插件的 install() 先跑退出收尾（build_updater 里挂的 on_before_exit → before_exit），再启动安装器
    // （passive + /R 自动重启新版本），随后直接结束进程——正常情况下不会走到下面。
    // 只有安装器没能启动时它才返回错误（插件 2.11.0 起；2.10.1 是无条件退出）。
    if let Err(error) = update.install(bytes) {
        // 退出收尾已经跑过：托盘图标被移除了，而应用还要继续运行——在主线程上把图标恢复回来。
        let handle = app.clone();
        match crate::tray::run_on_main(app, move || crate::tray::restore(&handle)) {
            Some(Ok(())) => {}
            Some(Err(tray_error)) => {
                crate::logging::error(&format!("更新安装失败后恢复托盘图标失败：{tray_error}"));
            }
            None => crate::logging::error("更新安装失败后没能回到主线程恢复托盘图标"),
        }
        // 快速捕获的全局热键同样在退出收尾里注销了：应用继续运行，按设置重新注册。
        crate::capture::apply(app);
        // 独立的错误码：前端据此把提示标题写成「安装更新失败」而不是「检查更新失败」。
        return Err(IpcError {
            code: "update_install_failed",
            message: describe_install_error(&error),
            field: None,
            rule: None,
        });
    }

    // 非 Windows 平台（install() 返回后进程仍在）的显式重启：先移除托盘图标，否则会留下幽灵图标（技术方案 §23）。
    crate::tray::remove(app);
    app.restart();
}

/// 下载更新包。网络层错误自动重试（每次从头下载）；仍失败则返回带根因与排查提示的错误。
async fn download_with_retry(
    app: &AppHandle,
    update: &tauri_plugin_updater::Update,
    version: &str,
) -> Result<Vec<u8>, IpcError> {
    let mut attempt = 1;
    loop {
        let mut downloaded: u64 = 0;
        let mut last_emit = Instant::now();
        let mut last_pct: i64 = -1;
        let outcome = update
            .download(
                |chunk_len, total| {
                    downloaded = downloaded.saturating_add(chunk_len as u64);
                    let pct = total
                        .filter(|total| *total > 0)
                        .map(|total| ((downloaded as f64 / total as f64) * 100.0).floor() as i64)
                        .unwrap_or(-1);
                    let done = total.map(|total| downloaded >= total).unwrap_or(false);
                    if done || pct != last_pct || last_emit.elapsed() >= Duration::from_millis(120)
                    {
                        last_pct = pct;
                        last_emit = Instant::now();
                        publish(app, |status| {
                            status.state = "downloading".to_string();
                            status.downloaded_bytes = downloaded;
                            status.total_bytes = total;
                            status.progress = total
                                .filter(|total| *total > 0)
                                .map(|total| (downloaded as f64 / total as f64).clamp(0.0, 1.0));
                            status.message = format!("正在下载更新 v{version}…");
                        });
                    }
                },
                || {},
            )
            .await;
        match outcome {
            Ok(bytes) => return Ok(bytes),
            Err(error) if attempt < DOWNLOAD_ATTEMPTS && is_network_error(&error) => {
                publish(app, |status| {
                    status.downloaded_bytes = 0;
                    status.total_bytes = None;
                    status.progress = None;
                    status.message =
                        format!("下载中断，正在重试（{attempt}/{DOWNLOAD_ATTEMPTS}）…");
                });
                tokio::time::sleep(Duration::from_secs(2 * u64::from(attempt))).await;
                attempt += 1;
            }
            Err(error) => {
                return Err(update_error(describe_update_error(
                    "下载或校验更新失败",
                    &error,
                )));
            }
        }
    }
}

// ---------- IPC 命令 ----------

#[tauri::command]
pub fn updates_get_status(state: tauri::State<'_, AppState>) -> UpdateStatus {
    status_snapshot(&state)
}

#[tauri::command]
pub async fn updates_set_auto(app: AppHandle, auto_update: bool) -> Result<UpdateStatus, IpcError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        db_meta_set(
            &state,
            META_AUTO_UPDATE,
            if auto_update { "1" } else { "0" },
        )?;
        Ok(publish(&app, |status| {
            status.auto_update = auto_update;
        }))
    })
    .await
    .map_err(|e| update_error(format!("后台保存更新设置失败：{e}")))?
}

#[tauri::command]
pub async fn updates_check(app: AppHandle) -> Result<UpdateStatus, IpcError> {
    run_cycle(&app, true).await
}

/// 在系统浏览器里打开发布页面（更新失败时的手动下载 / 回滚入口）。
#[tauri::command]
pub fn updates_open_releases_page(app: AppHandle) -> Result<(), IpcError> {
    crate::commands::open_external_link(app, RELEASES_PAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_status_reports_current_version() {
        let status = UpdateStatus::default();
        assert_eq!(status.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(status.state, "idle");
        assert!(status.auto_update);
        assert!(status.last_error.is_none());
    }

    #[test]
    fn delays_default_and_debug_overrides_are_bounded() {
        assert!(check_interval() >= Duration::from_secs(1));
        assert!(initial_delay() <= Duration::from_secs(60));
    }

    #[test]
    fn error_chain_lists_each_cause_once() {
        #[derive(Debug)]
        struct Layer(&'static str, Option<Box<dyn std::error::Error>>);
        impl std::fmt::Display for Layer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.0)
            }
        }
        impl std::error::Error for Layer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                self.1.as_deref()
            }
        }

        let nested = Layer("middle", Some(Box::new(Layer("root cause", None))));
        assert_eq!(
            error_chain(&Layer("top", Some(Box::new(nested)))),
            "top ← middle ← root cause"
        );
        assert_eq!(
            error_chain(&Layer("same", Some(Box::new(Layer("same", None))))),
            "same"
        );
        assert_eq!(error_chain(&Layer("alone", None)), "alone");
    }

    #[test]
    fn network_errors_are_retryable_and_carry_a_hint() {
        let network = tauri_plugin_updater::Error::Network("503".to_string());
        assert!(is_network_error(&network));
        let text = describe_update_error("下载或校验更新失败", &network);
        assert!(text.starts_with("下载或校验更新失败：`503`"));
        assert!(text.contains("请检查网络或系统代理"));
        assert!(!text.contains("签名校验"));
    }

    #[test]
    fn signature_errors_are_not_retried_and_say_so() {
        let signature = tauri_plugin_updater::Error::SignatureUtf8("x".to_string());
        assert!(is_signature_error(&signature));
        assert!(!is_network_error(&signature));
        let text = describe_update_error("下载或校验更新失败", &signature);
        assert!(text.contains("未通过内置公钥的签名校验"));
        assert!(!text.contains("请检查网络或系统代理"));

        let other = tauri_plugin_updater::Error::ReleaseNotFound;
        assert!(!is_network_error(&other));
        assert!(!is_signature_error(&other));
        assert_eq!(
            describe_update_error("检查更新失败", &other),
            "检查更新失败：Could not fetch a valid release JSON from the remote"
        );
    }

    #[test]
    fn install_errors_say_the_app_keeps_running() {
        let error = tauri_plugin_updater::Error::Io(std::io::Error::other("拒绝访问"));
        let text = describe_install_error(&error);
        assert!(text.starts_with("安装更新失败：拒绝访问"));
        assert!(text.contains("应用仍可继续使用"));
        assert!(text.contains("发布页面"));
    }

    #[test]
    fn releases_page_matches_the_updater_source() {
        assert!(RELEASES_PAGE.starts_with("https://"));
        assert!(RELEASES_PAGE.ends_with("/lomehong/Chronote/releases"));
    }
}
