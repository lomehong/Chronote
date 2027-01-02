//! 完整备份与恢复（技术方案 §7）。
//!
//! 备份文件是 UTF-8（无 BOM）JSON：`format` / `version` / `app` / `created_at` / `counts` /
//! `data` / `checksum`。校验和是 `data` 规范化序列化（任务、笔记、关联、历史版本按固定键排序，
//! 字段顺序由结构体声明固定）后的 SHA-256（小写十六进制）。
//! 读取时把解析出的 `data` 重新规范化再算校验和并比对；因此输入里的记录顺序不影响判定。
//!
//! 版本：1 = 任务、笔记、关联；2 = 增加 `data.note_revisions` 与 `counts.note_revisions`；
//! 3 = 增加 `data.notebooks` / `data.tags` / `data.note_tags`（笔记本与标签，技术方案 §31）。
//! 新版本读取旧备份靠 `#[serde(default, skip_serializing_if = …)]`：旧文件没有新字段，
//! 解析时缺省为空，为空时不序列化，旧备份的 `data` 规范化结果与校验和保持不变。
//!
//! 恢复旧版本（1 / 2）备份时：笔记缺归属 → 进默认笔记本；正文末尾若还带着旧导入页脚
//! （「来自印象笔记 · 笔记本 / 标签」），按页脚迁移还原成真实的笔记本与标签。
//!
//! 写入先落到目标目录下的临时文件，`flush` + `sync_all` 后再改名为目标文件；任一步失败
//! 都会删除临时文件。恢复在单个 `BEGIN IMMEDIATE` 事务里清空全部业务表并整体写入备份记录。

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;
use chronote_core::link::Link;
use chronote_core::note::{
    validate_body, validate_title as validate_note_title, Note, NoteRevision,
};
use chronote_core::notebook::{validate_name as validate_notebook_name, Notebook};
use chronote_core::tag::{validate_name as validate_tag_name, Tag};
use chronote_core::task::{
    validate_description, validate_title as validate_task_title, Task, TaskStatus,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::{in_tx, Db};
use crate::error::StorageError;
use crate::notes::{note_from_row, note_revision_from_row, NOTE_COLS};
use crate::tasks::{task_from_row, TASK_COLS};

/// 备份文件大小上限：256 MB（技术方案 7.3 步骤 1）。
pub const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;

const FORMAT: &str = "chronote-backup";
const VERSION: u32 = 4;
/// 读取时仍兼容的最旧备份版本。
const MIN_VERSION: u32 = 1;
const APP_NAME: &str = "chronote";

/// 备份记录数量（文件头 `counts` 与检查结果共用；IPC 契约由前端手工镜像）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCounts {
    pub tasks: u64,
    pub notes: u64,
    pub links: u64,
    pub trashed_tasks: u64,
    pub trashed_notes: u64,
    /// 笔记历史版本数量（版本 2 起；读取版本 1 旧备份时缺省为 0）
    #[serde(default)]
    pub note_revisions: u64,
    /// 笔记本数量（版本 3 起；读取旧备份时缺省为 0）
    #[serde(default)]
    pub notebooks: u64,
    /// 标签数量（版本 3 起）
    #[serde(default)]
    pub tags: u64,
    /// 笔记 ↔ 标签关系数量（版本 3 起）
    #[serde(default)]
    pub note_tags: u64,
    /// 笔记 ↔ 笔记链接数量（版本 4 起）
    #[serde(default)]
    pub note_links: u64,
}

/// 备份成功的结果（文件已完整落盘，`last_backup_at` 已更新）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCreated {
    pub path: PathBuf,
    pub created_at: String,
    pub counts: BackupCounts,
}

/// 备份捕获：在 DB 锁内读取一致数据，随后可在锁外序列化并写文件（P6）。
#[derive(Debug, Clone)]
pub struct BackupCapture {
    data: BackupData,
    counts: BackupCounts,
}

impl BackupCapture {
    /// 在不持有 DB 锁的情况下序列化、计算校验和并原子写入目标文件。
    pub fn write(
        self,
        target: &Path,
        now: &str,
        app_version: &str,
    ) -> Result<BackupCreated, StorageError> {
        let bytes = data_bytes(&self.data)?;
        let file = BackupFile {
            format: FORMAT.to_string(),
            version: VERSION,
            app: BackupApp {
                name: APP_NAME.to_string(),
                version: app_version.to_string(),
            },
            created_at: now.to_string(),
            counts: self.counts,
            data: self.data,
            checksum: BackupChecksum {
                algorithm: "sha256".to_string(),
                value: sha256_hex(&bytes),
            },
        };
        write_backup_atomic(target, &file)?;
        Ok(BackupCreated {
            path: target.to_path_buf(),
            created_at: now.to_string(),
            counts: self.counts,
        })
    }
}

/// 恢复成功的结果（`pre_restore_backup_path = None` 仅用于数据无法打开后的恢复向导）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOutcome {
    pub pre_restore_backup_path: Option<PathBuf>,
    pub restored_at: String,
    pub counts: BackupCounts,
}

/// 规范化后的备份数据（记录顺序固定）。同时是校验和的计算对象。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BackupData {
    pub(crate) tasks: Vec<Task>,
    pub(crate) notes: Vec<Note>,
    pub(crate) links: Vec<Link>,
    /// 版本 2 起：笔记历史版本。版本 1 备份没有该字段；为空时不序列化，
    /// 使版本 1 备份的 `data` 规范化结果与旧校验和保持一致。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) note_revisions: Vec<NoteRevision>,
    /// 版本 3 起：笔记本、标签与笔记 ↔ 标签关系（§31）。旧备份没有这些字段，
    /// 为空时不序列化，旧校验和不变。`notes` 里不带标签名（那是派生值，以 `note_tags` 为准）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) notebooks: Vec<Notebook>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tags: Vec<Tag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) note_tags: Vec<BackupNoteTag>,
    /// 版本 4 起：笔记 ↔ 笔记链接（§33）。为空时不序列化，旧校验和不变。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) note_links: Vec<crate::note_links::NoteLink>,
}

/// 备份里的笔记 ↔ 标签关系（`note_tags` 表的行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BackupNoteTag {
    pub(crate) note_id: String,
    pub(crate) tag_id: String,
}

#[derive(Debug, Clone, Serialize)]
struct BackupApp {
    name: String,
    version: String,
}

#[derive(Debug, Clone, Serialize)]
struct BackupChecksum {
    algorithm: String,
    value: String,
}

/// 输出用的备份文件结构（字段顺序即文件里的固定顺序）。
#[derive(Debug, Serialize)]
struct BackupFile {
    format: String,
    version: u32,
    app: BackupApp,
    created_at: String,
    counts: BackupCounts,
    data: BackupData,
    checksum: BackupChecksum,
}

struct LoadedBackup {
    data: BackupData,
    counts: BackupCounts,
    /// 备份文件声明的版本（已通过范围检查）。
    version: u64,
}

/// 测试专用故障点（技术方案 11.3）：只在 `cfg(test)` 下可注入，用来验证失败路径。
pub(crate) mod fault {
    use crate::error::StorageError;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[allow(dead_code)]
    pub(crate) enum FaultPoint {
        /// 备份：临时文件已写完并同步、尚未改名到目标文件
        BackupAfterTemp,
        /// 恢复：生成恢复前备份之前
        PreRestoreBackup,
        /// 恢复：事务内已清空业务表并写入任务，尚未写入笔记与关联
        RestoreAfterTasks,
    }

    #[cfg(test)]
    use std::cell::Cell;

    #[cfg(test)]
    thread_local! {
        static NEXT: Cell<Option<FaultPoint>> = const { Cell::new(None) };
    }

    #[cfg(test)]
    pub(crate) fn arm(point: FaultPoint) {
        NEXT.with(|c| c.set(Some(point)));
    }

    #[cfg(test)]
    pub(crate) fn disarm() {
        NEXT.with(|c| c.set(None));
    }

    pub(crate) fn fail_point(_point: FaultPoint) -> Result<(), StorageError> {
        #[cfg(test)]
        {
            NEXT.with(|c| {
                if c.get() == Some(_point) {
                    c.set(None);
                    Err(StorageError::Database(format!(
                        "测试注入的故障：{_point:?}"
                    )))
                } else {
                    Ok(())
                }
            })
        }
        #[cfg(not(test))]
        {
            Ok(())
        }
    }
}

fn invalid(message: impl Into<String>) -> StorageError {
    StorageError::InvalidBackup(message.into())
}

fn canonicalize(mut data: BackupData) -> BackupData {
    data.tasks.sort_by(|a, b| a.id.cmp(&b.id));
    data.notes.sort_by(|a, b| a.id.cmp(&b.id));
    data.links.sort_by(|a, b| {
        a.task_id
            .cmp(&b.task_id)
            .then_with(|| a.note_id.cmp(&b.note_id))
    });
    data.note_revisions.sort_by(|a, b| {
        a.note_id
            .cmp(&b.note_id)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    data.notebooks.sort_by(|a, b| a.id.cmp(&b.id));
    data.tags.sort_by(|a, b| a.id.cmp(&b.id));
    data.note_tags.sort_by(|a, b| {
        a.note_id
            .cmp(&b.note_id)
            .then_with(|| a.tag_id.cmp(&b.tag_id))
    });
    data.note_links.sort_by(|a, b| {
        a.from_note_id
            .cmp(&b.from_note_id)
            .then_with(|| a.to_note_id.cmp(&b.to_note_id))
            .then_with(|| a.anchor.cmp(&b.anchor))
    });
    data
}

fn data_bytes(data: &BackupData) -> Result<Vec<u8>, StorageError> {
    serde_json::to_vec(data).map_err(|e| StorageError::Database(format!("无法序列化备份数据：{e}")))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn counts_of(data: &BackupData) -> BackupCounts {
    BackupCounts {
        tasks: data.tasks.len() as u64,
        notes: data.notes.len() as u64,
        links: data.links.len() as u64,
        trashed_tasks: data.tasks.iter().filter(|t| t.deleted_at.is_some()).count() as u64,
        trashed_notes: data.notes.iter().filter(|n| n.deleted_at.is_some()).count() as u64,
        note_revisions: data.note_revisions.len() as u64,
        notebooks: data.notebooks.len() as u64,
        tags: data.tags.len() as u64,
        note_tags: data.note_tags.len() as u64,
        note_links: data.note_links.len() as u64,
    }
}

/// 时间戳必须是 UTC RFC 3339 毫秒精度、`Z` 结尾（如 `2026-12-19T07:30:00.000Z`）。
fn is_utc_stamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 24 {
        return false;
    }
    let shape_ok = bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'.'
        && bytes[23] == b'Z';
    if !shape_ok {
        return false;
    }
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 7 | 10 | 13 | 16 | 19 | 23) {
            continue;
        }
        if !b.is_ascii_digit() {
            return false;
        }
    }
    NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.3fZ").is_ok()
}

fn check_task_shape(task: &Task) -> Result<(), StorageError> {
    if task.id.trim().is_empty() {
        return Err(invalid("文件无效：存在没有标识的任务。"));
    }
    let title = validate_task_title(&task.title)
        .map_err(|e| invalid(format!("文件无效：任务标题不符合要求（{}）。", e.message)))?;
    if title != task.title {
        return Err(invalid("文件无效：任务标题含有首尾空白。"));
    }
    validate_description(&task.description)
        .map_err(|e| invalid(format!("文件无效：任务描述不符合要求（{}）。", e.message)))?;
    if (task.status == TaskStatus::Done) != task.completed_at.is_some() {
        return Err(invalid("文件无效：任务状态与完成时间不一致。"));
    }
    for (label, stamp) in [
        ("创建时间", Some(task.created_at.as_str())),
        ("更新时间", Some(task.updated_at.as_str())),
        ("完成时间", task.completed_at.as_deref()),
        ("删除时间", task.deleted_at.as_deref()),
    ] {
        if let Some(s) = stamp {
            if !is_utc_stamp(s) {
                return Err(invalid(format!("文件无效：任务{label}的格式不正确。")));
            }
        }
    }
    Ok(())
}

fn check_note_shape(note: &Note) -> Result<(), StorageError> {
    if note.id.trim().is_empty() {
        return Err(invalid("文件无效：存在没有标识的笔记。"));
    }
    let title = validate_note_title(&note.title)
        .map_err(|e| invalid(format!("文件无效：笔记标题不符合要求（{}）。", e.message)))?;
    if title != note.title {
        return Err(invalid("文件无效：笔记标题含有首尾空白。"));
    }
    validate_body(&note.body)
        .map_err(|e| invalid(format!("文件无效：笔记正文不符合要求（{}）。", e.message)))?;
    for (label, stamp) in [
        ("创建时间", Some(note.created_at.as_str())),
        ("更新时间", Some(note.updated_at.as_str())),
        ("删除时间", note.deleted_at.as_deref()),
    ] {
        if let Some(s) = stamp {
            if !is_utc_stamp(s) {
                return Err(invalid(format!("文件无效：笔记{label}的格式不正确。")));
            }
        }
    }
    Ok(())
}

fn check_note_revision_shape(
    revision: &NoteRevision,
    note_ids: &HashSet<&str>,
) -> Result<(), StorageError> {
    if revision.id.trim().is_empty() {
        return Err(invalid("文件无效：存在没有标识的历史版本。"));
    }
    if !note_ids.contains(revision.note_id.as_str()) {
        return Err(invalid("历史版本不完整：有历史版本指向不存在的笔记。"));
    }
    let title = validate_note_title(&revision.title).map_err(|e| {
        invalid(format!(
            "文件无效：历史版本标题不符合要求（{}）。",
            e.message
        ))
    })?;
    if title != revision.title {
        return Err(invalid("文件无效：历史版本标题含有首尾空白。"));
    }
    validate_body(&revision.body).map_err(|e| {
        invalid(format!(
            "文件无效：历史版本正文不符合要求（{}）。",
            e.message
        ))
    })?;
    if !is_utc_stamp(&revision.created_at) {
        return Err(invalid("文件无效：历史版本创建时间的格式不正确。"));
    }
    Ok(())
}

fn check_notebook_shape(entry: &Notebook) -> Result<(), StorageError> {
    if entry.id.trim().is_empty() {
        return Err(invalid("文件无效：存在没有标识的笔记本。"));
    }
    let name = validate_notebook_name(&entry.name)
        .map_err(|e| invalid(format!("文件无效：笔记本名不符合要求（{}）。", e.message)))?;
    if name != entry.name {
        return Err(invalid("文件无效：笔记本名含有首尾空白。"));
    }
    if !is_utc_stamp(&entry.created_at) {
        return Err(invalid("文件无效：笔记本创建时间的格式不正确。"));
    }
    Ok(())
}

fn check_tag_shape(entry: &Tag) -> Result<(), StorageError> {
    if entry.id.trim().is_empty() {
        return Err(invalid("文件无效：存在没有标识的标签。"));
    }
    let name = validate_tag_name(&entry.name)
        .map_err(|e| invalid(format!("文件无效：标签名不符合要求（{}）。", e.message)))?;
    if name != entry.name {
        return Err(invalid("文件无效：标签名含有首尾空白。"));
    }
    if !is_utc_stamp(&entry.created_at) {
        return Err(invalid("文件无效：标签创建时间的格式不正确。"));
    }
    Ok(())
}

/// 笔记本 / 标签的 id 与名字唯一、关系两端存在且不重复、笔记的归属（非空时）指向备份里的笔记本。
/// 对没有这些段的旧版本备份是无操作。
fn check_structure(data: &BackupData) -> Result<(), StorageError> {
    let mut notebook_ids = HashSet::new();
    let mut notebook_names = HashSet::new();
    for entry in &data.notebooks {
        if !notebook_ids.insert(entry.id.as_str()) {
            return Err(invalid(format!(
                "文件无效：笔记本标识重复（{}）。",
                entry.id
            )));
        }
        if !notebook_names.insert(entry.name.as_str()) {
            return Err(invalid(format!(
                "文件无效：笔记本名重复（{}）。",
                entry.name
            )));
        }
    }
    let mut tag_ids = HashSet::new();
    let mut tag_names = HashSet::new();
    for entry in &data.tags {
        if !tag_ids.insert(entry.id.as_str()) {
            return Err(invalid(format!("文件无效：标签标识重复（{}）。", entry.id)));
        }
        if !tag_names.insert(entry.name.as_str()) {
            return Err(invalid(format!("文件无效：标签名重复（{}）。", entry.name)));
        }
    }
    let note_ids: HashSet<&str> = data.notes.iter().map(|n| n.id.as_str()).collect();
    let mut pairs = HashSet::new();
    for pair in &data.note_tags {
        if !note_ids.contains(pair.note_id.as_str()) {
            return Err(invalid("文件无效：有标签关系指向不存在的笔记。"));
        }
        if !tag_ids.contains(pair.tag_id.as_str()) {
            return Err(invalid("文件无效：有标签关系指向不存在的标签。"));
        }
        if !pairs.insert((pair.note_id.as_str(), pair.tag_id.as_str())) {
            return Err(invalid("文件无效：有重复的标签关系。"));
        }
    }
    for note in &data.notes {
        if !note.notebook_id.is_empty() && !notebook_ids.contains(note.notebook_id.as_str()) {
            return Err(invalid("文件无效：有笔记指向不存在的笔记本。"));
        }
    }
    let mut link_ids = HashSet::new();
    let mut link_pairs = HashSet::new();
    for link in &data.note_links {
        if link.id.trim().is_empty() {
            return Err(invalid("文件无效：存在没有标识的笔记链接。"));
        }
        if !link_ids.insert(link.id.as_str()) {
            return Err(invalid("文件无效：笔记链接标识重复。"));
        }
        if !is_utc_stamp(&link.created_at) {
            return Err(invalid("文件无效：笔记链接创建时间的格式不正确。"));
        }
        if !note_ids.contains(link.from_note_id.as_str())
            || !note_ids.contains(link.to_note_id.as_str())
        {
            return Err(invalid("文件无效：有笔记链接指向不存在的笔记。"));
        }
        if !link_pairs.insert((
            link.from_note_id.as_str(),
            link.to_note_id.as_str(),
            link.anchor.as_str(),
        )) {
            return Err(invalid("文件无效：有重复的笔记链接。"));
        }
    }
    Ok(())
}

fn check_links(data: &BackupData) -> Result<(), StorageError> {
    let mut task_ids = HashSet::new();
    for task in &data.tasks {
        if !task_ids.insert(task.id.as_str()) {
            return Err(invalid(format!(
                "关联不完整：任务标识重复（{}）。",
                task.id
            )));
        }
    }
    let mut note_ids = HashSet::new();
    for note in &data.notes {
        if !note_ids.insert(note.id.as_str()) {
            return Err(invalid(format!(
                "关联不完整：笔记标识重复（{}）。",
                note.id
            )));
        }
    }
    let mut missing_tasks = 0usize;
    let mut missing_notes = 0usize;
    let mut pairs = HashSet::new();
    let mut duplicate_pairs = 0usize;
    for link in &data.links {
        if !is_utc_stamp(&link.created_at) {
            return Err(invalid("文件无效：关联创建时间的格式不正确。"));
        }
        if !task_ids.contains(link.task_id.as_str()) {
            missing_tasks += 1;
        }
        if !note_ids.contains(link.note_id.as_str()) {
            missing_notes += 1;
        }
        if !pairs.insert((link.task_id.as_str(), link.note_id.as_str())) {
            duplicate_pairs += 1;
        }
    }
    if missing_tasks > 0 {
        return Err(invalid(format!(
            "关联不完整：有 {missing_tasks} 条关联指向不存在的任务。"
        )));
    }
    if missing_notes > 0 {
        return Err(invalid(format!(
            "关联不完整：有 {missing_notes} 条关联指向不存在的笔记。"
        )));
    }
    if duplicate_pairs > 0 {
        return Err(invalid(format!(
            "关联不完整：有 {duplicate_pairs} 对重复的关联。"
        )));
    }
    Ok(())
}

/// 读取并完整校验备份文件（技术方案 7.3 六个步骤）。
fn load_backup(path: &Path) -> Result<LoadedBackup, StorageError> {
    // 1) 可读、不超过 256 MB、合法 JSON
    let meta = std::fs::metadata(path)
        .map_err(|e| invalid(format!("文件无效：无法读取所选文件（{e}）。")))?;
    if !meta.is_file() {
        return Err(invalid("文件无效：所选位置不是文件。"));
    }
    if meta.len() > MAX_BACKUP_BYTES {
        return Err(invalid("文件无效：备份文件超过 256 MB。"));
    }
    let bytes =
        std::fs::read(path).map_err(|e| invalid(format!("文件无效：无法读取所选文件（{e}）。")))?;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(invalid("文件无效：备份文件不能带 BOM。"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| invalid("文件无效：不是合法的 JSON 文件。"))?;
    if !value.is_object() {
        return Err(invalid("文件无效：不是合法的备份文件。"));
    }

    // 2) format
    if value.get("format").and_then(|v| v.as_str()) != Some(FORMAT) {
        return Err(invalid("文件无效：不是时简的备份文件。"));
    }

    // 3) version（当前版本与旧版本 1 都接受；更旧 / 未知版本拒绝）
    let version = value
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| invalid("文件无效：缺少有效的版本号。"))?;
    if !(u64::from(MIN_VERSION)..=u64::from(VERSION)).contains(&version) {
        return Err(StorageError::UnsupportedVersion(format!(
            "版本不支持：这个备份的版本是 {version}，当前应用支持版本 {MIN_VERSION}～{VERSION}。"
        )));
    }

    // 4) 校验和：先解析 data（仅结构 / 类型），重新规范化再算 SHA-256 并比对
    let checksum = value
        .get("checksum")
        .and_then(|c| c.as_object())
        .ok_or_else(|| invalid("文件无效：缺少校验和。"))?;
    let algorithm = checksum.get("algorithm").and_then(|v| v.as_str());
    let expected = checksum.get("value").and_then(|v| v.as_str());
    let (Some("sha256"), Some(expected)) = (algorithm, expected) else {
        return Err(invalid("文件无效：校验和格式不正确。"));
    };
    let data_value = value
        .get("data")
        .ok_or_else(|| invalid("文件无效：缺少备份数据。"))?;
    let parsed: BackupData = serde_json::from_value(data_value.clone())
        .map_err(|_| invalid("文件无效：数据结构不完整或字段类型不正确。"))?;
    if version < u64::from(VERSION) && !parsed.note_revisions.is_empty() {
        return Err(invalid("文件无效：旧版本备份的数据里不应包含历史版本。"));
    }
    if version < 3
        && (!parsed.notebooks.is_empty() || !parsed.tags.is_empty() || !parsed.note_tags.is_empty())
    {
        return Err(invalid(
            "文件无效：旧版本备份的数据里不应包含笔记本或标签。",
        ));
    }
    if version < 4 && !parsed.note_links.is_empty() {
        return Err(invalid("文件无效：旧版本备份的数据里不应包含笔记链接。"));
    }
    let data = canonicalize(parsed);
    let canonical = data_bytes(&data)?;
    let computed = sha256_hex(&canonical);
    if computed != expected.to_ascii_lowercase() {
        return Err(invalid("文件已损坏，校验和不匹配。"));
    }

    // 5) 文件头其余字段与数据字段校验
    let app = value
        .get("app")
        .and_then(|v| v.as_object())
        .ok_or_else(|| invalid("文件无效：缺少应用信息。"))?;
    if app.get("name").and_then(|v| v.as_str()) != Some(APP_NAME)
        || !matches!(app.get("version").and_then(|v| v.as_str()), Some(v) if !v.is_empty())
    {
        return Err(invalid("文件无效：应用信息不正确。"));
    }
    let created_at = value
        .get("created_at")
        .and_then(|v| v.as_str())
        .ok_or_else(|| invalid("文件无效：缺少创建时间。"))?;
    if !is_utc_stamp(created_at) {
        return Err(invalid("文件无效：创建时间的格式不正确。"));
    }
    let counts_value = value
        .get("counts")
        .ok_or_else(|| invalid("文件无效：缺少数量统计。"))?;
    let counts: BackupCounts = serde_json::from_value(counts_value.clone())
        .map_err(|_| invalid("文件无效：数量统计格式不正确。"))?;
    let actual_counts = counts_of(&data);
    if counts != actual_counts {
        return Err(invalid("文件无效：数量统计与备份数据不一致。"));
    }
    for task in &data.tasks {
        check_task_shape(task)?;
    }
    for note in &data.notes {
        check_note_shape(note)?;
    }
    let note_ids: HashSet<&str> = data.notes.iter().map(|n| n.id.as_str()).collect();
    let mut revision_ids = HashSet::new();
    for revision in &data.note_revisions {
        check_note_revision_shape(revision, &note_ids)?;
        if !revision_ids.insert(revision.id.as_str()) {
            return Err(invalid(format!(
                "历史版本不完整：历史版本标识重复（{}）。",
                revision.id
            )));
        }
    }
    for entry in &data.notebooks {
        check_notebook_shape(entry)?;
    }
    for entry in &data.tags {
        check_tag_shape(entry)?;
    }

    // 6) id 不重复、关联两端存在、同一对关系不重复；笔记本 / 标签形状与引用
    check_links(&data)?;
    check_structure(&data)?;

    Ok(LoadedBackup {
        data,
        counts: actual_counts,
        version,
    })
}

/// 写入临时文件 → flush + sync → 改名到目标文件；失败清理临时文件（技术方案 7.2 步骤 3～4）。
/// 备份与本地快照（经备份写出）用这个：提交即落盘。内容末尾补一个换行。
pub fn write_text_atomic(target: &Path, text: &str, what: &str) -> Result<(), StorageError> {
    write_text_atomic_inner(target, text, what, true, None)
}

/// 同上但不 `sync_all`（技术方案 §36）：Markdown 导出用。导出只是从库里复制一份出来，源还在数据库里，
/// 不需要每个文件一次 `FlushFileBuffers`——那让「导出全部笔记」变成每个文件约 2.8 ms（不 sync 约 0.27 ms，
/// 探针 `perf_probe_export_write`）。临时文件 + 改名的原子性保留：任何情况下不会出现写了一半的文件。
pub fn write_text_atomic_nosync(target: &Path, text: &str, what: &str) -> Result<(), StorageError> {
    write_text_atomic_inner(target, text, what, false, None)
}

/// 带故障注入点的写出：只有备份的测试用（`FaultPoint::BackupAfterTemp`）。
fn write_text_atomic_inner(
    target: &Path,
    text: &str,
    what: &str,
    sync: bool,
    fault: Option<fault::FaultPoint>,
) -> Result<(), StorageError> {
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StorageError::Database(format!("{what}路径无效")))?;
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = parent.join(format!(".{file_name}.{}-{nonce}.tmp", std::process::id()));

    let attempt = (|| -> Result<(), StorageError> {
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|e| StorageError::Database(format!("无法写入{what}文件：{e}")))?;
        out.write_all(text.as_bytes())
            .and_then(|_| out.write_all(b"\n"))
            .map_err(|e| StorageError::Database(format!("无法写入{what}文件：{e}")))?;
        out.flush()
            .map_err(|e| StorageError::Database(format!("无法写入{what}文件：{e}")))?;
        if sync {
            out.sync_all()
                .map_err(|e| StorageError::Database(format!("无法写入{what}文件：{e}")))?;
        }
        drop(out);
        if let Some(point) = fault {
            fault::fail_point(point)?;
        }

        // Windows 的 rename 不覆盖已存在的目标：保存对话框已确认覆盖时，先移除旧文件再改名。
        match std::fs::rename(&temp_path, target) {
            Ok(()) => Ok(()),
            Err(first) => {
                if target.exists() {
                    std::fs::remove_file(target).map_err(|e| {
                        StorageError::Database(format!("无法替换目标{what}文件：{e}（{first}）"))
                    })?;
                    std::fs::rename(&temp_path, target)
                        .map_err(|e| StorageError::Database(format!("无法完成{what}文件写入：{e}")))
                } else {
                    Err(StorageError::Database(format!(
                        "无法完成{what}文件写入：{first}"
                    )))
                }
            }
        }
    })();

    if attempt.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    attempt
}

fn write_backup_atomic(target: &Path, file: &BackupFile) -> Result<(), StorageError> {
    let json = serde_json::to_string_pretty(file)
        .map_err(|e| StorageError::Database(format!("无法生成备份内容：{e}")))?;
    write_text_atomic_inner(
        target,
        &json,
        "备份",
        true,
        Some(fault::FaultPoint::BackupAfterTemp),
    )
}

fn insert_task_full(conn: &Connection, task: &Task) -> Result<(), StorageError> {
    let planned = task.planned_date.map(|d| d.format("%Y-%m-%d").to_string());
    conn.execute(
        "INSERT INTO tasks (id, title, description, status, planned_date, completed_at, created_at, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task.id.as_str(),
            task.title.as_str(),
            task.description.as_str(),
            task.status.as_str(),
            planned.as_deref(),
            task.completed_at.as_deref(),
            task.created_at.as_str(),
            task.updated_at.as_str(),
            task.deleted_at.as_deref(),
        ],
    )?;
    Ok(())
}

fn insert_note_full(conn: &Connection, note: &Note, notebook_id: &str) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO notes (id, title, body, notebook_id, created_at, updated_at, deleted_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            note.id.as_str(),
            note.title.as_str(),
            note.body.as_str(),
            notebook_id,
            note.created_at.as_str(),
            note.updated_at.as_str(),
            note.deleted_at.as_deref(),
        ],
    )?;
    Ok(())
}

fn insert_notebook_full(conn: &Connection, entry: &Notebook) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO notebooks (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![
            entry.id.as_str(),
            entry.name.as_str(),
            entry.created_at.as_str()
        ],
    )?;
    Ok(())
}

fn insert_tag_full(conn: &Connection, entry: &Tag) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![
            entry.id.as_str(),
            entry.name.as_str(),
            entry.created_at.as_str()
        ],
    )?;
    Ok(())
}

fn insert_note_tag_full(conn: &Connection, pair: &BackupNoteTag) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO note_tags (note_id, tag_id) VALUES (?1, ?2)",
        params![pair.note_id.as_str(), pair.tag_id.as_str()],
    )?;
    Ok(())
}

fn insert_link_full(conn: &Connection, link: &Link) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO task_note_links (task_id, note_id, created_at) VALUES (?1, ?2, ?3)",
        params![
            link.task_id.as_str(),
            link.note_id.as_str(),
            link.created_at.as_str()
        ],
    )?;
    Ok(())
}

fn insert_note_revision_full(
    conn: &Connection,
    revision: &NoteRevision,
) -> Result<(), StorageError> {
    conn.execute(
        "INSERT INTO note_revisions (id, note_id, title, body, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            revision.id.as_str(),
            revision.note_id.as_str(),
            revision.title.as_str(),
            revision.body.as_str(),
            revision.created_at.as_str(),
        ],
    )?;
    Ok(())
}

/// 检查备份文件（只读，不改数据库）：通过后返回记录数量（技术方案 7.3）。
pub fn inspect_backup(path: &Path) -> Result<BackupCounts, StorageError> {
    load_backup(path).map(|loaded| loaded.counts)
}

impl Db {
    /// 在一个事务内读取四张表的一致快照（全部列，含回收站对象），并规范化排序。
    fn read_backup_data(&mut self) -> Result<BackupData, StorageError> {
        let tx = self.conn.transaction()?;
        let mut tasks = Vec::new();
        {
            let mut stmt = tx.prepare(&format!("SELECT {TASK_COLS} FROM tasks ORDER BY id"))?;
            let rows = stmt.query_map([], task_from_row)?;
            for row in rows {
                tasks.push(row?);
            }
        }
        let mut notes = Vec::new();
        {
            let mut stmt = tx.prepare(&format!("SELECT {NOTE_COLS} FROM notes ORDER BY id"))?;
            let rows = stmt.query_map([], note_from_row)?;
            for row in rows {
                notes.push(row?);
            }
        }
        let mut links = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT task_id, note_id, created_at FROM task_note_links ORDER BY task_id, note_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(Link {
                    task_id: row.get(0)?,
                    note_id: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?;
            for row in rows {
                links.push(row?);
            }
        }
        let mut note_revisions = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT id, note_id, title, body, created_at FROM note_revisions \
                 ORDER BY note_id, created_at, id",
            )?;
            let rows = stmt.query_map([], note_revision_from_row)?;
            for row in rows {
                note_revisions.push(row?);
            }
        }
        let mut notebooks = Vec::new();
        {
            let mut stmt = tx.prepare("SELECT id, name, created_at FROM notebooks ORDER BY id")?;
            let rows = stmt.query_map([], |row| {
                Ok(Notebook {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?;
            for row in rows {
                notebooks.push(row?);
            }
        }
        let mut tags = Vec::new();
        {
            let mut stmt = tx.prepare("SELECT id, name, created_at FROM tags ORDER BY id")?;
            let rows = stmt.query_map([], |row| {
                Ok(Tag {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?;
            for row in rows {
                tags.push(row?);
            }
        }
        let mut note_tags = Vec::new();
        {
            let mut stmt =
                tx.prepare("SELECT note_id, tag_id FROM note_tags ORDER BY note_id, tag_id")?;
            let rows = stmt.query_map([], |row| {
                Ok(BackupNoteTag {
                    note_id: row.get(0)?,
                    tag_id: row.get(1)?,
                })
            })?;
            for row in rows {
                note_tags.push(row?);
            }
        }
        let mut note_links = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT id, from_note_id, to_note_id, anchor, created_at FROM note_links \
                 ORDER BY from_note_id, to_note_id, anchor",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(crate::note_links::NoteLink {
                    id: row.get(0)?,
                    from_note_id: row.get(1)?,
                    to_note_id: row.get(2)?,
                    anchor: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?;
            for row in rows {
                note_links.push(row?);
            }
        }
        tx.commit()?;
        Ok(canonicalize(BackupData {
            tasks,
            notes,
            links,
            note_revisions,
            notebooks,
            tags,
            note_tags,
            note_links,
        }))
    }

    /// 在 DB 锁内捕获一致数据；调用方可在释放锁后写文件（P6）。
    pub fn capture_backup(&mut self) -> Result<BackupCapture, StorageError> {
        self.refresh_mmap();
        let data = self.read_backup_data()?;
        let counts = counts_of(&data);
        Ok(BackupCapture { data, counts })
    }

    fn write_backup_file(
        &mut self,
        target: &Path,
        now: &str,
        app_version: &str,
        update_last_backup: bool,
    ) -> Result<BackupCreated, StorageError> {
        let capture = self.capture_backup()?;
        let created = capture.write(target, now, app_version)?;
        if update_last_backup {
            self.meta_set("last_backup_at", now)?;
        }
        Ok(created)
    }

    /// 完整备份（技术方案 7.2）：读取一致快照 → 写临时文件并同步 → 改名到目标 →
    /// 成功后写入 `meta.last_backup_at`。任一步失败都不更新 `last_backup_at`，目标位置不留
    /// 临时或“看起来有效”的文件。
    pub fn create_backup(
        &mut self,
        target: &Path,
        now: &str,
        app_version: &str,
    ) -> Result<BackupCreated, StorageError> {
        self.write_backup_file(target, now, app_version, true)
    }

    /// 从备份恢复（技术方案 7.4）：
    /// 1. 重新检查备份文件（失败时当前数据不变）；
    /// 2. `pre_restore_path = Some` 时先为当前数据生成恢复前备份（失败则停止恢复）；
    /// 3. 单事务清空业务表并按依赖顺序整体写入备份记录（失败自动回滚）；
    ///    v1 / v2 备份的笔记缺归属 → 默认笔记本，带旧导入页脚 → 还原成真实结构；
    /// 4. 提交成功后写入 `meta.last_restore_at`。
    pub fn restore_backup(
        &mut self,
        backup_path: &Path,
        pre_restore_path: Option<&Path>,
        now: &str,
        app_version: &str,
    ) -> Result<RestoreOutcome, StorageError> {
        let loaded = load_backup(backup_path)?;

        if let Some(pre_path) = pre_restore_path {
            fault::fail_point(fault::FaultPoint::PreRestoreBackup)?;
            self.write_backup_file(pre_path, now, app_version, false)?;
        }

        let data = &loaded.data;
        // 页脚迁移只对 v1 / v2 备份做：这里必须是字面量 3，不能跟着 VERSION 走——
        // 否则 VERSION 升到 4 后恢复 v3 备份会误跑页脚迁移（v3 备份的页脚在写出前就已迁过）
        let from_v3 = loaded.version >= 3;
        in_tx(&mut self.conn, |tx| {
            tx.execute("DELETE FROM note_links", [])?;
            tx.execute("DELETE FROM task_note_links", [])?;
            tx.execute("DELETE FROM note_tags", [])?;
            tx.execute("DELETE FROM note_revisions", [])?;
            tx.execute("DELETE FROM notes", [])?;
            tx.execute("DELETE FROM tasks", [])?;
            tx.execute("DELETE FROM tags", [])?;
            tx.execute("DELETE FROM notebooks", [])?;
            for entry in &data.notebooks {
                insert_notebook_full(tx, entry)?;
            }
            for entry in &data.tags {
                insert_tag_full(tx, entry)?;
            }
            // 默认笔记本：meta 里记的 id 若在备份的笔记本里就沿用；否则取最早的；
            // 备份没带笔记本（v1 / v2）时按缺省规则重建「笔记」
            let default_id = crate::notebooks::ensure_default_notebook_tx(tx, now)?;
            for task in &data.tasks {
                insert_task_full(tx, task)?;
            }
            fault::fail_point(fault::FaultPoint::RestoreAfterTasks)?;
            for note in &data.notes {
                let notebook = if note.notebook_id.is_empty() {
                    default_id.as_str()
                } else {
                    note.notebook_id.as_str()
                };
                insert_note_full(tx, note, notebook)?;
            }
            if !from_v3 {
                // v1 / v2 备份的笔记可能还带着旧导入页脚：还原成真实的笔记本与标签
                crate::footers::migrate_note_footers(tx, &default_id, now)?;
            }
            for pair in &data.note_tags {
                insert_note_tag_full(tx, pair)?;
            }
            for revision in &data.note_revisions {
                insert_note_revision_full(tx, revision)?;
            }
            for link in &data.links {
                insert_link_full(tx, link)?;
            }
            // v4 起备份自带链接索引；v1–v3 没有——按已恢复的正文重建一次
            if data.note_links.is_empty() {
                crate::note_links::backfill_links_tx(tx, now)?;
            } else {
                for link in &data.note_links {
                    tx.execute(
                        "INSERT INTO note_links (id, from_note_id, to_note_id, anchor, created_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            link.id.as_str(),
                            link.from_note_id.as_str(),
                            link.to_note_id.as_str(),
                            link.anchor.as_str(),
                            link.created_at.as_str(),
                        ],
                    )?;
                }
            }
            Ok(())
        })?;

        // 完整恢复替换了全部笔记：清空摘录缓存，下一次列表读取按新数据重建。
        self.clear_note_excerpt_cache();
        self.clear_mentions_cache();
        self.clear_revision_summary_cache();
        self.meta_set("last_restore_at", now)?;
        Ok(RestoreOutcome {
            pre_restore_backup_path: pre_restore_path.map(Path::to_path_buf),
            restored_at: now.to_string(),
            counts: loaded.counts,
        })
    }
}

/// 仅测试用：读取一个有效备份，改写 `data` 后重新规范化、重算数量与校验和并写回新文件。
#[cfg(test)]
pub(crate) fn write_variant_for_test(
    src: &Path,
    dst: &Path,
    mutate: impl FnOnce(&mut BackupData),
) -> Result<(), StorageError> {
    let text = std::fs::read_to_string(src)
        .map_err(|e| StorageError::Database(format!("读取测试备份失败：{e}")))?;
    let mut value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| StorageError::Database(format!("解析测试备份失败：{e}")))?;
    let data_value = value
        .get("data")
        .cloned()
        .ok_or_else(|| StorageError::Database("测试备份缺少 data".to_string()))?;
    let mut data: BackupData = serde_json::from_value(data_value)
        .map_err(|e| StorageError::Database(format!("测试备份 data 无法解析：{e}")))?;
    mutate(&mut data);
    let data = canonicalize(data);
    let counts = counts_of(&data);
    let checksum = sha256_hex(&data_bytes(&data)?);
    let data_json = serde_json::to_value(&data)
        .map_err(|e| StorageError::Database(format!("测试备份 data 无法序列化：{e}")))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("data".to_string(), data_json);
        obj.insert(
            "counts".to_string(),
            serde_json::to_value(counts)
                .map_err(|e| StorageError::Database(format!("测试备份 counts 无法序列化：{e}")))?,
        );
        if let Some(checksum_obj) = obj.get_mut("checksum").and_then(|v| v.as_object_mut()) {
            checksum_obj.insert("value".to_string(), serde_json::Value::String(checksum));
        }
    }
    let text = serde_json::to_string_pretty(&value)
        .map_err(|e| StorageError::Database(format!("测试备份无法序列化：{e}")))?;
    std::fs::write(dst, text)
        .map_err(|e| StorageError::Database(format!("写入测试备份失败：{e}")))?;
    Ok(())
}

/// 把无法打开的数据文件改名保留（技术方案 7.5）：`chronote.db*` →
/// `chronote.db.corrupt-<stamp>*`，不删除、不改写任何现有文件。
///
/// 返回改名后的文件名（按 db / wal / shm 顺序）；中途失败时尽力把已改名的文件还原并返回错误。
pub fn quarantine_database_files(
    data_dir: &Path,
    stamp: &str,
) -> Result<Vec<String>, StorageError> {
    let suffixes = ["", "-wal", "-shm"];
    let mut present: Vec<(String, &str)> = Vec::new();
    for suffix in suffixes {
        let name = format!("chronote.db{suffix}");
        if data_dir.join(&name).exists() {
            present.push((name, suffix));
        }
    }
    if present.is_empty() {
        return Ok(Vec::new());
    }

    let mut base = format!("chronote.db.corrupt-{stamp}");
    let mut serial = 2u32;
    while present
        .iter()
        .any(|(_, suffix)| data_dir.join(format!("{base}{suffix}")).exists())
    {
        base = format!("chronote.db.corrupt-{stamp}-{serial}");
        serial += 1;
        if serial > 10_000 {
            return Err(StorageError::Database(
                "无法为损坏的数据文件找到可用的保留名称".to_string(),
            ));
        }
    }

    let mut renamed: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (original, suffix) in &present {
        let from = data_dir.join(original);
        let to_name = format!("{base}{suffix}");
        let to = data_dir.join(&to_name);
        if let Err(e) = std::fs::rename(&from, &to) {
            for (done_from, done_to) in renamed.iter().rev() {
                let _ = std::fs::rename(done_to, done_from);
            }
            return Err(StorageError::Database(format!(
                "无法保留损坏的数据文件（{original}）：{e}"
            )));
        }
        renamed.push((from, to));
    }
    Ok(renamed
        .into_iter()
        .filter_map(|(_, to)| to.file_name().and_then(|n| n.to_str()).map(str::to_string))
        .collect())
}
