//! 应用日志与 panic 钩子（技术方案 §25.1）。
//!
//! - 日志文件：`<数据目录>/logs/app.log`，一行一条 `UTC 时间 [级别] 消息`；超过 1 MiB 改名为
//!   `app.log.1`（只留一份）。
//! - 只记事件与错误：**不写任务 / 笔记的标题与正文**；API Key 与各类令牌不进日志（红线 10）。
//! - 数据目录确定之前只进标准错误；调试构建始终把日志镜像到标准错误（真机走查靠它定位），
//!   发布构建只写文件。
//! - 写日志永远是「尽力而为」：任何失败都不影响功能。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 单个日志文件的上限；达到后改名轮转。
const MAX_BYTES: u64 = 1024 * 1024;
/// 轮转后的文件名（只保留这一份历史）。
const ROTATED: &str = "app.log.1";

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 数据目录确定后调用（越早越好：之后打开数据库失败也有记录）。记录日志目录并安装 panic 钩子；
/// 只有第一次调用生效。
pub fn init(data_dir: &Path) {
    let dir = data_dir.join("logs");
    if let Err(error) = std::fs::create_dir_all(&dir) {
        eprintln!("[chronote] 无法创建日志目录：{error}");
        return;
    }
    if LOG_DIR.set(dir).is_ok() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let location = info
                .location()
                .map(|where_| format!("{}:{}", where_.file(), where_.line()))
                .unwrap_or_else(|| "<未知位置>".to_string());
            write_line(
                "ERROR",
                &format!("panic at {location}: {}", payload_text(info)),
            );
            previous(info);
        }));
    }
    info(&format!("应用日志已启用（v{}）", env!("CARGO_PKG_VERSION")));
}

/// 日志目录（日志启用后才有）；诊断信息导出用。
pub fn log_dir() -> Option<&'static Path> {
    LOG_DIR.get().map(PathBuf::as_path)
}

pub fn info(message: &str) {
    write_line("INFO", message);
}

pub fn warn(message: &str) {
    write_line("WARN", message);
}

pub fn error(message: &str) {
    write_line("ERROR", message);
}

/// 页面把未捕获的错误交给应用日志（主窗口与设置窗口共用，技术方案 §25.1）。
/// 只传错误文本；界面零网络不变，这只是一次 IPC。
#[tauri::command]
pub fn client_log(level: String, message: String) {
    let message = message.trim();
    if message.is_empty() {
        return;
    }
    match level.as_str() {
        "error" => error(&format!("[页面] {message}")),
        "warn" => warn(&format!("[页面] {message}")),
        _ => info(&format!("[页面] {message}")),
    }
}

fn payload_text(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "（没有文字说明的 panic）".to_string()
    }
}

/// 一条日志只占一行：消息里的换行统一成「 | 」，每段两头的空白去掉。
fn flatten(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    for part in message
        .split(['\r', '\n'])
        .filter(|part| !part.trim().is_empty())
    {
        if !out.is_empty() {
            out.push_str(" | ");
        }
        out.push_str(part.trim());
    }
    out
}

fn write_line(level: &str, message: &str) {
    let flat = flatten(message);
    #[cfg(debug_assertions)]
    eprintln!("[chronote] {flat}");
    let Some(dir) = LOG_DIR.get() else {
        return;
    };
    let path = dir.join("app.log");
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() >= MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join(ROTATED));
    }
    let line = format!(
        "{} [{level}] {flat}{}",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ"),
        '\n'
    );
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(mut file) => {
            if let Err(error) = file.write_all(line.as_bytes()) {
                eprintln!("[chronote] 写应用日志失败：{error}");
            }
        }
        Err(error) => eprintln!("[chronote] 打不开应用日志文件：{error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_keeps_one_line_per_entry() {
        assert_eq!(flatten("单行"), "单行");
        assert_eq!(
            flatten("第一行\n第二行\r\n\r\n  第三行  "),
            "第一行 | 第二行 | 第三行"
        );
        assert_eq!(flatten(""), "");
        assert_eq!(flatten("\n\n"), "");
    }

    /// 日志目录启用前后（其它测试可能已经调用过 `init`）：写日志都不能 panic。
    #[test]
    fn writing_is_always_harmless() {
        info("测试日志");
        warn("测试日志\n带换行");
        error("测试日志");
    }

    /// panic 钩子把 panic 的位置与文字写进应用日志：用真实的 panic（接住，不影响测试结果）验证。
    /// `init` 只生效一次，所以日志目录是进程级的——本测试是唯一调用它的地方。
    #[test]
    fn panic_hook_writes_to_the_log() {
        let dir =
            std::env::temp_dir().join(format!("chronote-test-logging-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(&dir);
        let caught = std::panic::catch_unwind(|| panic!("走查用 panic {}", 1 + 1));
        assert!(caught.is_err());
        let log = std::fs::read_to_string(dir.join("logs").join("app.log")).unwrap_or_default();
        assert!(log.contains("应用日志已启用"), "{log}");
        assert!(log.contains("panic at "), "{log}");
        assert!(log.contains("logging.rs"), "{log}");
        assert!(log.contains("走查用 panic 2"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
