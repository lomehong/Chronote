//! 笔记本的存储操作（技术方案 §31）。默认笔记本记在 `meta.default_notebook_id`（meta 不进备份），
//! 缺失 / 悬空时回退到最早的笔记本，一个都没有就重建「笔记」。删除笔记本时里面的笔记全部移入
//! 默认笔记本（不丢笔记）；默认笔记本本身不可删除。

use chrono::SecondsFormat;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use chronote_core::ids::new_id;
use chronote_core::limits::DEFAULT_NOTEBOOK;
use chronote_core::notebook::{validate_name, Notebook};

use crate::db::{in_tx, Db};
use crate::error::StorageError;

pub(crate) const META_DEFAULT_NOTEBOOK: &str = "default_notebook_id";

pub(crate) fn now_stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn meta_get_tx(conn: &Connection, key: &str) -> Result<Option<String>, StorageError> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
        row.get(0)
    })
    .optional()
    .map_err(StorageError::from)
}

fn meta_set_tx(conn: &Connection, key: &str, value: &str) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// 按名字取回 / 创建笔记本（导入与页脚迁移用）：名字宽松规范化——去首尾空白、截到 50 个标量；
/// 空名字回落到默认笔记本。已存在同名时直接返回既有 id。
pub(crate) fn ensure_by_name_tx(
    tx: &Transaction,
    raw_name: &str,
    now: &str,
) -> Result<String, StorageError> {
    let name: String = raw_name.trim().chars().take(50).collect();
    if name.is_empty() {
        return ensure_default_notebook_tx(tx, now);
    }
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM notebooks WHERE name = ?1",
            [name.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = new_id();
    tx.execute(
        "INSERT INTO notebooks (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![id, name, now],
    )?;
    Ok(id)
}

/// 解析调用方给的笔记本 id：空 / 缺失 / 不存在都回落到默认笔记本（新建笔记的路径用）。
pub(crate) fn ensure_notebook_id_tx(
    conn: &Connection,
    notebook_id: Option<&str>,
    now: &str,
) -> Result<String, StorageError> {
    if let Some(id) = notebook_id.map(str::trim).filter(|id| !id.is_empty()) {
        if notebook_exists_tx(conn, id)? {
            return Ok(id.to_string());
        }
    }
    ensure_default_notebook_tx(conn, now)
}

/// 笔记本是否存在。
pub(crate) fn notebook_exists_tx(conn: &Connection, id: &str) -> Result<bool, StorageError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM notebooks WHERE id = ?1)",
        [id],
        |row| row.get::<_, i64>(0),
    )? != 0)
}

/// 默认笔记本的 id（`meta.default_notebook_id`；缺失 / 悬空时回退最早笔记本，再没有就重建「笔记」）。
/// 可能新建行。`Connection` 参数让读事务（`&Transaction` 解引用）也能用。
pub(crate) fn ensure_default_notebook_tx(
    conn: &Connection,
    now: &str,
) -> Result<String, StorageError> {
    let stored: Option<String> = meta_get_tx(conn, META_DEFAULT_NOTEBOOK)?;
    if let Some(id) = stored {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM notebooks WHERE id = ?1)",
            [&id],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if exists {
            return Ok(id);
        }
    }
    let earliest: Option<String> = conn
        .query_row(
            "SELECT id FROM notebooks ORDER BY created_at, id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = earliest {
        meta_set_tx(conn, META_DEFAULT_NOTEBOOK, &id)?;
        return Ok(id);
    }
    let id = new_id();
    conn.execute(
        "INSERT INTO notebooks (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![id, DEFAULT_NOTEBOOK, now],
    )?;
    meta_set_tx(conn, META_DEFAULT_NOTEBOOK, &id)?;
    Ok(id)
}

impl Db {
    /// 默认笔记本的 id；缺失 / 悬空时会补建（写路径用）。
    pub fn default_notebook_id(&mut self) -> Result<String, StorageError> {
        let now = now_stamp();
        in_tx(&mut self.conn, |tx| ensure_default_notebook_tx(tx, &now))
    }

    /// 新建笔记本：同名（规范化后）已存在返回 validation 错误，不创建。
    pub fn notebook_create(&mut self, name: &str, now: &str) -> Result<Notebook, StorageError> {
        let name = validate_name(name)?;
        in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notebooks WHERE name = ?1)",
                [name.as_str()],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if exists {
                return Err(StorageError::validation_message("已存在同名笔记本。"));
            }
            let id = new_id();
            tx.execute(
                "INSERT INTO notebooks (id, name, created_at) VALUES (?1, ?2, ?3)",
                params![id, name, now],
            )?;
            Ok(Notebook {
                id,
                name,
                created_at: now.to_string(),
            })
        })
    }

    /// 重命名笔记本；同名冲突返回 validation 错误。
    pub fn notebook_rename(&mut self, id: &str, name: &str) -> Result<(), StorageError> {
        let name = validate_name(name)?;
        in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notebooks WHERE id = ?1)",
                [id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if !exists {
                return Err(StorageError::NotFound);
            }
            let duplicate: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notebooks WHERE name = ?1 AND id != ?2)",
                params![name.as_str(), id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if duplicate {
                return Err(StorageError::validation_message("已存在同名笔记本。"));
            }
            tx.execute(
                "UPDATE notebooks SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
            Ok(())
        })
    }

    /// 删除笔记本：里面的笔记（含回收站里的）全部移入默认笔记本，然后删掉笔记本本身。
    /// 默认笔记本不可删除。返回移入默认笔记本的笔记条数。
    pub fn notebook_delete(&mut self, id: &str, now: &str) -> Result<usize, StorageError> {
        let moved = in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notebooks WHERE id = ?1)",
                [id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if !exists {
                return Err(StorageError::NotFound);
            }
            let default_id = ensure_default_notebook_tx(tx, now)?;
            if default_id == id {
                return Err(StorageError::validation_message(
                    "默认笔记本不能删除。可以把其他笔记本里的笔记移进来，或先重命名。",
                ));
            }
            let moved = tx.execute(
                "UPDATE notes SET notebook_id = ?2 WHERE notebook_id = ?1",
                params![id, default_id],
            )?;
            tx.execute("DELETE FROM notebooks WHERE id = ?1", [id])?;
            Ok(moved)
        })?;
        Ok(moved)
    }
}
