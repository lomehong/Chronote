//! 远端工具：把应用壳 `tools.rs` 的工具清单注册成 rig-harness 工具实体。
//!
//! 工具定义（名称、说明、JSON Schema）由应用壳的只读回环网关提供；调用经
//! `POST /tool` 交回应用壳执行，写路径、事务与高风险确认卡片全部留在应用壳。

use std::collections::HashSet;
use std::time::Duration;

use bevy_ecs::prelude::*;
use rig_core::completion::ToolAnnotations;
use rig_core::message::ToolName;
use rig_core::tool::{DynamicTool, ToolExecutionError, ToolOutput};
use rig_core::wasm_compat::WasmBoxedFuture;
use rig_ecs::tools::{ToolOptions, WorldToolsExt};
use rig_harness::prelude::blocking;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::AgentConfig;

#[derive(Clone, Debug, Deserialize)]
pub struct ManifestTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    tools: Vec<ManifestTool>,
}

/// 从应用壳工具网关读取工具清单并注册到世界；返回注册成功的工具名（清单顺序）。
pub fn register_remote_tools(
    world: &mut World,
    config: &AgentConfig,
) -> Result<Vec<String>, String> {
    let manifest = fetch_manifest(config)?;
    let mut seen = HashSet::new();
    let mut registered = Vec::new();
    for entry in manifest {
        let name = entry.name.trim().to_string();
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        let Ok(tool_name) = ToolName::new(name.clone()) else {
            eprintln!("[chronote-agent] 跳过非法工具名：{name}");
            continue;
        };
        if !entry.input_schema.is_object() {
            eprintln!("[chronote-agent] 跳过缺少对象 schema 的工具：{name}");
            continue;
        }
        let gateway = config.gateway_url.clone();
        let token = config.gateway_token.clone();
        let callback_name = name.clone();
        let tool = DynamicTool::new(
            tool_name,
            entry.description.clone(),
            entry.input_schema.clone(),
            move |args: Value| -> WasmBoxedFuture<'static, Result<ToolOutput, ToolExecutionError>> {
                let gateway = gateway.clone();
                let token = token.clone();
                let name = callback_name.clone();
                Box::pin(async move { call_gateway_tool(&gateway, &token, &name, args).await })
            },
        )
        .with_annotations(ToolAnnotations::default().with_read_only(entry.read_only));
        let (definition, handler, _liveness) = tool.into_parts();
        world.spawn_tool(definition, handler, ToolOptions::default());
        registered.push(name);
    }
    Ok(registered)
}

fn fetch_manifest(config: &AgentConfig) -> Result<Vec<ManifestTool>, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        // 回环请求不走系统代理。
        .no_proxy()
        .build()
        .map_err(|e| format!("无法初始化工具网关客户端：{e}"))?;
    let url = format!("{}/tools", config.gateway_url);
    let response = client
        .get(&url)
        .bearer_auth(&config.gateway_token)
        .send()
        .map_err(|e| format!("无法连接工具网关 {url}：{e}"))?;
    let status = response.status();
    let text = response
        .text()
        .map_err(|e| format!("读取工具清单失败：{e}"))?;
    if !status.is_success() {
        return Err(format!(
            "工具网关返回 HTTP {}：{}",
            status.as_u16(),
            truncate_text(&text, 300)
        ));
    }
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("工具清单不是合法 JSON：{e}"))?;
    Ok(manifest.tools)
}

async fn call_gateway_tool(
    gateway: &str,
    token: &str,
    name: &str,
    args: Value,
) -> Result<ToolOutput, ToolExecutionError> {
    let url = format!("{gateway}/tool");
    let token = token.to_string();
    let name = name.to_string();
    let outcome = blocking(move || {
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            // 高危工具会在应用壳等待主窗口确认（最长 180 秒），留足余量。
            .timeout(Duration::from_secs(600))
            // 回环请求不走系统代理。
            .no_proxy()
            .build()
            .map_err(|e| ToolExecutionError::network(format!("无法初始化工具网关客户端：{e}")))?;
        let response = client
            .post(&url)
            .bearer_auth(&token)
            .json(&json!({ "name": name, "args": args }))
            .send()
            .map_err(|e| ToolExecutionError::network(format!("无法连接工具网关：{e}")))?;
        let status = response.status();
        let text = response
            .text()
            .map_err(|e| ToolExecutionError::network(format!("读取工具网关响应失败：{e}")))?;
        if !status.is_success() {
            return Err(ToolExecutionError::other(format!(
                "工具网关返回 HTTP {}：{}",
                status.as_u16(),
                truncate_text(&text, 500)
            )));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| ToolExecutionError::other(format!("工具网关响应不是合法 JSON：{e}")))?;
        if value.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(value.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("工具执行失败")
                .to_string();
            Err(ToolExecutionError::other(message))
        }
    })
    .await?;
    Ok(ToolOutput::json(outcome))
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 工具调用轨迹里给人看的简短摘要（不替代发给模型的完整结果）。
pub fn tool_preview(value: &Value) -> String {
    if let Some(title) = value.get("title").and_then(Value::as_str) {
        return if value.get("status").is_some() {
            format!("任务「{title}」")
        } else if value.get("body").is_some() {
            format!(
                "笔记「{}」",
                if title.trim().is_empty() {
                    "未命名笔记"
                } else {
                    title
                }
            )
        } else {
            format!("「{title}」")
        };
    }
    if let Some(task) = value.get("task") {
        if let Some(title) = task.get("title").and_then(Value::as_str) {
            let links = value
                .get("linked_notes")
                .and_then(Value::as_array)
                .map(|items| items.len())
                .unwrap_or(0);
            return if links > 0 {
                format!("任务「{title}」· {links} 篇关联笔记")
            } else {
                format!("任务「{title}」")
            };
        }
    }
    if let Some(note) = value.get("note") {
        if let Some(title) = note.get("title").and_then(Value::as_str) {
            let shown = if title.trim().is_empty() {
                "未命名笔记"
            } else {
                title
            };
            let links = value
                .get("linked_tasks")
                .and_then(Value::as_array)
                .map(|items| items.len())
                .unwrap_or(0);
            return if links > 0 {
                format!("笔记「{shown}」· {links} 个关联任务")
            } else {
                format!("笔记「{shown}」")
            };
        }
    }
    if let Some(outcome) = value.get("outcome").and_then(Value::as_str) {
        return if outcome == "already_linked" {
            "本来就已关联".to_string()
        } else {
            "已建立关联".to_string()
        };
    }
    if let Some(removed) = value.get("removed").and_then(Value::as_bool) {
        return if removed {
            "已解除关联".to_string()
        } else {
            "没有这条关联".to_string()
        };
    }
    if value.get("purged").and_then(Value::as_bool) == Some(true) {
        return "已永久删除".to_string();
    }
    if value.get("mode").is_some() && value.get("plan").is_some() {
        return "计划视图".to_string();
    }
    if value.get("summary").is_some() && value.get("completed_tasks").is_some() {
        return "回顾摘要".to_string();
    }
    if value.get("due").is_some() && value.get("carried").is_some() {
        return "今日视图".to_string();
    }
    if let Some(notes) = value.get("notes").and_then(Value::as_array) {
        return format!("{} 条笔记", notes.len());
    }
    if let Some(tasks) = value.get("tasks").and_then(Value::as_array) {
        return format!("{} 条任务", tasks.len());
    }
    if let Some(total) = value.get("total").and_then(Value::as_u64) {
        return format!("共 {total} 条");
    }
    if let Some(date) = value.get("date").and_then(Value::as_str) {
        return format!("日期 {date}");
    }
    let serialized = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    truncate_text(&serialized, 200)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_describes_tasks_notes_and_fallbacks() {
        assert_eq!(
            tool_preview(&json!({"id":"t1","title":"写报告","status":"todo"})),
            "任务「写报告」"
        );
        assert_eq!(
            tool_preview(&json!({"id":"n1","title":"","body":"正文"})),
            "笔记「未命名笔记」"
        );
        assert_eq!(tool_preview(&json!({"tasks":[{},{}]})), "2 条任务");
        assert!(tool_preview(&json!({"weird": true})).contains("weird"));
        let long = json!({"x": "字".repeat(500)});
        assert!(tool_preview(&long).chars().count() <= 201);
    }
}
