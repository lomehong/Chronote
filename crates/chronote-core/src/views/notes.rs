//! 笔记列表与搜索（P-04，技术方案 4.6、4.7）：
//! 未在回收站的笔记按更新时间倒序（同时间 id 倒序）；搜索结果附正文片段。
//! 正文不入快照：列表摘要的正文摘录与搜索片段由存储层按需提供，这里只负责过滤、排序与摘录规则。

use serde::{Deserialize, Serialize};

use crate::note::NoteSummary;
use crate::sort;
use crate::workspace::Workspace;

/// 列表正文摘要的最大标量数（超出时截断并加省略号）。
pub const NOTE_EXCERPT_MAX: usize = 40;

/// 笔记列表行：摘要字段 + 正文摘录（不含完整正文）。`notebook_id` 与 `tags` 供前端按笔记本 / 标签筛选。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteListRow {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    /// 正文摘录：空白折叠为单个空格并去首尾，最多 40 个标量，截断时末尾加省略号；空正文为空串
    pub excerpt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notebook_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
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
    live_notes_refs(ws).into_iter().cloned().collect()
}

/// 同 [`live_notes`] 的成员与顺序，但不克隆：返回快照里的引用（§35）。
/// 列表 / 搜索只读字段，用这个省掉每篇一次的摘要克隆（连带每条标签字符串）；
/// 引用借着快照，调用方要在快照读锁内把行组装完。
pub fn live_notes_refs(ws: &Workspace) -> Vec<&NoteSummary> {
    let mut notes: Vec<&NoteSummary> = ws.notes.iter().filter(|n| !n.is_trashed()).collect();
    notes.sort_by(|a, b| sort::cmp_note_summary(a, b));
    notes
}

/// 正文摘录：空白折叠为单个空格并去首尾，取前 40 个 Unicode 标量；被截断时末尾加省略号。
/// 流式实现：不构造完整折叠字符串或全文字符数组；空白段只保留一个待定空格。
pub fn excerpt_of(body: &str) -> String {
    let mut out = String::with_capacity(NOTE_EXCERPT_MAX * 4 + 3);
    let mut count = 0usize;
    let mut started = false;
    let mut pending_space = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            if started {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count >= NOTE_EXCERPT_MAX {
                out.push('…');
                return out;
            }
            out.push(' ');
            pending_space = false;
        }
        if count >= NOTE_EXCERPT_MAX {
            out.push('…');
            return out;
        }
        out.push(ch);
        count += 1;
        started = true;
    }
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
            notebook_id: note.notebook_id.clone(),
            tags: note.tags.clone(),
        }
    }
}
