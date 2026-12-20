// Windows 发布构建不弹控制台。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--mcp-bridge") {
        std::process::exit(chronote_lib::run_mcp_bridge());
    }
    chronote_lib::run()
}
