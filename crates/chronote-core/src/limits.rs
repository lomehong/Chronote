//! 字段长度上限（产品文档 5.1、5.2）。一律按 Unicode 标量计数（U-01）。

pub const TASK_TITLE_MAX: usize = 200;
pub const TASK_DESCRIPTION_MAX: usize = 2_000;
pub const NOTE_TITLE_MAX: usize = 200;
pub const NOTE_BODY_MAX: usize = 100_000;
/// 每篇笔记保留的历史版本上限（按时间保留最近这些条；更旧的自动淘汰）。
pub const NOTE_REVISIONS_MAX: usize = 50;

/// 空标题笔记的展示名（产品文档 5.2）。
pub const UNNAMED_NOTE: &str = "未命名笔记";

/// 按 Unicode 标量计数，与前端 `[...str].length` 一致（U-01）。
pub fn scalar_len(s: &str) -> usize {
    s.chars().count()
}
