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
        let mut body = json!({
            "contents": gemini_messages(&request),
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
        if let Some(effort) = effective_effort(&request) {
            let thinking = if model.starts_with("gemini-3") {
                let level = match effort.as_str() {
                    "minimal" | "low" => "low",
                    _ => "high",
                };
                json!({ "thinkingLevel": level, "includeThoughts": true })
            } else {
                let budget = match effort.as_str() {
                    "minimal" => 512,
                    "low" => 2048,
                    "medium" => 8192,
                    "high" => 24576,
                    _ => 8192,
                };
                json!({ "thinkingBudget": budget, "includeThoughts": true })
            };
            body["generationConfig"] = json!({ "thinkingConfig": thinking });
        }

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
            if let Some(error) = value.get("error") {
                let message = error
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Google reported an error mid-stream.");
                stream_error = Some(
                    AppError::new("stream-error", message.to_string())
                        .with_detail(error.to_string().chars().take(800).collect::<String>()),
                );
                return Ok(());
            }
            if let Some(feedback) = value.get("promptFeedback") {
                if let Some(reason) = feedback.get("blockReason").and_then(|v| v.as_str()) {
                    stream_error = Some(
                        AppError::new("blocked", "Google blocked this request.")
                            .with_detail(reason.to_string()),
                    );
                    return Ok(());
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
                usage = Some(Usage {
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
                return Ok(());
            };
            if let Some(reason) = candidate.get("finishReason").and_then(|v| v.as_str()) {
                finish = reason.to_string();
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
                        let arguments = call.get("args").cloned().unwrap_or_else(|| json!({}));
                        let _ = tx.send(ProviderEvent::ToolCall(ToolCall {
                            id: format!("gemini_{}", uuid::Uuid::new_v4().simple()),
                            name,
                            arguments,
                        }));
                    }
                }
            }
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
