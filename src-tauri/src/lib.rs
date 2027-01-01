//! 时简 Chronote 应用壳（技术方案 1、5）：装配插件、打开数据库与快照、注册命令。
//! 只做装配，不写业务规则——规则在 chronote-core，持久化在 chronote-storage。

mod agent;
mod agent_process;
mod auto_backup;
mod capture;
mod commands;
mod diagnostics;
mod edam;
mod error;
mod export;
mod import;
mod logging;
mod mcp;
mod state;
mod thrift;
mod tools;
mod tray;
mod tray_menu;
mod updater;
mod web;
mod window_state;

use chronote_storage::Db;
use tauri::Manager;

use crate::state::AppState;

/// stdio 桥入口（`chronote --mcp-bridge`）：不初始化 Tauri 窗口，只转发 MCP 请求到本机服务。
pub fn run_mcp_bridge() -> i32 {
    mcp::run_mcp_bridge()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        // 单实例插件必须第一个注册（技术方案 5.6-1）：第二实例把已有窗口带到前台后退出。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        // 外链由系统浏览器打开（只在 Rust 侧经 open_external_link 校验 http/https 后调用）。
        .plugin(tauri_plugin_opener::init())
        // 文件选择 / 保存对话框只由前端经 dialog 插件打开，路径传给后端命令。
        .plugin(tauri_plugin_dialog::init())
        // 全局热键（快速捕获，技术方案 §26.2）：只在 Rust 侧注册与处理；插件的 JS 命令没有任何权限。
        // 插件的 setup 先于下面的 setup 运行，所以 setup 里就能注册热键。
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(capture::on_hotkey)
                .build(),
        )
        // 主窗口关闭后应用退出（设置窗口若还开着也一并关闭，不留在后台）。
        // 「关闭主窗口时收进托盘」开启时前端不会让窗口真正关闭（改为隐藏），不会走到这里。
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if window.label() == "main" {
                    tray::exit_app(window.app_handle());
                }
            }
        })
        .setup(|app| {
            // 数据目录：默认 Tauri app_local_data_dir（%LOCALAPPDATA%\com.chronote.app）。
            // 设置 CHRONOTE_DATA_DIR 时改用指定目录（测试隔离 / 便携场景）；空目录即首次启动：
            // 建库、建表、装载空快照 → 今日页空状态（AC-01）。
            let data_dir = match std::env::var_os("CHRONOTE_DATA_DIR") {
                Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir),
                _ => app.path().app_local_data_dir()?,
            };
            std::fs::create_dir_all(&data_dir)?;
            // 应用日志越早启用越好（技术方案 §25.1）：之后打开数据库失败也有记录。
            logging::init(&data_dir);
            let db_path = data_dir.join("chronote.db");
            // 数据无法打开（技术方案 7.5）：不删除、不改写任何现有文件——把 chronote.db* 改名保留在
            // 原处，新建空库，并进入恢复向导（从备份恢复 / 退出）。首次启动（没有旧文件）照常建库。
            let had_existing_files = ["chronote.db", "chronote.db-wal", "chronote.db-shm"]
                .iter()
                .any(|name| data_dir.join(name).exists());
            let (db, recovery) = match Db::open(&db_path) {
                Ok(db) => (db, None),
                Err(open_err) if had_existing_files => {
                    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
                    let quarantined =
                        chronote_storage::quarantine_database_files(&data_dir, &stamp).map_err(
                            |e| format!("无法保留无法打开的数据文件：{e}（原始错误：{open_err}）"),
                        )?;
                    let fresh = Db::open(&db_path).map_err(|e| {
                        format!("无法创建新的数据文件：{e}（原始错误：{open_err}）")
                    })?;
                    (fresh, Some(commands::recovery_info(quarantined)))
                }
                Err(e) => return Err(format!("无法打开数据：{e}").into()),
            };
            let snapshot = db
                .load_workspace()
                .map_err(|e| format!("无法读取数据：{e}"))?;
            app.manage(AppState::new(data_dir, db, snapshot, recovery));
            // 主窗口位置 / 大小 / 最大化记忆（技术方案 §34）：主窗口配置 visible: false，
            // 这里恢复（无效位置回默认）后再 show，避免先按默认位置显示再跳一下。
            window_state::restore(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                let hook_window = window.clone();
                window
                    .on_window_event(move |event| window_state::handle_event(&hook_window, event));
            }
            // 助手工具网关（本机回环；助手进程按需再拉起，未配置模型时不启动进程）。
            agent_process::init(app.handle());
            // 在线升级插件：配置来自 tauri.conf.json 的 plugins.updater（GitHub Releases + 内置公钥）。
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            // 可选本地 MCP：若上次已启用，按保存的端口与 Token 自动恢复（失败不影响应用启动）。
            mcp::auto_start(app.handle());
            // 在线升级：加载自动更新开关并启动后台自动检查 / 自动安装循环。
            updater::init(app.handle());
            // 当天的本地快照在后台线程创建，不拖慢启动（技术方案 §25.2）。
            auto_backup::spawn_startup(app.handle());
            // 系统托盘：图标 + 菜单；创建失败不影响主流程（只记日志）。
            if let Err(error) = tray::setup(app) {
                crate::logging::error(&format!("创建系统托盘失败：{error}"));
            }
            // 快速捕获：读设置并注册全局热键；注册不上不影响主流程（设置窗口里如实显示状态）。
            capture::init(app.handle());
            // 上次运行遗留的助手浏览器（主进程被强杀 / 崩溃时没来得及关）在后台清扫，不拖慢启动（技术方案 §24.3）。
            let sweep_handle = app.handle().clone();
            if let Err(error) = std::thread::Builder::new()
                .name("chronote-browser-sweep".to_string())
                .spawn(move || web::sweep_orphan(&sweep_handle))
            {
                crate::logging::error(&format!("无法启动助手浏览器清扫线程：{error}"));
            }
            Ok(())
        });
    // 调试构建额外注册测试钩子（让 note_update / 关联写命令返回 storage 错误，用于真机验证 AC-15、AC-22；外链试运行）；发布构建不含。
    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::view_today,
        commands::view_tasks,
        commands::view_plan_day,
        commands::view_plan_week,
        commands::view_review,
        commands::view_notes,
        commands::workspace_snapshot,
        commands::task_create,
        commands::task_update,
        commands::task_set_status,
        commands::task_set_date,
        commands::task_trash,
        commands::note_get,
        commands::note_search,
        commands::note_create,
        commands::note_update,
        commands::note_revisions,
        commands::note_revision_get,
        commands::note_revision_restore,
        commands::note_trash,
        commands::notebook_create,
        commands::notebook_rename,
        commands::notebook_delete,
        commands::note_move,
        commands::note_tags_set,
        commands::tag_rename,
        commands::tag_delete,
        commands::note_preview,
        commands::open_external_link,
        commands::backup_create,
        commands::backup_inspect,
        commands::backup_restore,
        commands::startup_status,
        commands::flush_main,
        commands::flush_respond,
        commands::focus_main_window,
        commands::goto_page,
        commands::view_task_links,
        commands::view_note_links,
        commands::note_link_add,
        commands::note_link_remove,
        commands::saved_searches_get,
        commands::saved_searches_set,
        commands::link_add,
        commands::link_remove,
        commands::task_create_linked,
        commands::view_trash,
        commands::task_restore,
        commands::task_purge,
        commands::note_restore,
        commands::note_purge,
        commands::settings_get,
        commands::window_geometry_save,
        commands::notes_layout_set,
        commands::theme_set,
        commands::open_settings,
        commands::settings_take_open,
        agent::agent_settings_get,
        agent::agent_settings_set,
        agent::agent_get_state,
        agent::agent_clear_session,
        agent::agent_send_message,
        agent::agent_regenerate,
        agent::agent_export_conversation,
        agent::agent_session_new,
        agent::agent_session_switch,
        agent::agent_session_delete,
        agent::agent_stop,
        agent::agent_resolve_confirmation,
        agent::agent_pending_confirmations,
        agent::agent_test_connection,
        agent::mcp_config_set,
        agent::mcp_regenerate_token,
        agent::agent_tools_set,
        updater::updates_get_status,
        updater::updates_check,
        updater::updates_open_releases_page,
        auto_backup::auto_backup_status_get,
        auto_backup::auto_backup_enabled_set,
        auto_backup::auto_backup_run_now,
        diagnostics::diagnostics_export,
        export::note_export_markdown,
        export::notes_export_all,
        import::notes_import_enex,
        import::evernote_notebooks,
        import::notes_import_evernote,
        logging::client_log,
        commands::tray_close_set,
        tray_menu::tray_menu_ready,
        tray_menu::tray_menu_select,
        tray_menu::tray_menu_close,
        tray_menu::tray_menu_resize,
        capture::capture_settings_get,
        capture::capture_settings_set,
        capture::capture_open,
        capture::capture_hide,
        capture::capture_ready,
        commands::debug_set_fail_note_save,
        commands::debug_set_dry_open_external,
        commands::debug_take_opened_external,
        commands::debug_set_fail_link_write,
        commands::debug_set_fail_backup,
        commands::debug_set_fail_pre_restore,
        commands::debug_set_backup_delay,
        commands::debug_set_dialog_path,
        commands::debug_take_dialog_path,
        commands::debug_seed_perf_data,
        commands::debug_bench_snapshot,
        tray::debug_tray_info,
        tray::debug_tray_open_menu,
        tray::debug_tray_menu_action,
        tray::debug_tray_click,
        tray::debug_main_window_state,
        tray_menu::debug_tray_menu_state,
        capture::debug_capture_state,
        capture::debug_capture_hotkey
    ]);
    #[cfg(not(debug_assertions))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::view_today,
        commands::view_tasks,
        commands::view_plan_day,
        commands::view_plan_week,
        commands::view_review,
        commands::view_notes,
        commands::workspace_snapshot,
        commands::task_create,
        commands::task_update,
        commands::task_set_status,
        commands::task_set_date,
        commands::task_trash,
        commands::note_get,
        commands::note_search,
        commands::note_create,
        commands::note_update,
        commands::note_revisions,
        commands::note_revision_get,
        commands::note_revision_restore,
        commands::note_trash,
        commands::notebook_create,
        commands::notebook_rename,
        commands::notebook_delete,
        commands::note_move,
        commands::note_tags_set,
        commands::tag_rename,
        commands::tag_delete,
        commands::note_preview,
        commands::open_external_link,
        commands::backup_create,
        commands::backup_inspect,
        commands::backup_restore,
        commands::startup_status,
        commands::flush_main,
        commands::flush_respond,
        commands::focus_main_window,
        commands::goto_page,
        commands::view_task_links,
        commands::view_note_links,
        commands::note_link_add,
        commands::note_link_remove,
        commands::saved_searches_get,
        commands::saved_searches_set,
        commands::link_add,
        commands::link_remove,
        commands::task_create_linked,
        commands::view_trash,
        commands::task_restore,
        commands::task_purge,
        commands::note_restore,
        commands::note_purge,
        commands::settings_get,
        commands::window_geometry_save,
        commands::notes_layout_set,
        commands::theme_set,
        commands::open_settings,
        commands::settings_take_open,
        agent::agent_settings_get,
        agent::agent_settings_set,
        agent::agent_get_state,
        agent::agent_clear_session,
        agent::agent_send_message,
        agent::agent_regenerate,
        agent::agent_export_conversation,
        agent::agent_session_new,
        agent::agent_session_switch,
        agent::agent_session_delete,
        agent::agent_stop,
        agent::agent_resolve_confirmation,
        agent::agent_pending_confirmations,
        agent::agent_test_connection,
        agent::mcp_config_set,
        agent::mcp_regenerate_token,
        agent::agent_tools_set,
        updater::updates_get_status,
        updater::updates_check,
        updater::updates_open_releases_page,
        auto_backup::auto_backup_status_get,
        auto_backup::auto_backup_enabled_set,
        auto_backup::auto_backup_run_now,
        diagnostics::diagnostics_export,
        export::note_export_markdown,
        export::notes_export_all,
        import::notes_import_enex,
        import::evernote_notebooks,
        import::notes_import_evernote,
        logging::client_log,
        commands::tray_close_set,
        tray_menu::tray_menu_ready,
        tray_menu::tray_menu_select,
        tray_menu::tray_menu_close,
        tray_menu::tray_menu_resize,
        capture::capture_settings_get,
        capture::capture_settings_set,
        capture::capture_open,
        capture::capture_hide,
        capture::capture_ready
    ]);
    let result = builder.run(tauri::generate_context!());
    if let Err(err) = result {
        crate::logging::error(&format!("启动失败：{err}"));
        std::process::exit(1);
    }
}
