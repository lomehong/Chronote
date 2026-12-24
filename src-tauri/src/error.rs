//! 命令层错误（技术方案 9.3）：带代码的结构，前端据此显示文案、不解析错误字符串。

use chronote_storage::StorageError;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct IpcError {
    /// "validation" | "not_found" | "storage" | ...
    pub code: &'static str,
    /// 可直接展示的中文说明
    pub message: String,
    /// 校验错误的字段名
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// 校验错误的规则代号
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
}

impl IpcError {
    pub fn storage(message: impl Into<String>) -> IpcError {
        IpcError {
            code: "storage",
            message: message.into(),
            field: None,
            rule: None,
        }
    }
}

impl From<StorageError> for IpcError {
    fn from(err: StorageError) -> Self {
        match err {
            StorageError::Validation(field_error) => IpcError {
                code: "validation",
                message: field_error.message.clone(),
                field: Some(field_error.field.clone()),
                rule: Some(field_error.rule.clone()),
            },
            StorageError::NotFound => IpcError {
                code: "not_found",
                message: "对象不存在".to_string(),
                field: None,
                rule: None,
            },
            StorageError::Database(message) => IpcError {
                code: "storage",
                message,
                field: None,
                rule: None,
            },
            StorageError::InvalidBackup(message) => IpcError {
                code: "invalid_backup",
                message,
                field: None,
                rule: None,
            },
            StorageError::UnsupportedVersion(message) => IpcError {
                code: "unsupported_version",
                message,
                field: None,
                rule: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn optional_fields_are_left_out_when_empty() {
        // 前端按 code 分支、不解析文案；空的可选字段不出现在 JSON 里（合约镜像与此一致）。
        assert_eq!(
            serde_json::to_value(IpcError::storage("数据库暂不可用")).unwrap(),
            json!({ "code": "storage", "message": "数据库暂不可用" })
        );
        assert_eq!(
            serde_json::to_value(IpcError {
                code: "validation",
                message: "请填写标题".to_string(),
                field: Some("title".to_string()),
                rule: Some("required".to_string()),
            })
            .unwrap(),
            json!({ "code": "validation", "message": "请填写标题", "field": "title", "rule": "required" })
        );
    }

    #[test]
    fn storage_errors_map_to_stable_codes() {
        let code = |error: IpcError| {
            let value = serde_json::to_value(error).unwrap();
            value["code"].as_str().unwrap().to_string()
        };
        assert_eq!(code(StorageError::NotFound.into()), "not_found");
        assert_eq!(code(StorageError::Database("x".into()).into()), "storage");
        assert_eq!(
            code(StorageError::InvalidBackup("x".into()).into()),
            "invalid_backup"
        );
        assert_eq!(
            code(StorageError::UnsupportedVersion("x".into()).into()),
            "unsupported_version"
        );
    }
}
