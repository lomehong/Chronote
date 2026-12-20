//! 对象标识：UUID v7（时间有序，便于排序与排查）。

/// 生成一个新的 UUID v7 字符串。
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
