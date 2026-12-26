//! 助手进程配置：从应用壳传入的环境变量读取，并提供 rig-core 模型连接配置。

use std::path::PathBuf;

use rig_core::catalog::{Catalog, Connector, ModelFacts, ModelSpec, Transport};
use rig_core::providers::openai::{OpenAIConfig, Route};
use rig_core::providers::registry::{ConnectError, ConnectOptions, ProviderConfig, ProviderId};
use rig_core::serve::ErasedHandler;
use rig_ecs::model::Models;

pub const ENV_DATA_DIR: &str = "CHRONOTE_DATA_DIR";
pub const ENV_GATEWAY: &str = "CHRONOTE_AGENT_GATEWAY";
pub const ENV_GATEWAY_TOKEN: &str = "CHRONOTE_AGENT_GATEWAY_TOKEN";
pub const ENV_PROVIDER: &str = "CHRONOTE_AGENT_PROVIDER";
pub const ENV_BASE_URL: &str = "CHRONOTE_AGENT_BASE_URL";
pub const ENV_MODEL: &str = "CHRONOTE_AGENT_MODEL";
pub const ENV_API_KEY: &str = "CHRONOTE_AGENT_API_KEY";
pub const ENV_CONTEXT_WINDOW: &str = "CHRONOTE_AGENT_CONTEXT_WINDOW";
/// 本进程绑定的助手会话 id（第四批 §27 多会话）：会话日志存它的子目录。
pub const ENV_SESSION_ID: &str = "CHRONOTE_AGENT_SESSION_ID";
pub const ENV_PARENT_PIPE: &str = "CHRONOTE_AGENT_PARENT_PIPE";

/// 上下文窗口的合法范围（与应用壳 设置 → 助手 同一口径）。
pub const CONTEXT_WINDOW_MIN: u32 = 1024;
pub const CONTEXT_WINDOW_MAX: u32 = 2_000_000;

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub data_dir: PathBuf,
    pub gateway_url: String,
    pub gateway_token: String,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    /// 自定义模型的上下文窗口（tokens）；None = 未设置（长对话不自动压缩）。
    pub context_window: Option<u32>,
    /// 本进程绑定的助手会话 id（会话日志目录名）；缺省 `default`。
    pub session_id: String,
    pub parent_pipe: bool,
}

impl AgentConfig {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let data_dir = get(ENV_DATA_DIR)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| format!("缺少环境变量 {ENV_DATA_DIR}"))?;
        let gateway_url = get(ENV_GATEWAY)
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("缺少环境变量 {ENV_GATEWAY}"))?;
        validate_loopback_http_url(&gateway_url)?;
        let gateway_token = get(ENV_GATEWAY_TOKEN)
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= 16)
            .ok_or_else(|| format!("缺少或过短的 {ENV_GATEWAY_TOKEN}"))?;
        let provider = get(ENV_PROVIDER)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "openai".to_string());
        if !matches!(provider.as_str(), "openai" | "anthropic") {
            return Err(format!("不支持的模型提供方：{provider}"));
        }
        let default_base = match provider.as_str() {
            "anthropic" => "https://api.anthropic.com/v1",
            _ => "https://api.openai.com/v1",
        };
        let base_url = get(ENV_BASE_URL)
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_base.to_string());
        validate_http_url(&base_url)?;
        let model = get(ENV_MODEL)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("缺少环境变量 {ENV_MODEL}"))?;
        if model.chars().count() > 200 {
            return Err("模型名称过长（最多 200 字）".to_string());
        }
        let api_key = get(ENV_API_KEY)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("缺少环境变量 {ENV_API_KEY}"))?;
        // 与应用壳同口径：越界或非数字的值按「未设置」处理，不让手改的数据挡住启动。
        let context_window = get(ENV_CONTEXT_WINDOW)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|raw| raw.parse::<u32>().ok())
            .filter(|value| (CONTEXT_WINDOW_MIN..=CONTEXT_WINDOW_MAX).contains(value));
        // 会话 id 只作为目录名用；非文件名安全字符按缺省处理，不让手改的环境变量造成路径逃逸。
        let session_id = get(ENV_SESSION_ID)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .filter(|s| {
                s.len() <= 64
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            })
            .unwrap_or_else(|| "default".to_string());
        let parent_pipe = get(ENV_PARENT_PIPE).as_deref() == Some("1");
        Ok(Self {
            data_dir,
            gateway_url,
            gateway_token,
            provider,
            base_url,
            model,
            api_key,
            context_window,
            session_id,
            parent_pipe,
        })
    }

    /// 供 rig-core 目录引用的模型名（`vendor/model`）。
    pub fn model_reference(&self) -> String {
        model_reference(&self.provider, &self.model)
    }
}

pub fn vendor_for(provider: &str) -> &'static str {
    if provider == "anthropic" {
        "anthropic"
    } else {
        "openai"
    }
}

/// 把用户填写的模型名规范成 `vendor/model`；模型名自带同一 vendor 前缀时不重复添加。
pub fn model_reference(provider: &str, model: &str) -> String {
    let vendor = vendor_for(provider);
    let model = model.trim();
    let prefix = format!("{vendor}/");
    let bare = model.strip_prefix(&prefix).unwrap_or(model);
    format!("{vendor}/{bare}")
}

fn validate_http_url(url: &str) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    let scheme_ok = (lower.starts_with("http://") && url.len() > "http://".len())
        || (lower.starts_with("https://") && url.len() > "https://".len());
    if !scheme_ok || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Base URL 需以 http:// 或 https:// 开头，且不含空白".to_string());
    }
    Ok(())
}

fn validate_loopback_http_url(url: &str) -> Result<(), String> {
    validate_http_url(url)?;
    let rest = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or_default();
    let host = rest.split('/').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    if host != "127.0.0.1" && host != "localhost" {
        return Err("工具网关必须位于本机回环地址（127.0.0.1 / localhost）".to_string());
    }
    Ok(())
}

/// 按配置构造 rig-core 连接器：只配置当前提供方；自定义模型名插入目录（tools=true）。
pub fn build_models(config: &AgentConfig) -> Result<(Models, String), String> {
    let vendor = vendor_for(&config.provider);
    let provider_id = ProviderId::catalog(vendor)
        .ok_or_else(|| format!("rig-core 不认识模型提供方：{vendor}"))?;
    let mut connector = Connector::default();
    if config.provider == "anthropic" {
        let options = ConnectOptions::new()
            .api_key(config.api_key.clone())
            .base_url(config.base_url.clone());
        connector.provide(provider_id, options);
    } else {
        // 「OpenAI 兼容」保持 Chat Completions（/chat/completions），
        // 不跟官方 OpenAI 方言默认切到 Responses API，避免既有兼容端点失效。
        let api_key = config.api_key.clone();
        let base_url = config.base_url.clone();
        connector.provide(
            provider_id,
            move |spec: &ModelSpec,
                  catalog: &Catalog,
                  transport: &Transport|
                  -> Result<ErasedHandler, ConnectError> {
                let http = transport.shared().ok_or(ConnectError::NoHttpClient)?;
                let provider = OpenAIConfig::new(api_key.clone())
                    .with_base_url(base_url.clone())
                    .with_route(Route::Chat);
                let facts = ModelFacts::new(spec.clone()).with_catalog(catalog);
                let label = spec.reference();
                Ok(ProviderConfig::OpenAi(provider)
                    .completion_handler(&label, &spec.id, http, facts))
            },
        );
    }
    let reference = config.model_reference();
    let bare_model = reference
        .split_once('/')
        .map(|(_, model)| model)
        .unwrap_or(reference.as_str())
        .to_string();
    let needs_insert = match connector.catalog().resolve(&reference) {
        Ok(found) => {
            !found.spec.tools
                || (config.provider == "anthropic" && found.spec.max_output_tokens.is_none())
                // 用户显式设置了上下文窗口而目录模型没有：补上，长对话压缩才有时机（第四批 §27）。
                || (config.context_window.is_some() && found.spec.context_window.is_none())
        }
        Err(_) => true,
    };
    if needs_insert {
        let mut spec = ModelSpec::new(provider_id, bare_model).with_tools(true);
        if config.provider == "anthropic" {
            // Anthropic Messages 要求请求携带 max_tokens；自定义模型给一个保守上限。
            spec = spec.with_max_output_tokens(4096);
        }
        if let Some(window) = config.context_window {
            spec = spec.with_context_window(window);
        }
        connector.catalog_mut().insert(spec);
    }
    if let Err(error) = connector.catalog().resolve(&reference) {
        return Err(format!("模型引用无法解析：{reference}（{error}）"));
    }
    Ok((Models(connector), reference))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn base_env() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            (ENV_DATA_DIR, "C:/tmp/chronote-agent-test"),
            (ENV_GATEWAY, "http://127.0.0.1:4567"),
            (ENV_GATEWAY_TOKEN, "0123456789abcdef0123456789abcdef"),
            (ENV_PROVIDER, "openai"),
            (ENV_MODEL, "gpt-4o-mini"),
            (ENV_API_KEY, "sk-test"),
        ])
    }

    #[test]
    fn config_reads_env_and_defaults_base_url() {
        let env = base_env();
        let cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        assert_eq!(cfg.gateway_url, "http://127.0.0.1:4567");
        assert_eq!(cfg.base_url, "https://api.openai.com/v1");
        assert_eq!(cfg.model_reference(), "openai/gpt-4o-mini");
        assert_eq!(cfg.context_window, None);
        assert!(!cfg.parent_pipe);
    }

    #[test]
    fn context_window_reads_env_and_drops_out_of_range() {
        let mut env = base_env();
        env.insert(ENV_CONTEXT_WINDOW, " 8192 ");
        let cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        assert_eq!(cfg.context_window, Some(8192));

        // 越界或非数字：按「未设置」处理，不让手改的数据挡住启动。
        let mut env = base_env();
        env.insert(ENV_CONTEXT_WINDOW, "1023");
        let cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        assert_eq!(cfg.context_window, None);
        let mut env = base_env();
        env.insert(ENV_CONTEXT_WINDOW, "abc");
        let cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        assert_eq!(cfg.context_window, None);
    }

    #[test]
    fn build_models_applies_custom_context_window() {
        let env = base_env();
        let mut cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        cfg.model = "my-custom-model".to_string();
        cfg.base_url = "http://127.0.0.1:9999/v1".to_string();
        cfg.context_window = Some(8192);
        let (models, reference) = build_models(&cfg).unwrap();
        assert_eq!(reference, "openai/my-custom-model");
        assert!(models.connect(&reference).is_ok());
        let found = models.0.catalog().resolve(&reference).unwrap();
        assert_eq!(found.spec.context_window, Some(8192));
    }

    #[test]
    fn model_reference_does_not_duplicate_vendor_prefix() {
        assert_eq!(
            model_reference("openai", "openai/gpt-4o-mini"),
            "openai/gpt-4o-mini"
        );
        assert_eq!(
            model_reference("anthropic", "claude-sonnet-4-5"),
            "anthropic/claude-sonnet-4-5"
        );
        assert_eq!(
            model_reference("openai", "openrouter/meta/llama"),
            "openai/openrouter/meta/llama"
        );
    }

    #[test]
    fn config_rejects_non_loopback_gateway_and_missing_key() {
        let mut env = base_env();
        env.insert(ENV_GATEWAY, "http://example.com:4567");
        assert!(AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).is_err());
        let mut env = base_env();
        env.remove(ENV_API_KEY);
        assert!(AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).is_err());
        let mut env = base_env();
        env.insert(ENV_PROVIDER, "gemini");
        assert!(AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).is_err());
    }

    #[test]
    fn build_models_accepts_custom_model() {
        let env = base_env();
        let mut cfg = AgentConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string())).unwrap();
        cfg.model = "my-custom-model".to_string();
        cfg.base_url = "http://127.0.0.1:9999/v1".to_string();
        let (models, reference) = build_models(&cfg).unwrap();
        assert_eq!(reference, "openai/my-custom-model");
        assert!(models.connect(&reference).is_ok());
    }
}
