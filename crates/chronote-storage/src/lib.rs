//! 时简 Chronote 存储（不依赖 Tauri）：SQLite 建表与迁移、CRUD、事务单元、快照装载。
//!
//! 写路径约定（技术方案 5.1）：每个写方法一个 `BEGIN IMMEDIATE` 事务，提交成功才算成功；
//! 失败时事务回滚，数据库不留半完成状态。快照的重建由应用壳在提交成功后负责。

mod backup;
mod db;
mod error;
mod footers;
mod import;
mod links;
mod mentions;
mod note_links;
mod notebooks;
mod notes;
#[cfg(any(debug_assertions, test))]
mod perf_seed;
mod schema;
mod snapshot;
mod tags;
mod tasks;

#[cfg(test)]
mod tests;

pub use backup::{
    inspect_backup, quarantine_database_files, write_text_atomic, write_text_atomic_nosync,
    BackupCounts, BackupCreated, RestoreOutcome, MAX_BACKUP_BYTES,
};
pub use chronote_core::notebook::Notebook;
pub use chronote_core::tag::Tag;
pub use chronote_core::views::notes::NoteSearchHit;
pub use db::Db;
pub use error::StorageError;
pub use import::{ImportPreview, NoteImport, NotesImported};
pub use links::{CreatedNote, CreatedTask, LinkOutcome};
pub use notes::{NoteExportSource, NoteSaveOutcome};
pub use schema::SCHEMA_VERSION;
