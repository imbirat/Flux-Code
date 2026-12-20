use crate::error::AppResult;
use crate::types::{ModelInfo, ProviderInfo};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Deserialize, Clone)]
struct Rule {
    #[serde(default = "any_provider")]
    provider: String,
    pattern: String,
    context: u64,
    #[serde(default)]
    vision: bool,
    #[serde(default = "default_true")]
    tools: bool,
    #[serde(default)]
    effort: Vec<String>,
}

fn any_provider() -> String {
    "*".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Clone)]
struct Defaults {
    context: u64,
    #[serde(default)]
    vision: bool,
    #[serde(default = "default_true")]
    tools: bool,
    #[serde(default)]
    effort: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CapabilityFile {
    rules: Vec<Rule>,
    provider_defaults: HashMap<String, Defaults>,
}

struct CompiledRule {
    rule: Rule,
    regex: Regex,
}

fn compiled() -> &'static (Vec<CompiledRule>, HashMap<String, Defaults>) {
    static COMPILED: OnceLock<(Vec<CompiledRule>, HashMap<String, Defaults>)> = OnceLock::new();
    COMPILED.get_or_init(|| {
        let raw = include_str!("../../../model_capabilities.json");
        let parsed: CapabilityFile =
            serde_json::from_str(raw).expect("model_capabilities.json must be valid");
        let rules = parsed
            .rules
            .into_iter()
            .filter_map(|rule| {
                Regex::new(&rule.pattern)
                    .ok()
                    .map(|regex| CompiledRule { rule, regex })
            })
            .collect();
        (rules, parsed.provider_defaults)
    })
}

#[derive(Debug, Clone)]
pub struct RemoteModel {
    pub id: String,
    pub name: Option<String>,
    pub context: Option<u64>,
    pub tools: Option<bool>,
    pub vision: Option<bool>,
    pub effort: Option<Vec<String>>,
    pub raw: Value,
}

impl RemoteModel {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: None,
            context: None,
            tools: None,
            vision: None,
            effort: None,
            raw: Value::Null,
        }
    }
}

pub fn normalize_model(
    provider: &ProviderInfo,
    remote: RemoteModel,
    overrides: &HashMap<String, bool>,
) -> ModelInfo {
    let (rules, defaults_map) = compiled();
    let provider_key = if provider.kind == "custom" {
        "custom"
    } else {
        provider.id.as_str()
    };
    let defaults = defaults_map.get(provider_key).cloned().unwrap_or(Defaults {
        context: 128000,
        vision: false,
        tools: true,
        effort: vec![],
    });

    let rule = rules
        .iter()
        .find(|compiled| {
            (compiled.rule.provider == "*" || compiled.rule.provider == provider_key)
                && compiled.regex.is_match(&remote.id)
        })
        .map(|c| &c.rule);

    let mut context = remote
        .context
        .or(rule.map(|r| r.context))
        .unwrap_or(defaults.context);
    if context < 1024 {
        context *= 1000;
    }
    let mut vision = remote
        .vision
        .or(rule.map(|r| r.vision))
        .unwrap_or(defaults.vision);
    let mut tools = remote
        .tools
        .or(rule.map(|r| r.tools))
        .unwrap_or(defaults.tools);
    let mut effort_levels = remote
        .effort
        .clone()
        .or_else(|| rule.map(|r| r.effort.clone()))
        .unwrap_or_else(|| defaults.effort.clone());

    // Provider metadata wins when it is more specific.
    if let Some(params) = remote
        .raw
        .get("supported_parameters")
        .and_then(|v| v.as_array())
    {
        let names: Vec<&str> = params.iter().filter_map(|v| v.as_str()).collect();
        if names.iter().any(|n| *n == "reasoning" || *n == "include_reasoning") {
            if effort_levels.is_empty() {
                effort_levels = vec!["low".into(), "medium".into(), "high".into()];
            }
        }
        if !names.contains(&"tools") && !names.contains(&"tool_choice") {
            tools = false;
        }
    }
    if let Some(modalities) = remote
        .raw
        .get("architecture")
        .and_then(|a| a.get("input_modalities"))
        .and_then(|v| v.as_array())
    {
        vision = modalities.iter().any(|v| v.as_str() == Some("image"));
    }

    if provider_key == "custom" {
        tools = true;
        vision = remote.vision.unwrap_or(false);
        effort_levels = vec![];
    }

    let key = format!("{}:{}", provider.id, remote.id);
    let mut supports_effort = !effort_levels.is_empty();
    if let Some(enabled) = overrides.get(&key) {
        supports_effort = *enabled;
        if *enabled && effort_levels.is_empty() {
            effort_levels = vec!["low".into(), "medium".into(), "high".into()];
        }
    }
    if !supports_effort {
        effort_levels.clear();
    }

    let display_name = remote.name.unwrap_or_else(|| pretty_model_name(&remote.id));
    let name = if display_name.is_empty() {
        remote.id.clone()
    } else {
        display_name
    };

    ModelInfo {
        id: remote.id,
        name,
        provider_id: provider.id.clone(),
        provider_name: provider.name.clone(),
        context_window: Some(context),
        supports_effort,
        effort_levels,
        supports_vision: vision,
        supports_tools: tools,
    }
}

fn pretty_model_name(id: &str) -> String {
    id.split('/')
        .last()
        .unwrap_or(id)
        .replace(['-', '_'], " ")
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn preselect(provider_id: &str, models: &[ModelInfo]) -> Vec<String> {
    if models.is_empty() {
        return Vec::new();
    }
    let usable = |model: &ModelInfo| model.supports_tools;
    if provider_id == "openrouter" {
        let wants = [
            "anthropic/claude-sonnet-4",
            "openai/gpt-5",
            "google/gemini-2.5-pro",
            "deepseek/deepseek-chat",
            "meta-llama/llama-3.3-70b",
            "qwen/qwen3",
        ];
        let mut picked = Vec::new();
        for want in wants {
            if let Some(model) = models
                .iter()
                .find(|m| m.id.starts_with(want) && usable(m))
            {
                if !picked.contains(&model.id) {
                    picked.push(model.id.clone());
                }
            }
        }
        for model in models.iter().filter(|m| usable(m)) {
            if picked.len() >= 10 {
                break;
            }
            if !picked.contains(&model.id) {
                picked.push(model.id.clone());
            }
        }
        return picked;
    }
    let picked: Vec<String> = models
        .iter()
        .filter(|m| usable(m))
        .map(|m| m.id.clone())
        .collect();
    if picked.is_empty() {
        models.iter().map(|m| m.id.clone()).collect()
    } else {
        picked
    }
}

/// Filters out models that cannot hold a normal text conversation: embeddings,
/// speech, image generation, moderation and reranking endpoints.
pub fn is_chat_model(provider_id: &str, remote: &RemoteModel) -> bool {
    let id = remote.id.to_ascii_lowercase();
    if id.trim().is_empty() {
        return false;
    }
    let banned = [
        "embedding",
        "embed-",
        "embed_",
        "whisper",
        "transcribe",
        "tts",
        "text-to-speech",
        "dall-e",
        "dalle",
        "moderation",
        "rerank",
        "guard",
        "safety",
        "stable-diffusion",
        "sdxl",
        "midjourney",
        "flux.1",
        "flux-schnell",
        "flux-dev",
        "image",
        "video",
        "audio",
        "realtime",
        "sora",
    ];
    if banned.iter().any(|needle| id.contains(needle)) {
        return false;
    }
    if provider_id == "openai" {
        let allowed = [
            "gpt-",
            "gpt5",
            "chatgpt",
            "o1",
            "o3",
            "o4",
            "codex",
            "computer-use",
        ];
        return allowed.iter().any(|prefix| id.starts_with(prefix));
    }
    if let Some(modalities) = remote
        .raw
        .pointer("/architecture/output_modalities")
        .and_then(|value| value.as_array())
    {
        let has_text = modalities.iter().any(|value| value.as_str() == Some("text"));
        if !has_text {
            return false;
        }
    }
    true
}

pub fn effort_is_valid(model: &Option<ModelInfo>, effort: &str) -> bool {
    match model {
        Some(model) => model.supports_effort && model.effort_levels.iter().any(|l| l == effort),
        None => false,
    }
}

pub fn default_effort(model: &Option<ModelInfo>) -> String {
    match model {
        Some(model) if model.supports_effort => {
            if model.effort_levels.iter().any(|l| l == "medium") {
                "medium".into()
            } else {
                model
                    .effort_levels
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "low".into())
            }
        }
        _ => "low".into(),
    }
}

pub fn find_model(models: &[ModelInfo], provider_id: &str, model_id: &str) -> Option<ModelInfo> {
    models
        .iter()
        .find(|m| m.provider_id == provider_id && m.id == model_id)
        .cloned()
}

pub fn model_supports_vision(provider_id: &str, model_id: &str) -> bool {
    let provider = ProviderInfo {
        id: provider_id.to_string(),
        name: "".into(),
        kind: if provider_id.starts_with("custom:") {
            "custom".into()
        } else {
            "builtin".into()
        },
        base_url: None,
        key_url: None,
        connected: false,
        model_count: 0,
    };
    normalize_model(&provider, RemoteModel::new(model_id), &HashMap::new()).supports_vision
}

pub fn parse_effort(provider_id: &str, model_id: &str, effort: &str) -> AppResult<()> {
    if !matches!(
        effort,
        "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "none" | "off"
    ) {
        return Err(crate::error::AppError::new(
            "invalid-effort",
            format!("Unknown effort level for {provider_id}/{model_id}: {effort}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(id: &str) -> ProviderInfo {
        ProviderInfo {
            id: id.into(),
            name: id.into(),
            kind: if id.starts_with("custom:") {
                "custom".into()
            } else {
                "builtin".into()
            },
            base_url: None,
            key_url: None,
            connected: true,
            model_count: 0,
        }
    }

    #[test]
    fn detects_effort_for_openai_reasoning_models() {
        let model = normalize_model(
            &provider("openai"),
            RemoteModel::new("gpt-5.2"),
            &HashMap::new(),
        );
        assert!(model.supports_effort);
        assert!(model.effort_levels.contains(&"minimal".to_string()));
    }

    #[test]
    fn fixed_low_when_effort_is_unsupported() {
        let model = normalize_model(
            &provider("groq"),
            RemoteModel::new("llama-3.3-70b-versatile"),
            &HashMap::new(),
        );
        assert!(!model.supports_effort);
        assert!(model.effort_levels.is_empty());
        assert_eq!(default_effort(&Some(model)), "low");
    }

    #[test]
    fn respects_manual_override_on_custom_models() {
        let mut overrides = HashMap::new();
        overrides.insert("custom:qwen/qwen3.5:qwen3.5".to_string(), true);
        let model = normalize_model(
            &provider("custom:qwen/qwen3.5"),
            RemoteModel::new("qwen3.5"),
            &overrides,
        );
        assert!(model.supports_effort);
        assert_eq!(model.effort_levels.len(), 3);
    }

    #[test]
    fn defaults_to_medium_when_supported_and_rejects_unknown_effort() {
        let model = normalize_model(
            &provider("anthropic"),
            RemoteModel::new("claude-sonnet-4-5"),
            &HashMap::new(),
        );
        assert!(model.supports_effort);
        assert_eq!(default_effort(&Some(model.clone())), "medium");
        assert!(parse_effort("anthropic", &model.id, "medium").is_ok());
        assert!(parse_effort("anthropic", &model.id, "xhigh").is_ok());
        assert!(parse_effort("anthropic", &model.id, "turbo").is_err());
    }

    #[test]
    fn unknown_custom_models_have_effort_off_by_default() {
        let model = normalize_model(
            &provider("custom:qwen"),
            RemoteModel::new("qwen3-local"),
            &HashMap::new(),
        );
        assert!(!model.supports_effort);
        assert!(model.effort_levels.is_empty());
        let mut overrides = HashMap::new();
        overrides.insert("custom:qwen:qwen3-local".to_string(), false);
        let disabled = normalize_model(
            &provider("custom:qwen"),
            RemoteModel::new("qwen3-local"),
            &overrides,
        );
        assert!(!disabled.supports_effort);
    }

    #[test]
    fn openrouter_metadata_enables_reasoning() {
        let raw = serde_json::json!({
            "supported_parameters": ["tools", "reasoning"],
            "architecture": { "input_modalities": ["text", "image"] }
        });
        let mut remote = RemoteModel::new("some/reasoner");
        remote.raw = raw;
        let model = normalize_model(&provider("openrouter"), remote, &HashMap::new());
        assert!(model.supports_effort);
        assert!(model.supports_vision);
    }
}
