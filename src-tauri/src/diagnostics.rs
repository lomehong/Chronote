//! 诊断信息导出（技术方案 §25.3）：把排查问题需要的现场整理成一个 JSON 文件，写到用户指定的位置。
//! **不上传任何东西**；也不含 API Key、令牌与任务 / 笔记内容。

use std::path::Path;
use std::sync::OnceLock;

use chrono::Utc;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::error::IpcError;
use crate::state::AppState;
use crate::tools::db_meta_get;

/// 日志尾部保留的行数。
const TAIL_LINES: usize = 200;
/// 导出文件里出现的更新器插件版本（排查升级问题时要知道）。
const UPDATER_PLUGIN_VERSION: &str = "2.14.1";

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsExported {
    pub path: String,
    pub bytes: u64,
    /// 收集过程中遇到的、不影响导出的问题（例如某个文件读不了）
    pub warnings: Vec<String>,
}

/// 把诊断信息写到 `path`。
pub fn export(app: &AppHandle, path: &Path) -> Result<DiagnosticsExported, IpcError> {
    let state = app.state::<AppState>();
    let api_key = db_meta_get(&state, "agent_api_key")
        .ok()
        .flatten()
        .unwrap_or_default();
    let (report, warnings) = build(app, std::slice::from_ref(&api_key));
    let text = serde_json::to_string_pretty(&report)
        .map_err(|e| IpcError::storage(format!("生成诊断信息失败：{e}")))?;
    let bytes = text.len() as u64;
    std::fs::write(path, text).map_err(|e| {
        IpcError::storage(format!("无法写入诊断信息文件（{}）：{e}", path.display()))
    })?;
    Ok(DiagnosticsExported {
        path: path.display().to_string(),
        bytes,
        warnings,
    })
}

/// 文件的最后 `TAIL_LINES` 行；读不了时返回 None。
fn tail(path: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    Some(
        lines[start..]
            .iter()
            .map(|line| (*line).to_string())
            .collect(),
    )
}

fn file_bytes(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.len())
}

fn dir_entries(dir: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<(String, u64)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let bytes = entry.metadata().ok().map(|meta| meta.len())?;
            Some((entry.file_name().to_string_lossy().to_string(), bytes))
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items
        .into_iter()
        .map(|(name, bytes)| json!({ "name": name, "bytes": bytes }))
        .collect()
}

/// 环境变量里以 `CHRONOTE_` 开头的**名字**（不含值）。
fn chronote_env_names() -> Vec<String> {
    let mut names: Vec<String> = std::env::vars_os()
        .map(|(key, _)| key.to_string_lossy().to_string())
        .filter(|key| key.starts_with("CHRONOTE_"))
        .collect();
    names.sort();
    names
}

fn looks_like_token_patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            r"(?i)Bearer\s+[A-Za-z0-9._~+/=-]{8,}",
            r"\b[0-9a-fA-F]{32,}\b",
        ]
        .iter()
        .filter_map(|source| Regex::new(source).ok())
        .collect()
    })
}

/// 脱敏：已知的机密原文、`Bearer` 令牌、32 位以上的十六进制串一律换成 `***`。
fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        out = out.replace(secret.as_str(), "***");
    }
    for pattern in looks_like_token_patterns() {
        out = pattern.replace_all(&out, "***").into_owned();
    }
    out
}

fn redacted_tail(path: &Path, secrets: &[String]) -> Option<Vec<String>> {
    tail(path).map(|lines| lines.iter().map(|line| redact(line, secrets)).collect())
}

/// 组装诊断内容。`secrets` 是已知的机密原文（API Key），导出前会被抹掉。
fn build(app: &AppHandle, secrets: &[String]) -> (Value, Vec<String>) {
    let mut warnings = Vec::new();
    let state = app.state::<AppState>();
    let data_dir = state.data_dir.clone();

    let (schema_version, quick_check, last_backup_at, auto_backup) = {
        let mut tuple = (String::new(), String::new(), None, Value::Null);
        match state.db.lock() {
            Ok(db) => {
                tuple.0 = db.schema_version().ok().flatten().unwrap_or_default();
                tuple.1 = db
                    .quick_check_text()
                    .unwrap_or_else(|e| format!("自检失败：{e}"));
                tuple.2 = db.meta_get("last_backup_at").ok().flatten();
            }
            Err(_) => warnings.push("数据库连接暂不可用".to_string()),
        }
        match crate::auto_backup::auto_backup_status_get(app.clone()) {
            Ok(status) => tuple.3 = serde_json::to_value(status).unwrap_or(Value::Null),
            Err(error) => warnings.push(format!("读取快照状态失败：{}", error.message)),
        }
        tuple
    };

    let snapshot = state
        .snapshot
        .read()
        .map(|workspace| {
            json!({
                "tasks": workspace.tasks.len(),
                "notes": workspace.notes.len(),
                "links": workspace.links.len(),
                "trashed_tasks": workspace.tasks.iter().filter(|task| task.deleted_at.is_some()).count(),
                "trashed_notes": workspace.notes.iter().filter(|note| note.deleted_at.is_some()).count(),
            })
        })
        .unwrap_or(Value::Null);

    let settings = crate::agent::load_provider_settings(&state).ok();
    let provider = settings
        .as_ref()
        .map(|s| s.provider.clone())
        .unwrap_or_default();
    let base_url = settings
        .as_ref()
        .map(|s| s.base_url.clone())
        .unwrap_or_default();
    let model = settings
        .as_ref()
        .map(|s| s.model.clone())
        .unwrap_or_default();
    let agent_configured = settings.as_ref().is_some_and(|s| s.configured());

    let update = state
        .update
        .lock()
        .ok()
        .and_then(|status| serde_json::to_value(status.clone()).ok())
        .unwrap_or(Value::Null);

    let agent_dir = data_dir.join("agent");
    let agent_log = agent_dir.join("agent.log");
    let sessions_dir = agent_dir.join("sessions");
    let browser_profile = agent_dir.join("browser-profile");
    let crashpad = data_dir.join("EBWebView").join("Crashpad").join("Reports");

    let mut db_files = Vec::new();
    for name in ["chronote.db", "chronote.db-wal", "chronote.db-shm"] {
        if let Some(bytes) = file_bytes(&data_dir.join(name)) {
            db_files.push(json!({ "name": name, "bytes": bytes }));
        }
    }

    let app_log_section = crate::logging::log_dir()
        .map(|dir| dir.join("app.log"))
        .and_then(|path| {
            redacted_tail(&path, secrets)
                .map(|lines| json!({ "path": path.display().to_string(), "tail": lines }))
        });
    let agent_log_section = redacted_tail(&agent_log, secrets)
        .map(|lines| json!({ "path": agent_log.display().to_string(), "tail": lines }));

    let report = json!({
        "app": {
            "name": "时简 Chronote",
            "version": env!("CARGO_PKG_VERSION"),
            "debug_build": cfg!(debug_assertions),
            "os": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            "updater_plugin": UPDATER_PLUGIN_VERSION,
            "generated_at": Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        },
        "data": {
            "data_dir": data_dir.display().to_string(),
            "schema_version": schema_version,
            "quick_check": quick_check,
            "database_files": db_files,
            "counts": snapshot,
            "last_backup_at": last_backup_at,
            "auto_backup": auto_backup,
        },
        "update": update,
        "assistant": {
            "configured": agent_configured,
            "provider": provider,
            "base_url": redact(&base_url, secrets),
            "model": redact(&model, secrets),
            "api_key_set": secrets.first().is_some_and(|secret| !secret.is_empty()),
            "browser_available": crate::web::browser_availability(),
            "agent_log_bytes": file_bytes(&agent_log),
            "sessions_dir_bytes": dir_total_bytes(&sessions_dir),
            "browser_profile_dir_bytes": dir_total_bytes(&browser_profile),
        },
        "logs": { "app": app_log_section, "agent": agent_log_section },
        "crash_dumps": {
            "dir": crashpad.display().to_string(),
            "files": dir_entries(&crashpad),
        },
        "environment": { "chronote_variable_names": chronote_env_names() },
        "collection_warnings": warnings,
    });
    (report, warnings)
}

/// 目录下所有文件的总字节数（不跟随目录链接；读不了的条目跳过）。
fn dir_total_bytes(dir: &Path) -> Option<u64> {
    fn walk(dir: &Path, total: &mut u64) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                walk(&path, total);
            } else if let Ok(meta) = entry.metadata() {
                *total += meta.len();
            }
        }
    }
    if !dir.exists() {
        return None;
    }
    let mut total = 0;
    walk(dir, &mut total);
    Some(total)
}

#[tauri::command]
pub async fn diagnostics_export(
    app: AppHandle,
    path: String,
) -> Result<DiagnosticsExported, IpcError> {
    if path.trim().is_empty() {
        return Err(IpcError {
            code: "validation",
            message: "请选择诊断信息的保存位置".to_string(),
            field: None,
            rule: None,
        });
    }
    let target = std::path::PathBuf::from(path.trim());
    tauri::async_runtime::spawn_blocking(move || export(&app, &target))
        .await
        .map_err(|e| IpcError::storage(format!("后台导出任务失败：{e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_removes_known_secrets_bearer_tokens_and_long_hex() {
        let secrets = vec!["sk-secret-1234567890".to_string(), String::new()];
        let text = "key=sk-secret-1234567890 auth=Bearer abcDEF123456 id=01a2a83e-b8ba-745e-aa7f-e9707c50617a token=0123456789abcdef0123456789abcdef short=abcd1234";
        let out = redact(text, &secrets);
        assert!(!out.contains("sk-secret"));
        assert!(!out.contains("abcDEF123456"));
        assert!(!out.contains("0123456789abcdef0123456789abcdef"));
        // 对象 id（带连字符的短段）与短的十六进制串不是机密，保留。
        assert!(out.contains("01a2a83e-b8ba-745e-aa7f-e9707c50617a"));
        assert!(out.contains("short=abcd1234"));
        assert!(out.contains("key=***"));
        assert!(out.contains("token=***"));
    }

    #[test]
    fn redact_keeps_ordinary_text() {
        let text = "[2026-12-24T13:00:00.000Z] [INFO] 本地快照已创建：C:\\Users\\me\\backups\\chronote-auto-20261224-080000.json";
        assert_eq!(redact(text, &[]), text);
    }

    #[test]
    fn tail_returns_the_last_lines_only() {
        let dir =
            std::env::temp_dir().join(format!("chronote-test-diag-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.log");
        let content: String = (1..=250)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, &content).unwrap();
        let lines = tail(&path).unwrap();
        assert_eq!(lines.len(), TAIL_LINES);
        assert_eq!(lines[0], "line 51");
        assert_eq!(lines[TAIL_LINES - 1], "line 250");
        assert!(tail(&dir.join("missing.log")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
