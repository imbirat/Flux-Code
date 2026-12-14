use crate::error::{AppError, AppResult};
use crate::providers::models::RemoteModel;
use crate::providers::sse::read_sse;
use crate::providers::*;
use crate::types::Usage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub struct OpenAiAdapter;

#[async_trait]
impl ProviderAdapter for OpenAiAdapter {
    async fn list_models(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
    ) -> AppResult<Vec<RemoteModel>> {
        let mut request = client
            .get(model_url(&config.base_url))
            .header("Accept", "application/json");
        if !config.api_key.trim().is_empty() {
            request = request.bearer_auth(&config.api_key);
        }
        if config.api == ApiKind::OpenRouter {
            request = request
                .header("HTTP-Referer", "https://github.com/flux-code/flux")
                .header("X-Title", "Flux Code");
        }
        let response = request.send().await.map_err(AppError::net)?;
        if !response.status().is_success() {
            let (status, body) = read_error_body(response).await;
            return Err(api_error(status, &body, &config.name));
        }
        let value: Value = response.json().await.map_err(AppError::net)?;
        let Some(items) = value.get("data").and_then(|v| v.as_array()) else {
            return Err(AppError::new(
                "model-list",
                format!("{} returned an unexpected model list.", config.name),
            )
            .with_detail(value.to_string().chars().take(600).collect::<String>()));
        };
        let mut models = Vec::new();
        for item in items {
            let Some(id) = item
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| item.get("name").and_then(|v| v.as_str()))
            else {
                continue;
            };
            let mut remote = RemoteModel::new(id);
            remote.name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            remote.context = ["context_length", "context_window", "max_context_window"]
                .iter()
                .find_map(|key| item.get(*key).and_then(|v| v.as_u64()));
            remote.raw = item.clone();
            models.push(remote);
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
        let mut body = json!({
            "model": request.model,
            "messages": openai_messages(&request),
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": tool.name,
                                "description": tool.description,
                                "parameters": tool.parameters,
                            }
                        })
                    })
                    .collect(),
            );
            body["tool_choice"] = json!("auto");
        }
        if let Some(effort) = effective_effort(&request) {
            if config.api == ApiKind::OpenRouter {
                body["reasoning"] = json!({ "effort": effort });
            } else {
                body["reasoning_effort"] = json!(effort);
            }
        }

        let mut headers: Vec<(&str, String)> = Vec::new();
        if !config.api_key.trim().is_empty() {
            headers.push(("Authorization", format!("Bearer {}", config.api_key)));
        }
        if config.api == ApiKind::OpenRouter {
            headers.push(("HTTP-Referer", "https://github.com/flux-code/flux".into()));
            headers.push(("X-Title", "Flux Code".into()));
        }

        let url = format!(
            "{}/chat/completions",
            config.base_url.trim_end_matches('/')
        );
        let response = send_with_retry(client, config, &url, &headers, &body, &cancel).await?;

        let mut tool_calls: BTreeMap<usize, PartialToolCall> = BTreeMap::new();
        let mut usage: Option<Usage> = None;
        let mut finish_reason: Option<String> = None;
        let mut stream_error: Option<AppError> = None;
        let mut saw_any = false;

        read_sse(response, &cancel, |event| {
            if event.data == "[DONE]" || event.data.trim().is_empty() {
                return Ok(());
            }
            let chunk: Value = match serde_json::from_str(&event.data) {
                Ok(value) => value,
                Err(_) => return Ok(()),
            };
            saw_any = true;
            if let Some(error) = chunk.get("error") {
                let message = error
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("The provider sent an error mid-stream.");
                stream_error = Some(
                    AppError::new("stream-error", message.to_string())
                        .with_detail(error.to_string().chars().take(800).collect::<String>()),
                );
                return Ok(());
            }
            if let Some(usage_value) = chunk.get("usage").filter(|v| !v.is_null()) {
                let input = usage_value
                    .get("prompt_tokens")
                    .or_else(|| usage_value.get("input_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let output = usage_value
                    .get("completion_tokens")
                    .or_else(|| usage_value.get("output_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                usage = Some(Usage {
                    input_tokens: input,
                    output_tokens: output,
                    context_window: None,
                });
            }
            let Some(choice) = chunk
                .get("choices")
                .and_then(|v| v.as_array())
                .and_then(|v| v.first())
            else {
                return Ok(());
            };
            if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                finish_reason = Some(reason.to_string());
            }
            let Some(delta) = choice.get("delta") else {
                return Ok(());
            };
            if let Some(content) = delta.get("content") {
                match content {
                    Value::String(text) if !text.is_empty() => {
                        let _ = tx.send(ProviderEvent::Text(text.clone()));
                    }
                    Value::Array(parts) => {
                        for part in parts {
                            if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                                if !text.is_empty() {
                                    let _ = tx.send(ProviderEvent::Text(text.to_string()));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            for key in ["reasoning_content", "reasoning", "thinking"] {
                if let Some(text) = delta.get(key).and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        let _ = tx.send(ProviderEvent::Reasoning(text.to_string()));
                    }
                }
            }
            if let Some(details) = delta.get("reasoning_details").and_then(|v| v.as_array()) {
                for detail in details {
                    if let Some(text) = detail.get("text").and_then(|v| v.as_str()) {
                        if !text.is_empty() {
                            let _ = tx.send(ProviderEvent::Reasoning(text.to_string()));
                        }
                    }
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                for (position, call) in calls.iter().enumerate() {
                    let index = call
                        .get("index")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .unwrap_or(position);
                    let entry = tool_calls.entry(index).or_default();
                    if let Some(id) = call.get("id").and_then(|v| v.as_str()) {
                        entry.id = Some(id.to_string());
                    }
                    if let Some(function) = call.get("function") {
                        if let Some(name) = function.get("name").and_then(|v| v.as_str()) {
                            entry.name = Some(name.to_string());
                        }
                        if let Some(args) = function.get("arguments") {
                            match args {
                                Value::String(text) => entry.arguments.push_str(text),
                                Value::Null => {}
                                other => entry.arguments.push_str(&other.to_string()),
                            }
                        }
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
                format!("{} closed the stream without sending a response.", config.name),
            ));
        }

        for partial in tool_calls.into_values() {
            let name = partial.name.unwrap_or_default();
            if name.is_empty() {
                return Err(AppError::new(
                    "model-response",
                    "The model sent a tool call with no name.",
                ));
            }
            let arguments: Value = if partial.arguments.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&partial.arguments).map_err(|err| {
                    AppError::new(
                        "model-response",
                        "The model sent a tool call with invalid arguments.",
                    )
                    .with_detail(format!("{err}\n{}", partial.arguments.chars().take(800).collect::<String>()))
                })?
            };
            let _ = tx.send(ProviderEvent::ToolCall(ToolCall {
                id: partial
                    .id
                    .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
                name,
                arguments,
            }));
        }
        if let Some(usage) = usage {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(finish_reason.unwrap_or_else(|| "stop".into())));
        Ok(())
    }
}

#[derive(Default)]
struct PartialToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

fn openai_messages(request: &ChatRequest) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for message in &request.messages {
        match message.role {
            ChatRole::Assistant => {
                let mut text = String::new();
                let mut tool_calls = Vec::new();
                for part in &message.parts {
                    match part {
                        ChatPart::Text(value) => text.push_str(value),
                        ChatPart::ToolCall(call) => tool_calls.push(json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments.to_string(),
                            }
                        })),
                        _ => {}
                    }
                }
                let mut json_message = json!({ "role": "assistant" });
                if !text.is_empty() {
                    json_message["content"] = json!(text);
                } else {
                    json_message["content"] = Value::Null;
                }
                if !tool_calls.is_empty() {
                    json_message["tool_calls"] = Value::Array(tool_calls);
                }
                messages.push(json_message);
            }
            ChatRole::User => {
                let mut text = String::new();
                let mut images = Vec::new();
                let mut tool_results = Vec::new();
                for part in &message.parts {
                    match part {
                        ChatPart::Text(value) => text.push_str(value),
                        ChatPart::Image { mime, data } => images.push(json!({
                            "type": "image_url",
                            "image_url": { "url": format!("data:{mime};base64,{data}") }
                        })),
                        ChatPart::ToolResult {
                            tool_call_id,
                            content,
                            ..
                        } => {
                            tool_results.push(json!({
                                "role": "tool",
                                "tool_call_id": tool_call_id,
                                "content": content,
                            }));
                        }
                        _ => {}
                    }
                }
                messages.extend(tool_results);
                if !images.is_empty() {
                    let mut content = Vec::new();
                    if !text.is_empty() {
                        content.push(json!({ "type": "text", "text": text }));
                    }
                    content.extend(images);
                    messages.push(json!({ "role": "user", "content": content }));
                } else if !text.is_empty() {
                    messages.push(json!({ "role": "user", "content": text }));
                }
            }
        }
    }
    Value::Array(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ChatMessage, ChatPart, ChatRole};

    #[test]
    fn converts_tool_results_to_tool_role_messages() {
        let request = ChatRequest {
            model: "m".into(),
            system: "s".into(),
            messages: vec![
                ChatMessage {
                    role: ChatRole::Assistant,
                    parts: vec![ChatPart::ToolCall(ToolCall {
                        id: "call_1".into(),
                        name: "read_file".into(),
                        arguments: json!({"path":"a.txt"}),
                    })],
                },
                ChatMessage {
                    role: ChatRole::User,
                    parts: vec![ChatPart::ToolResult {
                        tool_call_id: "call_1".into(),
                        name: "read_file".into(),
                        content: "ok".into(),
                        is_error: false,
                    }],
                },
            ],
            tools: vec![],
            effort: None,
            max_tokens: 1000,
        };
        let messages = openai_messages(&request);
        let array = messages.as_array().unwrap();
        assert_eq!(array[2]["role"], "tool");
        assert_eq!(array[2]["tool_call_id"], "call_1");
    }
}
