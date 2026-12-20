use crate::error::{AppError, AppResult};
use crate::providers::models::RemoteModel;
use crate::providers::sse::read_sse;
use crate::providers::*;
use crate::types::Usage;
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub struct GeminiAdapter;

#[async_trait]
impl ProviderAdapter for GeminiAdapter {
    async fn list_models(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
    ) -> AppResult<Vec<RemoteModel>> {
        let mut models = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..10 {
            let mut url = format!(
                "{}?pageSize=1000",
                model_url(&config.base_url).trim_end_matches('/')
            );
            if let Some(token) = &page_token {
                url.push_str(&format!("&pageToken={token}"));
            }
            let response = client
                .get(&url)
                .header("x-goog-api-key", &config.api_key)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(AppError::net)?;
            if !response.status().is_success() {
                let (status, body) = read_error_body(response).await;
                return Err(api_error(status, &body, &config.name));
            }
            let value: Value = response.json().await.map_err(AppError::net)?;
            if let Some(items) = value.get("models").and_then(|v| v.as_array()) {
                for item in items {
                    let raw_name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    if raw_name.is_empty() {
                        continue;
                    }
                    let supports_generate = item
                        .get("supportedGenerationMethods")
                        .and_then(|v| v.as_array())
                        .map(|methods| {
                            methods
                                .iter()
                                .any(|m| m.as_str() == Some("generateContent"))
                        })
                        .unwrap_or(true);
                    if !supports_generate {
                        continue;
                    }
                    let id = raw_name.trim_start_matches("models/").to_string();
                    let mut remote = RemoteModel::new(id);
                    remote.name = item
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    remote.context = item
                        .get("inputTokenLimit")
                        .and_then(|v| v.as_u64());
                    remote.raw = item.clone();
                    models.push(remote);
                }
            }
            page_token = value
                .get("nextPageToken")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            if page_token.is_none() {
                break;
            }
        }
        Ok(models)
    }

    async fn stream_chat(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        request: ChatRequest,
        tx: mpsc::UnboundedSender<ProviderEvent>,
        cancel: CancellationToken,
    ) -> AppResult<()> {
        let model = request.model.trim_start_matches("models/");
        let body = gemini_request_body(&request);

        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            config.base_url.trim_end_matches('/'),
            model
        );
        let headers = vec![("x-goog-api-key", config.api_key.clone())];
        let response = send_with_retry(client, config, &url, &headers, &body, &cancel).await?;

        let mut usage: Option<Usage> = None;
        let mut finish = "stop".to_string();
        let mut stream_error: Option<AppError> = None;
        let mut saw_any = false;

        read_sse(response, &cancel, |event| {
            if event.data.trim().is_empty() {
                return Ok(());
            }
            let value: Value = match serde_json::from_str(&event.data) {
                Ok(value) => value,
                Err(_) => return Ok(()),
            };
            saw_any = true;
            apply_gemini_event(
                &value,
                &tx,
                &mut usage,
                &mut finish,
                &mut stream_error,
            );
            Ok(())
        })
        .await?;

        if let Some(err) = stream_error {
            return Err(err);
        }
        if !saw_any {
            return Err(AppError::new(
                "stream-empty",
                "Google closed the stream without sending a response.",
            ));
        }
        if let Some(usage) = usage {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(finish));
        Ok(())
    }
}

fn apply_gemini_event(
    value: &Value,
    tx: &mpsc::UnboundedSender<ProviderEvent>,
    usage: &mut Option<Usage>,
    finish: &mut String,
    stream_error: &mut Option<AppError>,
) {
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Google reported an error mid-stream.");
        *stream_error = Some(
            AppError::new("stream-error", message.to_string())
                .with_detail(error.to_string().chars().take(800).collect::<String>()),
        );
        return;
    }
    if let Some(feedback) = value.get("promptFeedback") {
        if let Some(reason) = feedback.get("blockReason").and_then(|v| v.as_str()) {
            *stream_error = Some(
                AppError::new("blocked", "Google blocked this request.")
                    .with_detail(reason.to_string()),
            );
            return;
        }
    }
    if let Some(usage_value) = value.get("usageMetadata") {
        let input = usage_value
            .get("promptTokenCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output = usage_value
            .get("candidatesTokenCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            + usage_value
                .get("thoughtsTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        *usage = Some(Usage {
            input_tokens: input,
            output_tokens: output,
            context_window: None,
        });
    }
    let Some(candidate) = value
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|v| v.first())
    else {
        return;
    };
    if let Some(reason) = candidate.get("finishReason").and_then(|v| v.as_str()) {
        *finish = reason.to_string();
    }
    if let Some(parts) = candidate.pointer("/content/parts").and_then(|v| v.as_array()) {
        for part in parts {
            if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                if !text.is_empty() {
                    if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                        let _ = tx.send(ProviderEvent::Reasoning(text.to_string()));
                    } else {
                        let _ = tx.send(ProviderEvent::Text(text.to_string()));
                    }
                }
            }
            if let Some(call) = part.get("functionCall") {
                let name = call
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let arguments = call
                    .get("args")
                    .filter(|value| !value.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let _ = tx.send(ProviderEvent::ToolCall(ToolCall {
                    id: format!("gemini_{}", uuid::Uuid::new_v4().simple()),
                    name,
                    arguments,
                }));
            }
        }
    }
}

fn gemini_thinking_config(model: &str, effort: &str) -> Value {
    if model.starts_with("gemini-3") {
        let level = match effort {
            "none" | "minimal" | "low" => "low",
            _ => "high",
        };
        json!({ "thinkingLevel": level, "includeThoughts": effort != "none" })
    } else {
        let budget = match effort {
            "none" => 0,
            "minimal" => 512,
            "low" => 2048,
            "medium" => 8192,
            "high" => 24576,
            "xhigh" | "max" => 32768,
            _ => 8192,
        };
        json!({ "thinkingBudget": budget, "includeThoughts": budget > 0 })
    }
}

fn gemini_request_body(request: &ChatRequest) -> Value {
    let model = request.model.trim_start_matches("models/");
    let mut body = json!({
        "contents": gemini_messages(request),
        "systemInstruction": { "parts": [{ "text": request.system }] },
    });
    if !request.tools.is_empty() {
        body["tools"] = json!([{
            "functionDeclarations": request.tools.iter().map(|tool| json!({
                "name": tool.name,
                "description": tool.description,
                "parameters": tool.parameters,
            })).collect::<Vec<_>>()
        }]);
        body["toolConfig"] = json!({ "functionCallingConfig": { "mode": "AUTO" } });
    }
    if let Some(effort) = effective_effort(request) {
        body["generationConfig"] = json!({
            "thinkingConfig": gemini_thinking_config(model, &effort)
        });
    }
    body
}

fn gemini_messages(request: &ChatRequest) -> Value {
    let mut contents = Vec::new();
    for message in &request.messages {
        let mut parts: Vec<Value> = Vec::new();
        match message.role {
            ChatRole::User => {
                for part in &message.parts {
                    match part {
                        ChatPart::Text(text) => {
                            if !text.is_empty() {
                                parts.push(json!({ "text": text }));
                            }
                        }
                        ChatPart::Image { mime, data } => {
                            parts.push(json!({
                                "inlineData": { "mimeType": mime, "data": data }
                            }));
                        }
                        ChatPart::ToolResult {
                            name,
                            content,
                            is_error,
                            ..
                        } => {
                            parts.push(json!({
                                "functionResponse": {
                                    "name": name,
                                    "response": {
                                        "result": content,
                                        "is_error": is_error,
                                    }
                                }
                            }));
                        }
                        _ => {}
                    }
                }
                if !parts.is_empty() {
                    contents.push(json!({ "role": "user", "parts": parts }));
                }
            }
            ChatRole::Assistant => {
                for part in &message.parts {
                    match part {
                        ChatPart::Text(text) => {
                            if !text.is_empty() {
                                parts.push(json!({ "text": text }));
                            }
                        }
                        ChatPart::ToolCall(call) => {
                            parts.push(json!({
                                "functionCall": { "name": call.name, "args": call.arguments }
                            }));
                        }
                        _ => {}
                    }
                }
                if !parts.is_empty() {
                    contents.push(json!({ "role": "model", "parts": parts }));
                }
            }
        }
    }
    Value::Array(contents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::sse::{SseDecoder, SseEvent};
    use crate::providers::{ChatMessage, ChatPart, ChatRole, ToolDefinition};

    struct Parsed {
        events: Vec<ProviderEvent>,
        usage: Option<Usage>,
        finish: String,
        error: Option<AppError>,
    }

    fn parse_fixture(fixture: &str, chunk_size: usize) -> Parsed {
        let mut decoder = SseDecoder::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut usage: Option<Usage> = None;
        let mut finish = "stop".to_string();
        let mut stream_error = None;
        let mut handle = |event: SseEvent| {
            if event.data.trim().is_empty() {
                return;
            }
            let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
                return;
            };
            apply_gemini_event(&value, &tx, &mut usage, &mut finish, &mut stream_error);
        };
        for chunk in fixture.as_bytes().chunks(chunk_size.max(1)) {
            for event in decoder.feed(chunk) {
                handle(event);
            }
        }
        for event in decoder.finish() {
            handle(event);
        }
        if let Some(usage) = usage.clone() {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(finish.clone()));
        drop(tx);
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        Parsed {
            events,
            usage,
            finish,
            error: stream_error,
        }
    }

    #[test]
    fn parses_recorded_gemini_fixture_with_thoughts_tools_and_unexpected_fields() {
        let parsed = parse_fixture(include_str!("fixtures/gemini_sse.txt"), 5);
        assert!(parsed.error.is_none());
        let text: String = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Hola 世界 amigo");
        let reasoning: String = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Reasoning(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reasoning, "pondering");
        let calls: Vec<&ToolCall> = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "write_file");
        assert_eq!(calls[0].arguments["path"], "a.txt");
        assert!(calls[0].id.starts_with("gemini_"));
        let usage = parsed.usage.expect("usage");
        assert_eq!(usage.input_tokens, 11);
        assert_eq!(usage.output_tokens, 9);
        assert_eq!(parsed.finish, "STOP");
        assert!(parsed
            .events
            .iter()
            .any(|event| matches!(event, ProviderEvent::Finish(reason) if reason == "STOP")));
    }

    #[test]
    fn gemini_stream_without_usage_emits_no_usage_and_handles_errors() {
        let plain = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]},\"finishReason\":\"STOP\"}]}\n\n"
        );
        let parsed = parse_fixture(plain, 8);
        assert!(parsed.error.is_none());
        assert!(parsed.usage.is_none());
        assert!(!parsed
            .events
            .iter()
            .any(|event| matches!(event, ProviderEvent::Usage(_))));

        let error = concat!(
            "data: {\"error\":{\"code\":429,\"message\":\"Quota exceeded\"}}\n\n"
        );
        let parsed = parse_fixture(error, 8);
        let err = parsed.error.expect("stream error");
        assert_eq!(err.code, "stream-error");
        assert_eq!(err.message, "Quota exceeded");

        let blocked = concat!(
            "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\n\n"
        );
        let parsed = parse_fixture(blocked, 8);
        let err = parsed.error.expect("blocked error");
        assert_eq!(err.code, "blocked");
        assert_eq!(err.detail.as_deref(), Some("SAFETY"));
    }

    #[test]
    fn gemini_function_call_without_name_or_args_is_safe() {
        let fixture = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"args\":{\"x\":1}}},{\"functionCall\":{\"name\":\"list_dir\"}},{\"functionCall\":{\"name\":\"read_file\",\"args\":null}}]}}]}\n\n"
        );
        let parsed = parse_fixture(fixture, 64);
        let calls: Vec<&ToolCall> = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "list_dir");
        assert_eq!(calls[0].arguments, json!({}));
        assert_eq!(calls[1].name, "read_file");
        assert_eq!(calls[1].arguments, json!({}));
    }

    fn request(model: &str, effort: Option<&str>) -> ChatRequest {
        ChatRequest {
            model: model.into(),
            system: "sys".into(),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                parts: vec![ChatPart::Text("hi".into())],
            }],
            tools: vec![ToolDefinition {
                name: "read_file".into(),
                description: "Read a file".into(),
                parameters: json!({"type":"object","properties":{"path":{"type":"string"}}}),
            }],
            effort: effort.map(ToString::to_string),
            max_tokens: 4096,
        }
    }

    #[test]
    fn maps_effort_to_gemini_thinking_config() {
        assert!(gemini_request_body(&request("gemini-2.5-pro", None))
            .get("generationConfig")
            .is_none());
        assert!(gemini_request_body(&request("gemini-2.5-pro", Some("off")))
            .get("generationConfig")
            .is_none());

        for (effort, budget, include) in [
            ("none", 0, false),
            ("minimal", 512, true),
            ("low", 2048, true),
            ("medium", 8192, true),
            ("high", 24576, true),
            ("xhigh", 32768, true),
            ("max", 32768, true),
        ] {
            let body = gemini_request_body(&request("models/gemini-2.5-pro", Some(effort)));
            let config = &body["generationConfig"]["thinkingConfig"];
            assert_eq!(config["thinkingBudget"], budget, "{effort}");
            assert_eq!(config["includeThoughts"], include, "{effort}");
            assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "read_file");
        }

        for (effort, level, include) in [
            ("none", "low", false),
            ("minimal", "low", true),
            ("low", "low", true),
            ("medium", "high", true),
            ("high", "high", true),
            ("max", "high", true),
        ] {
            let body = gemini_request_body(&request("gemini-3-pro-preview", Some(effort)));
            let config = &body["generationConfig"]["thinkingConfig"];
            assert_eq!(config["thinkingLevel"], level, "{effort}");
            assert_eq!(config["includeThoughts"], include, "{effort}");
            assert!(config.get("thinkingBudget").is_none());
        }
    }
}
