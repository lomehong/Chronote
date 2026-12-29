//! 时简 Chronote 领域核心（纯逻辑，不依赖 Tauri 与存储）。
//!
//! 口径只有一处权威：哪些对象进哪个列表、怎么排，全部在这里的投影函数（技术方案 1.3-6）。
//! 时间通过 [`clock::Clock`] 注入，投影是快照的纯函数。

pub mod clock;
pub mod ids;
pub mod limits;
pub mod link;
pub mod note;
pub mod notebook;
pub mod search;
pub mod sort;
pub mod tag;
pub mod task;
pub mod trash;
pub mod validate;
pub mod views;
pub mod workspace;

pub use validate::FieldError;
