//! 标签的存储操作（技术方案 §31）。删除标签只把它从所有笔记上摘除（`note_tags` 级联）；
//! `note_tags_set` 整组替换一篇笔记的标签，缺的标签就地创建。

use rusqlite::{params, Connection, OptionalExtension};

use chronote_core::ids::new_id;
use chronote_core::tag::{validate_name, Tag};

use crate::db::{in_tx, Db};
use crate::error::StorageError;
use crate::notes::require_live_note;

/// 按名字取回 / 创建标签（导入与页脚迁移用）：宽松规范化同笔记本（空名字返回 `None`，调用方跳过）。
pub(crate) fn ensure_by_name_tx(
    tx: &Connection,
    raw_name: &str,
    now: &str,
) -> Result<Option<String>, StorageError> {
    let name: String = raw_name.trim().chars().take(50).collect();
    if name.is_empty() {
        return Ok(None);
    }
    Ok(Some(ensure_exact_tx(tx, &name, now)?))
}

/// 按规范化后的名字取回 / 创建标签。
pub(crate) fn ensure_exact_tx(
    tx: &Connection,
    name: &str,
    now: &str,
) -> Result<String, StorageError> {
    let existing: Option<String> = tx
        .query_row("SELECT id FROM tags WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = new_id();
    tx.execute(
        "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![id, name, now],
    )?;
    Ok(id)
}

impl Db {
    /// 新建标签：同名（规范化后）已存在返回 validation 错误，不创建。
    pub fn tag_create(&mut self, name: &str, now: &str) -> Result<Tag, StorageError> {
        let name = validate_name(name)?;
        in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM tags WHERE name = ?1)",
                [name.as_str()],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if exists {
                return Err(StorageError::validation_message("已存在同名标签。"));
            }
            let id = new_id();
            tx.execute(
                "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
                params![id, name, now],
            )?;
            Ok(Tag {
                id,
                name,
                created_at: now.to_string(),
            })
        })
    }

    /// 重命名标签：所有贴着它的笔记自动跟着变（标签按名字引用）；同名冲突返回 validation 错误。
    pub fn tag_rename(&mut self, id: &str, name: &str) -> Result<(), StorageError> {
        let name = validate_name(name)?;
        in_tx(&mut self.conn, |tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM tags WHERE id = ?1)",
                [id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if !exists {
                return Err(StorageError::NotFound);
            }
            let duplicate: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM tags WHERE name = ?1 AND id != ?2)",
                params![name.as_str(), id],
                |row| row.get::<_, i64>(0),
            )? != 0;
            if duplicate {
                return Err(StorageError::validation_message("已存在同名标签。"));
            }
            tx.execute("UPDATE tags SET name = ?2 WHERE id = ?1", params![id, name])?;
            Ok(())
        })
    }

    /// 删除标签：`note_tags` 随外键级联摘除，笔记本身不受影响。
    pub fn tag_delete(&mut self, id: &str) -> Result<(), StorageError> {
        in_tx(&mut self.conn, |tx| {
            let deleted = tx.execute("DELETE FROM tags WHERE id = ?1", [id])?;
            if deleted == 0 {
                return Err(StorageError::NotFound);
            }
            Ok(())
        })
    }

    /// 整组替换一篇笔记的标签：`names` 是标签名（不存在的就地创建），最终以传入顺序为准。
    /// 移动 / 打标签不改 `updated_at`（元数据不是内容，§31）。笔记必须存在且不在回收站。
    pub fn note_tags_set(
        &mut self,
        note_id: &str,
        names: &[String],
        now: &str,
    ) -> Result<Vec<String>, StorageError> {
        require_live_note(&self.conn, note_id)?;
        let tags = in_tx(&mut self.conn, |tx| {
            let mut tags = Vec::with_capacity(names.len());
            for raw in names {
                let name = validate_name(raw)?;
                if tags.iter().any(|existing: &String| existing == &name) {
                    continue;
                }
                tags.push(name);
            }
            tx.execute("DELETE FROM note_tags WHERE note_id = ?1", [note_id])?;
            for name in &tags {
                let tag_id = ensure_exact_tx(tx, name, now)?;
                tx.execute(
                    "INSERT INTO note_tags (note_id, tag_id) VALUES (?1, ?2)",
                    params![note_id, tag_id],
                )?;
            }
            Ok(tags)
        })?;
        Ok(tags)
    }

    /// 一篇笔记的标签名（按名字排序）。`Connection` 参数让读事务（`&Transaction` 解引用）也能用。
    pub(crate) fn tags_of_note(
        conn: &Connection,
        note_id: &str,
    ) -> Result<Vec<String>, StorageError> {
        let mut stmt = conn.prepare(
            "SELECT t.name FROM note_tags nt JOIN tags t ON t.id = nt.tag_id \
             WHERE nt.note_id = ?1 ORDER BY t.name",
        )?;
        let mapped = stmt.query_map([note_id], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for name in mapped {
            out.push(name?);
        }
        Ok(out)
    }
}
