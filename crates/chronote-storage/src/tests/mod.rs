//! 存储集成测试：每例一个临时数据库文件（技术方案 11.1）。

mod backup_test;
mod import_test;
mod links_test;
mod locking_test;
mod note_links_test;
mod notes_test;
mod perf_probe_test;
mod revisions_test;
mod search_test;
mod snapshot_test;
mod tasks_test;
mod trash_test;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use chronote_core::task::NewTask;

use crate::Db;

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) const NOW: &str = "2026-12-20T02:00:00.000Z";
pub(crate) const LATER: &str = "2026-12-20T03:00:00.000Z";
pub(crate) const LATER2: &str = "2026-12-20T04:00:00.000Z";

/// 临时目录；Drop 时尽力清理（连接须先于它释放）。
pub(crate) struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub(crate) fn new() -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("chronote-storage-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建临时目录");
        TempDir { path }
    }

    pub(crate) fn db_path(&self) -> PathBuf {
        self.path.join("chronote.db")
    }

    pub(crate) fn dir(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// 测试用数据库：字段顺序保证先释放连接、再删除临时目录。
pub(crate) struct TestDb {
    pub(crate) db: Db,
    pub(crate) tmp: TempDir,
}

impl TestDb {
    pub(crate) fn new() -> TestDb {
        let tmp = TempDir::new();
        let db = Db::open(&tmp.db_path()).expect("打开临时数据库");
        TestDb { db, tmp }
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.tmp.db_path()
    }
}

/// 测试用新建任务输入：只给标题，其余默认。
pub(crate) fn new_task_helper(title: &str) -> NewTask {
    NewTask {
        title: title.to_string(),
        description: String::new(),
        planned_date: None,
    }
}
