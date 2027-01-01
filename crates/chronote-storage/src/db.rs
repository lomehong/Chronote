//! 数据库连接与 PRAGMA（技术方案 2.1、5.6-2）。

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use chronote_core::note::NoteRevisionSummary;
use chronote_core::views::links::NoteMention;

use crate::error::StorageError;
use crate::schema;

/// 一个打开的数据库连接。所有写操作都在 `BEGIN IMMEDIATE` 事务里完成（5.1、5.2）。
pub struct Db {
    pub(crate) conn: Connection,
    path: Option<PathBuf>,
    /// 笔记正文摘录的派生缓存（`note_id → excerpt`，规则仍由 core `excerpt_of` 决定）。
    /// 只缓存短摘录，不缓存正文；写事务提交后更新/失效，完整恢复时清空。
    pub(crate) note_excerpts: RefCell<HashMap<String, String>>,
    /// 历史版本摘要缓存（`revision_id → 摘要`，最多 1000 条 LRU）；不缓存历史正文。
    pub(crate) revision_summaries: RefCell<HashMap<String, NoteRevisionSummary>>,
    pub(crate) revision_summary_order: RefCell<VecDeque<String>>,
    /// 未链接提及缓存（目标笔记 id → 结果；任一笔记正文 / 标题 / 回收站状态变化时清空）。
    pub(crate) mentions_cache: RefCell<HashMap<String, Vec<NoteMention>>>,
}

impl Db {
    /// 打开（必要时创建）文件数据库：建目录 → 连接 → PRAGMA → 建表 / 校验版本。
    ///
    /// 连接以 `locking_mode = EXCLUSIVE` 打开并保持到关闭：在 WAL 下库文件被本连接独占，
    /// 另一进程打不开同一数据集（单实例兜底，5.6-2、U-08）。
    pub fn open(path: &Path) -> Result<Db, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    StorageError::Database(format!("无法创建数据目录 {}：{e}", parent.display()))
                })?;
            }
        }
        // 已存在的文件先用只读连接做完整性自检：损坏的库在改任何字节之前就被识别，
        // 也不会因 SQLite 的日志恢复而删改 -wal / -shm 文件（技术方案 7.5）。
        let existed_before_open = path.exists();
        if existed_before_open {
            let probe = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            probe.busy_timeout(Duration::from_millis(5000))?;
            quick_check(&probe)?;
            drop(probe);
        }
        let mut conn = Connection::open(path)?;
        if !existed_before_open {
            quick_check(&conn)?;
        }
        configure(&mut conn, true)?;
        Ok(Db {
            conn,
            path: Some(path.to_path_buf()),
            note_excerpts: RefCell::new(HashMap::new()),
            revision_summaries: RefCell::new(HashMap::new()),
            revision_summary_order: RefCell::new(VecDeque::new()),
            mentions_cache: RefCell::new(HashMap::new()),
        })
    }

    /// 内存数据库（测试与探针用）：不启用 WAL / 独占锁，其余 PRAGMA 与表结构一致。
    pub fn open_in_memory() -> Result<Db, StorageError> {
        let mut conn = Connection::open_in_memory()?;
        configure(&mut conn, false)?;
        Ok(Db {
            conn,
            path: None,
            note_excerpts: RefCell::new(HashMap::new()),
            revision_summaries: RefCell::new(HashMap::new()),
            revision_summary_order: RefCell::new(VecDeque::new()),
            mentions_cache: RefCell::new(HashMap::new()),
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn schema_version(&self) -> Result<Option<String>, StorageError> {
        self.meta_get("schema_version")
    }

    /// `PRAGMA quick_check` 的原文（诊断信息导出用）：健康时是 `ok`，否则是各条检查结果的分号拼接。
    pub fn quick_check_text(&self) -> Result<String, StorageError> {
        let mut stmt = self.conn.prepare("PRAGMA quick_check")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut lines = Vec::new();
        for row in rows {
            lines.push(row?);
        }
        Ok(if lines.is_empty() {
            "（没有返回结果）".to_string()
        } else {
            lines.join("; ")
        })
    }

    /// 读应用状态（`meta` 表，不进备份）。
    pub fn meta_get(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// 写应用状态（`meta` 表）。
    pub fn meta_set(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        in_tx(&mut self.conn, |tx| {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
    }
}

/// `PRAGMA quick_check`：健康时返回唯一的 `ok`；否则返回 `Database` 错误（原始文件保持原样）。
fn quick_check(conn: &Connection) -> Result<(), StorageError> {
    let mut stmt = conn.prepare("PRAGMA quick_check")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut ok_seen = false;
    for row in rows {
        let text = row?;
        if text != "ok" {
            return Err(StorageError::Database(format!("数据库自检未通过：{text}")));
        }
        ok_seen = true;
    }
    if ok_seen {
        Ok(())
    } else {
        Err(StorageError::Database("数据库自检没有返回结果".to_string()))
    }
}

/// 设置连接级 PRAGMA，然后建表 / 校验版本。
fn configure(conn: &mut Connection, file_backed: bool) -> Result<(), StorageError> {
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.pragma_update(None, "foreign_keys", 1)?;
    // synchronous = FULL（2）：提交即落盘。
    conn.pragma_update(None, "synchronous", 2)?;
    if file_backed {
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StorageError::Database(format!(
                "无法启用 WAL 日志模式（当前为 {mode}）"
            )));
        }
        let lock: String =
            conn.query_row("PRAGMA locking_mode = EXCLUSIVE", [], |row| row.get(0))?;
        if !lock.eq_ignore_ascii_case("exclusive") {
            return Err(StorageError::Database(format!(
                "无法启用独占锁模式（当前为 {lock}）"
            )));
        }
        // 首次读 / 写时才真正拿住独占锁：立刻做一次读，让独占锁在启动时就生效。
        let _: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
    }
    schema::migrate(conn)
}

/// 在一个 `BEGIN IMMEDIATE` 事务里执行 `f`；`f` 返回 `Err` 时事务自动回滚。
pub(crate) fn in_tx<T>(
    conn: &mut Connection,
    f: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T, StorageError>,
) -> Result<T, StorageError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let out = f(&tx)?;
    tx.commit()?;
    Ok(out)
}
