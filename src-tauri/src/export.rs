//! Markdown 导出（技术方案 §26.3）：把笔记写成用户指定位置的 `.md` 文件。
//!
//! **只写用户选定的位置，不上传**；不改动数据库；不含历史版本、关联，也不含回收站里的笔记。
//! 「导出全部」时文件夹里已有的文件一律不覆盖（重名顺延）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use chronote_storage::{write_text_atomic_nosync, NoteExportSource};

use crate::error::IpcError;
use crate::state::AppState;

/// 文件名里标题部分的最长字符数。
const TITLE_MAX_CHARS: usize = 80;
const EXTENSION: &str = ".md";
/// 出错信息里的说法（「无法写入导出的笔记文件」）。
const WHAT: &str = "导出的笔记";

#[derive(Debug, Clone, Serialize)]
pub struct NoteExported {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotesExported {
    pub dir: String,
    /// 写出的文件名，按笔记创建时间升序
    pub files: Vec<String>,
}

/// 一篇笔记的 Markdown：第一行是 `# 标题`（标题为空时省略），空一行后是正文。
/// 末尾的那个换行由 [`chronote_storage::write_text_atomic_nosync`] 统一补。
pub fn note_markdown(title: &str, body: &str) -> String {
    let heading: String = title
        .split(['\r', '\n'])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    if !heading.is_empty() {
        out.push_str("# ");
        out.push_str(&heading);
        out.push_str("\n\n");
    }
    out.push_str(body.trim_end());
    out
}

/// 文件名里的标题：Windows 不允许的字符（`< > : " / \ | ? *`）与控制字符换成 `_`，
/// 连续空白折成一个空格，去掉结尾的点和空格，截到 [`TITLE_MAX_CHARS`] 个字符（不切断字符）；
/// 空标题用「未命名笔记」，保留设备名（CON、NUL、COM1…）前面加 `_`。
pub fn file_stem(title: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;
    for ch in title.chars() {
        if count >= TITLE_MAX_CHARS {
            break;
        }
        // 制表符、换行这类空白先按空白处理（折成一个空格），其余控制字符才换成下划线。
        if ch.is_whitespace() {
            pending_space = true;
        } else if ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        {
            out.push('_');
            count += 1;
            pending_space = false;
        } else {
            // 折叠出来的空格也算一个字符：放不下就停，不在结尾留一个空格。
            if pending_space && !out.is_empty() {
                out.push(' ');
                count += 1;
                if count >= TITLE_MAX_CHARS {
                    break;
                }
            }
            pending_space = false;
            out.push(ch);
            count += 1;
        }
    }
    let trimmed = out.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "未命名笔记".to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            upper.strip_prefix(prefix).is_some_and(|rest| {
                matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        });
    if reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// 创建时间里的日期（`YYYY-MM-DD`，UTC）；不是这个形状时返回 `None`，文件名里就不带日期。
fn date_prefix(created_at: &str) -> Option<&str> {
    let head = created_at.get(..10)?;
    let bytes = head.as_bytes();
    let looks_like_date = head.is_ascii()
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && NaiveDate::parse_from_str(head, "%Y-%m-%d").is_ok();
    looks_like_date.then_some(head)
}

/// 「导出全部」的文件名（含扩展名）：`{创建日期}_{标题}.md`，创建时间不可用时只有标题。
/// 同一批里重名（不区分大小写）、或文件夹里已有同名文件时加 `-2`、`-3`…——一律不覆盖已有文件。
pub fn plan_file_names(notes: &[NoteExportSource], exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    notes
        .iter()
        .map(|note| {
            let base = match date_prefix(&note.created_at) {
                Some(date) => format!("{date}_{}", file_stem(&note.title)),
                None => file_stem(&note.title),
            };
            let mut candidate = format!("{base}{EXTENSION}");
            let mut serial = 2;
            while used.contains(&candidate.to_lowercase()) || exists(&candidate) {
                candidate = format!("{base}-{serial}{EXTENSION}");
                serial += 1;
            }
            used.insert(candidate.to_lowercase());
            candidate
        })
        .collect()
}

fn export_one(app: &AppHandle, note_id: &str, target: &Path) -> Result<NoteExported, IpcError> {
    let state = app.state::<AppState>();
    let note = {
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.get_note(note_id).map_err(IpcError::from)?
    }
    .filter(|note| !note.is_trashed())
    .ok_or_else(|| IpcError {
        code: "not_found",
        message: "笔记不存在或已移入回收站".to_string(),
        field: None,
        rule: None,
    })?;
    let text = note_markdown(&note.title, &note.body);
    // 导出不逐文件 sync（技术方案 §36）：源还在库里，不需要每个文件一次落盘；原子性由 temp + rename 保证
    write_text_atomic_nosync(target, &text, WHAT).map_err(IpcError::from)?;
    Ok(NoteExported {
        path: target.display().to_string(),
        bytes: text.len() as u64 + 1,
    })
}

fn export_all(app: &AppHandle, dir: &Path) -> Result<NotesExported, IpcError> {
    if !dir.is_dir() {
        return Err(IpcError {
            code: "validation",
            message: "请选择一个已存在的文件夹".to_string(),
            field: None,
            rule: None,
        });
    }
    let state = app.state::<AppState>();
    let notes = {
        let db = state
            .db
            .lock()
            .map_err(|_| IpcError::storage("数据库连接暂不可用"))?;
        db.notes_export_source().map_err(IpcError::from)?
    };
    // 先定下全部文件名再写：同一批里的重名在这里就顺延，写到一半才发现重名时不会前后不一致。
    let names = plan_file_names(&notes, &|name| dir.join(name).exists());
    let mut files = Vec::with_capacity(names.len());
    for (note, name) in notes.iter().zip(&names) {
        let text = note_markdown(&note.title, &note.body);
        write_text_atomic_nosync(&dir.join(name), &text, WHAT).map_err(IpcError::from)?;
        files.push(name.clone());
    }
    Ok(NotesExported {
        dir: dir.display().to_string(),
        files,
    })
}

fn require_path(raw: &str, message: &str) -> Result<PathBuf, IpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(IpcError {
            code: "validation",
            message: message.to_string(),
            field: None,
            rule: None,
        });
    }
    Ok(PathBuf::from(trimmed))
}

/// 导出一篇笔记到用户选定的文件（保存对话框里已确认覆盖时才替换已有文件）。
#[tauri::command]
pub async fn note_export_markdown(
    app: AppHandle,
    note_id: String,
    path: String,
) -> Result<NoteExported, IpcError> {
    let target = require_path(&path, "请选择导出位置")?;
    tauri::async_runtime::spawn_blocking(move || export_one(&app, &note_id, &target))
        .await
        .map_err(|e| IpcError::storage(format!("后台导出任务失败：{e}")))?
}

/// 把全部笔记（不含回收站）导出到用户选定的文件夹，每篇一个 `.md` 文件。
#[tauri::command]
pub async fn notes_export_all(app: AppHandle, dir: String) -> Result<NotesExported, IpcError> {
    let target = require_path(&dir, "请选择导出文件夹")?;
    tauri::async_runtime::spawn_blocking(move || export_all(&app, &target))
        .await
        .map_err(|e| IpcError::storage(format!("后台导出任务失败：{e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, title: &str, created_at: &str) -> NoteExportSource {
        NoteExportSource {
            id: id.to_string(),
            title: title.to_string(),
            body: String::new(),
            created_at: created_at.to_string(),
        }
    }

    #[test]
    fn note_markdown_puts_the_title_first_and_drops_trailing_whitespace() {
        assert_eq!(
            note_markdown("周报", "第一行\n\n第二行\n\n"),
            "# 周报\n\n第一行\n\n第二行"
        );
        // 空标题：只有正文
        assert_eq!(note_markdown("  ", "正文  \n"), "正文");
        // 标题里的换行并成空格（标题只能占一行）
        assert_eq!(note_markdown("两行\n标题", "x"), "# 两行 标题\n\nx");
        assert_eq!(note_markdown("", ""), "");
    }

    #[test]
    fn file_stem_makes_a_windows_safe_name() {
        assert_eq!(file_stem("普通标题"), "普通标题");
        // Windows 不允许的字符与控制字符
        assert_eq!(file_stem(r#"a/b\c:d*e?f"g<h>i|j"#), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(file_stem("制表\t符"), "制表 符");
        // 连续空白折成一个空格；结尾的点和空格去掉
        assert_eq!(file_stem("  多个   空格  "), "多个 空格");
        assert_eq!(file_stem("结尾有点... "), "结尾有点");
        assert_eq!(file_stem("..."), "未命名笔记");
        assert_eq!(file_stem("   "), "未命名笔记");
        // 只剩被替换的字符时照常使用
        assert_eq!(file_stem("???"), "___");
        // 保留设备名
        assert_eq!(file_stem("con"), "_con");
        assert_eq!(file_stem("COM1"), "_COM1");
        assert_eq!(file_stem("console"), "console");
    }

    #[test]
    fn file_stem_truncates_on_a_character_boundary() {
        let long = "字".repeat(120);
        assert_eq!(file_stem(&long).chars().count(), TITLE_MAX_CHARS);
        let mixed = format!("{}{}", "a".repeat(79), "é".repeat(10));
        let stem = file_stem(&mixed);
        assert_eq!(stem.chars().count(), TITLE_MAX_CHARS);
        assert!(stem.ends_with('é'), "{stem}");
        // 截断后结尾刚好是空格：仍然去掉
        assert_eq!(
            file_stem(&format!("{} {}", "b".repeat(79), "尾巴")),
            "b".repeat(79)
        );
    }

    #[test]
    fn plan_file_names_adds_the_date_and_never_reuses_a_name() {
        let notes = vec![
            source("a", "周报", "2026-12-20T08:00:00.000Z"),
            source("b", "周报", "2026-12-21T08:00:00.000Z"),
            source("c", "周报", "2026-12-21T08:00:00.000Z"),
            // 同名只差大小写：Windows 上是同一个文件
            source("d", "PLAN", "not-a-date"),
        ];
        let existing = ["2026-12-20_周报.md", "2026-12-21_周报-2.md"];
        let names = plan_file_names(&notes, &|name| existing.contains(&name));
        assert_eq!(
            names,
            vec![
                "2026-12-20_周报-2.md",
                "2026-12-21_周报.md",
                "2026-12-21_周报-3.md",
                "PLAN.md",
            ]
        );
    }

    #[test]
    fn date_prefix_only_accepts_real_dates() {
        assert_eq!(date_prefix("2026-12-20T08:00:00.000Z"), Some("2026-12-20"));
        assert_eq!(date_prefix("2026-13-40T08:00:00.000Z"), None);
        assert_eq!(date_prefix("20261220"), None);
        assert_eq!(date_prefix(""), None);
        assert_eq!(date_prefix("笔记"), None);
    }
}
