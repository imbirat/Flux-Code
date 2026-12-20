use crate::error::{AppError, AppResult};
use crate::types::{ProviderInfo, Usage};
use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub mod anthropic;
pub mod gemini;
pub mod keys;
pub mod models;
pub mod openai;
pub mod search;
pub mod sse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKind {
    OpenAi,
    OpenRouter,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub api: ApiKind,
    pub base_url: String,
    pub api_key: String,
    pub is_custom: bool,
}

#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
pub enum ChatPart {
    Text(String),
    Image { mime: String, data: String },
    ToolCall(ToolCall),
    ToolResult {
        tool_call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub parts: Vec<ChatPart>,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub effort: Option<String>,
    pub max_tokens: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone)]
pub enum ProviderEvent {
    Text(String),
    Reasoning(String),
    ToolCall(ToolCall),
    Usage(Usage),
    Finish(String),
}

#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    async fn list_models(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
    ) -> AppResult<Vec<models::RemoteModel>>;

    async fn stream_chat(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        request: ChatRequest,
        tx: mpsc::UnboundedSender<ProviderEvent>,
        cancel: CancellationToken,
    ) -> AppResult<()>;
}

pub fn adapter_for(api: ApiKind) -> Box<dyn ProviderAdapter> {
    match api {
        ApiKind::OpenAi | ApiKind::OpenRouter => Box::new(openai::OpenAiAdapter),
        ApiKind::Anthropic => Box::new(anthropic::AnthropicAdapter),
        ApiKind::Gemini => Box::new(gemini::GeminiAdapter),
    }
}

pub struct BuiltinProvider {
    pub id: &'static str,
    pub name: &'static str,
    pub api: ApiKind,
    pub base_url: &'static str,
    pub key_url: &'static str,
}

pub const BUILTINS: &[BuiltinProvider] = &[
    BuiltinProvider {
        id: "groq",
        name: "Groq",
        api: ApiKind::OpenAi,
        base_url: "https://api.groq.com/openai/v1",
        key_url: "https://console.groq.com/keys",
    },
    BuiltinProvider {
        id: "google",
        name: "Google",
        api: ApiKind::Gemini,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        key_url: "https://aistudio.google.com/apikey",
    },
    BuiltinProvider {
        id: "anthropic",
        name: "Anthropic",
        api: ApiKind::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        key_url: "https://console.anthropic.com/settings/keys",
    },
    BuiltinProvider {
        id: "openai",
        name: "OpenAI",
        api: ApiKind::OpenAi,
        base_url: "https://api.openai.com/v1",
        key_url: "https://platform.openai.com/api-keys",
    },
    BuiltinProvider {
        id: "openrouter",
        name: "OpenRouter",
        api: ApiKind::OpenRouter,
        base_url: "https://openrouter.ai/api/v1",
        key_url: "https://openrouter.ai/keys",
    },
    BuiltinProvider {
        id: "nvidia",
        name: "Nvidia",
        api: ApiKind::OpenAi,
        base_url: "https://integrate.api.nvidia.com/v1",
        key_url: "https://build.nvidia.com/",
    },
];

pub fn builtin(id: &str) -> Option<&'static BuiltinProvider> {
    BUILTINS.iter().find(|p| p.id == id)
}

pub fn builtin_info(
    def: &BuiltinProvider,
    connected: bool,
    models: &[crate::types::ModelInfo],
) -> ProviderInfo {
    ProviderInfo {
        id: def.id.to_string(),
        name: def.name.to_string(),
        kind: "builtin".to_string(),
        base_url: Some(def.base_url.to_string()),
        key_url: Some(def.key_url.to_string()),
        connected,
        model_count: models.len(),
    }
}

pub fn is_custom_id(id: &str) -> bool {
    id.starts_with("custom:")
}

pub fn resolve_config(
    conn: &rusqlite::Connection,
    provider_id: &str,
) -> AppResult<ProviderConfig> {
    if let Some(def) = builtin(provider_id) {
        let api_key = keys::get_key(provider_id)?.ok_or_else(|| {
            AppError::new("not-connected", "Connect this provider in Settings first.")
        })?;
        return Ok(ProviderConfig {
            id: def.id.to_string(),
            name: def.name.to_string(),
            api: def.api,
            base_url: def.base_url.to_string(),
            api_key,
            is_custom: false,
        });
    }
    let custom = crate::db::get_custom_provider(conn, provider_id)?;
    let api_key = keys::get_key(provider_id)?.unwrap_or_default();
    Ok(ProviderConfig {
        id: custom.id,
        name: custom.name,
        api: ApiKind::OpenAi,
        base_url: custom
            .base_url
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_string(),
        api_key,
        is_custom: true,
    })
}

pub fn provider_infos(conn: &rusqlite::Connection) -> Vec<ProviderInfo> {
    let mut infos = Vec::new();
    for def in BUILTINS {
        let models = crate::db::cached_provider_models(conn, def.id).unwrap_or_default();
        let connected = keys::get_key(def.id).ok().flatten().is_some();
        infos.push(builtin_info(def, connected, &models));
    }
    if let Ok(customs) = crate::db::list_custom_providers(conn) {
        for mut custom in customs {
            let models = crate::db::cached_provider_models(conn, &custom.id).unwrap_or_default();
            custom.connected = true;
            custom.model_count = models.len();
            infos.push(custom);
        }
    }
    infos
}

pub fn all_cached_models(conn: &rusqlite::Connection) -> Vec<crate::types::ModelInfo> {
    let mut all = Vec::new();
    for provider in provider_infos(conn) {
        if provider.connected {
            let models = crate::db::cached_provider_models(conn, &provider.id).unwrap_or_default();
            all.extend(models);
        }
    }
    all
}

pub fn api_error(status: reqwest::StatusCode, body: &str, provider: &str) -> AppError {
    let detail = extract_error_message(body);
    let code = match status.as_u16() {
        401 | 403 => "invalid-key",
        402 => "insufficient-credits",
        404 => "model-not-found",
        429 => "rate-limit",
        400 | 422 => "invalid-request",
        500..=599 => "provider-unavailable",
        _ => "provider-error",
    };
    let message = match code {
        "invalid-key" => format!("{provider} rejected the API key."),
        "insufficient-credits" => format!("{provider} reports that this account has no credit left."),
        "model-not-found" => format!("{provider} could not find that model."),
        "rate-limit" => format!("{provider} is rate limiting requests. Try again in a moment."),
        "invalid-request" => format!("{provider} rejected the request."),
        "provider-unavailable" => format!("{provider} is not responding right now."),
        _ => format!("{provider} returned an error."),
    };
    let mut err = AppError::new(code, message);
    if let Some(detail) = detail {
        err = err.with_detail(detail);
    } else {
        err = err.with_detail(format!("HTTP {}", status.as_u16()));
    }
    err
}

fn extract_error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let candidates = [
        value.pointer("/error/message"),
        value.pointer("/error"),
        value.pointer("/message"),
        value.pointer("/detail"),
    ];
    for candidate in candidates.into_iter().flatten() {
        if let Some(text) = candidate.as_str() {
            if !text.trim().is_empty() {
                return Some(text.trim().chars().take(600).collect());
            }
        }
    }
    None
}

pub async fn read_error_body(response: reqwest::Response) -> (reqwest::StatusCode, String) {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    (status, body.chars().take(4000).collect())
}

pub async fn send_with_retry(
    client: &reqwest::Client,
    config: &ProviderConfig,
    url: &str,
    headers: &[(&str, String)],
    body: &Value,
    cancel: &CancellationToken,
) -> AppResult<reqwest::Response> {
    let mut last_error: Option<AppError> = None;
    for attempt in 0..3u32 {
        let mut request = client
            .post(url)
            .header("Accept", "text/event-stream")
            .header("Content-Type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let send = request.json(body).send();
        let response = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::cancelled()),
            res = send => res.map_err(AppError::net)?,
        };
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if status.as_u16() == 429 || status.is_server_error() {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(1 + attempt as u64);
            let (status, text) = read_error_body(response).await;
            last_error = Some(api_error(status, &text, &config.name).with_detail(format!(
                "{}\nRetrying after {}s (attempt {}/3)",
                extract_error_message(&text).unwrap_or_default(),
                retry_after,
                attempt + 1
            )));
            if attempt < 2 {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(AppError::cancelled()),
                    _ = tokio::time::sleep(Duration::from_secs(retry_after.min(8))) => {}
                }
                continue;
            }
            break;
        }
        let (status, text) = read_error_body(response).await;
        return Err(api_error(status, &text, &config.name));
    }
    Err(last_error.unwrap_or_else(|| AppError::new("provider-error", "The provider request failed.")))
}

pub fn model_url(base_url: &str) -> String {
    format!("{}/models", base_url.trim_end_matches('/'))
}

pub fn effective_effort(request: &ChatRequest) -> Option<String> {
    request
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "off")
        .map(ToString::to_string)
}

pub fn effort_rank(effort: &str) -> u32 {
    match effort {
        "none" | "off" => 0,
        "minimal" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "xhigh" => 5,
        "max" => 6,
        _ => 0,
    }
}

/// OpenAI models that only work through the Responses API. Custom providers
/// and other OpenAI-compatible vendors stay on Chat Completions.
pub fn model_requires_responses(model: &str) -> bool {
    let id = model.trim().to_ascii_lowercase();
    if id.contains("codex") || id.contains("computer-use") {
        return true;
    }
    id.ends_with("-pro")
        || id.starts_with("o1-pro")
        || id.starts_with("o3-pro")
        || id.starts_with("gpt-5-pro")
        || id.starts_with("gpt-5.1-pro")
        || id.starts_with("gpt-5.2-pro")
}

pub fn requires_responses_api(config: &ProviderConfig, model: &str) -> bool {
    config.id == "openai" && !config.is_custom && model_requires_responses(model)
}
