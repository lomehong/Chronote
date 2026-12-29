//! 存储层错误。命令层据此映射为带代码的错误结构（技术方案 9.3）。

use chronote_core::FieldError;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// 字段级校验失败（含字段与要求）
    #[error("{0}")]
    Validation(#[from] FieldError),
    /// 对象不存在（或已在回收站，不能参与此操作）
    #[error("对象不存在")]
    NotFound,
    /// 数据库打开、读写或约束错误
    #[error("数据库错误：{0}")]
    Database(String),
    /// 备份文件无效 / 已损坏 / 关联不完整（7.3 步骤 1、2、4、5、6）
    #[error("{0}")]
    InvalidBackup(String),
    /// 备份版本不受支持（7.3 步骤 3）
    #[error("{0}")]
    UnsupportedVersion(String),
}

impl From<rusqlite::Error> for StorageError {
    fn from(err: rusqlite::Error) -> Self {
        StorageError::Database(err.to_string())
    }
}

impl StorageError {
    /// 契约里的错误代码（技术方案 9.3）：validation / not_found / storage / invalid_backup / unsupported_version。
    pub fn code(&self) -> &'static str {
        match self {
            StorageError::Validation(_) => "validation",
            StorageError::NotFound => "not_found",
            StorageError::Database(_) => "storage",
            StorageError::InvalidBackup(_) => "invalid_backup",
            StorageError::UnsupportedVersion(_) => "unsupported_version",
        }
    }

    /// 字段级校验错误（自带完整文案，如「已存在同名笔记本。」）。
    pub fn validation_message(message: impl Into<String>) -> Self {
        StorageError::Validation(FieldError {
            field: "name".into(),
            rule: "duplicate".into(),
            limit: None,
            actual: None,
            message: message.into(),
        })
    }
}
