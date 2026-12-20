//! 内存搜索（任务页 4.3、笔记搜索的口径部分 4.6）：查询归一化 + ASCII 大小写不敏感的子串匹配。

/// 查询归一化：去首尾空白；为空视为“未搜索”。
pub fn normalize_query(q: &str) -> &str {
    q.trim()
}

/// 子串匹配：ASCII 字母不区分大小写，其余字符（含中文）按原样比较。
/// 空关键字恒匹配（调用方应先用 `normalize_query` 判断“未搜索”）。
pub fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    // 逐字节比较并只折叠 ASCII 大小写：与 `to_ascii_lowercase().contains(...)` 等价，
    // 但不为每条任务分配两个小写副本（性能预算：一万条标题搜索 ≤ 5 ms）。
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|window| window.iter().zip(n).all(|(a, b)| a.eq_ignore_ascii_case(b)))
}
