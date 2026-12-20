//! 笔记列表与搜索（P-04，技术方案 4.6、4.7）：
//! 未在回收站的笔记按更新时间倒序（同时间 id 倒序）；搜索结果附正文片段。
//! 正文不入快照：列表摘要的正文摘录与搜索片段由存储层按需提供，这里只负责过滤、排序与摘录规则。

use serde::{Deserialize, Serialize};

use crate::note::NoteSummary;
use crate::sort;
use crate::workspace::Workspace;

/// 列表正文摘要的最大标量数（超出时截断并加省略号）。
pub const NOTE_EXCERPT_MAX: usize = 40;

/// 笔记列表行：摘要字段 + 正文摘录（不含完整正文）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteListRow {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    /// 正文摘录：空白折叠为单个空格并去首尾，最多 40 个标量，截断时末尾加省略号；空正文为空串
    pub excerpt: String,
}

/// 笔记页默认列表（P-04）：未在回收站的笔记，按更新时间倒序。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesView {
    pub rows: Vec<NoteListRow>,
}

/// 笔记搜索结果：摘要 + 正文片段（4.6）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSearchHit {
    pub note: NoteSummary,
    pub snippet: String,
}

/// 未在回收站的笔记摘要，按更新时间倒序（同时间 id 倒序）——笔记列表的成员与顺序口径。
pub fn live_notes(ws: &Workspace) -> Vec<NoteSummary> {
    let mut notes: Vec<NoteSummary> = ws
        .notes
        .iter()
        .filter(|n| !n.is_trashed())
        .cloned()
        .collect();
    notes.sort_by(sort::cmp_note_summary);
    notes
}

/// 正文摘录：空白折叠为单个空格并去首尾，取前 40 个 Unicode 标量；被截断时末尾加省略号。
pub fn excerpt_of(body: &str) -> String {
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() <= NOTE_EXCERPT_MAX {
        return flat;
    }
    let mut out: String = chars[..NOTE_EXCERPT_MAX].iter().collect();
    out.push('…');
    out
}

impl NoteListRow {
    pub fn from_parts(note: &NoteSummary, excerpt: impl Into<String>) -> NoteListRow {
        NoteListRow {
            id: note.id.clone(),
            title: note.title.clone(),
            created_at: note.created_at.clone(),
            updated_at: note.updated_at.clone(),
            excerpt: excerpt.into(),
        }
    }
}
