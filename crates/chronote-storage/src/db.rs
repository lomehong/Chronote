//! 数据库连接与 PRAGMA（技术方案 2.1、5.6-2）。

use std::cell::{Cell, RefCell};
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
    /// 上次建立 / 刷新内存映射时的库文件长度（`refresh_mmap` 用；内存库为 0）。
    mapped_len: Cell<u64>,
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
            // 自检要读遍每一页：走 mmap（§36，85 MB 的库 77 → 4 ms）
            probe.pragma_update(None, "mmap_size", MMAP_BYTES)?;
            quick_check(&probe)?;
            drop(probe);
        }
        let mut conn = Connection::open(path)?;
        if !existed_before_open {
            quick_check(&conn)?;
        }
        configure(&mut conn, true)?;
        let mapped_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        Ok(Db {
            conn,
            path: Some(path.to_path_buf()),
            note_excerpts: RefCell::new(HashMap::new()),
            revision_summaries: RefCell::new(HashMap::new()),
            revision_summary_order: RefCell::new(VecDeque::new()),
            mentions_cache: RefCell::new(HashMap::new()),
            mapped_len: Cell::new(mapped_len),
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
            mapped_len: Cell::new(0),
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 库文件自上次映射后变长了就重映射（§36）。Windows 的 `winFetch` 只在第一次取页时按**当时**的文件大小
    /// 映射一次，文件增长后不会自动扩展——超出映射范围的页退回 `ReadFile`；只有把 `mmap_size` 设成**不同的值**
    /// （FCNTL 路径：`winUnmapfile` + `winMapfile`）才会重建。已有的库打开时就是全量映射、几乎用不到这个；
    /// 新建库 / 首次启动（映射停在最初的几十 KB）靠它跟上。一次 `metadata` 查询几微秒，重映射几十微秒，
    /// 只在长度变化时发生；内存库没有文件，直接返回。调用点都在读路径入口（此时没有正在步进的语句）。
    pub(crate) fn refresh_mmap(&self) {
        let Some(path) = self.path.as_deref() else {
            return;
        };
        let Ok(len) = std::fs::metadata(path).map(|m| m.len()) else {
            return;
        };
        if len == self.mapped_len.get() {
            return;
        }
        let reset = self
            .conn
            .pragma_update(None, "mmap_size", 0i64)
            .and_then(|()| self.conn.pragma_update(None, "mmap_size", MMAP_BYTES));
        // 失败就算了：读退回 `ReadFile`，只是慢一点；下次文件再变化时会再试
        if reset.is_ok() {
            self.mapped_len.set(len);
        }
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

/// 借用某一列的文本（不拷贝）：正文扫描这类要把整库正文过一遍的读路径用，借用只在当前行有效。
/// 列不是文本（NULL / BLOB）按类型转换错误报出来。
pub(crate) fn borrowed_text<'a>(
    row: &'a rusqlite::Row<'_>,
    idx: usize,
) -> rusqlite::Result<&'a str> {
    row.get_ref(idx)?.as_str().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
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

/// 读侧用内存映射 I/O 的上限（字节）。SQLite 编译期上限 `SQLITE_MAX_MMAP_SIZE` 缺省是 0x7fff0000（约 2 GB），
/// 请求更大的值会被它夹回来；这里直接写这个数。
///
/// 为什么开（技术方案 §36，探针 `perf_probe_pragmas` / `perf_probe_scan_matrix`）：正文存在溢出页里，
/// 每次搜索、提及扫描、摘录冷读、备份捕获、启动自检都要把几十 MB 的页读进来。默认走 `ReadFile`，
/// 5,000 篇（正文约 71 MB）光读页就要 120 ms；mmap 直接映射 OS 页缓存，零拷贝：搜索 135 → 71 ms、
/// 提及 138 → 72 ms、冷页缓存下的快照重建 9.6 → 7.5 ms、85 MB 库的 `quick_check` 77 → 4 ms。
/// `cache_size` 调大没有帮助（256 MB 时扫描反而略慢），保持缺省。
///
/// 只影响**读**：`synchronous = FULL`、WAL、独占锁、启动自检一个不动——不靠降低可靠性换速度。
/// 映射的是文件页（可被系统回收），不是私有内存；映射区域按文件实际大小惰性建立。
pub const MMAP_BYTES: i64 = 0x7fff_0000;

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
        // 读走内存映射（见 `MMAP_BYTES`）。必须在第一次读页之前设：下面的 count 会触发首次读。
        conn.pragma_update(None, "mmap_size", MMAP_BYTES)?;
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
