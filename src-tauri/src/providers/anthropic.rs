use crate::error::{AppError, AppResult};
use crate::providers::models::RemoteModel;
use crate::providers::sse::{read_sse, SseEvent};
use crate::providers::*;
use crate::types::Usage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub struct AnthropicAdapter;

#[async_trait]
impl ProviderAdapter for AnthropicAdapter {
    async fn list_models(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
    ) -> AppResult<Vec<RemoteModel>> {
        let mut models = Vec::new();
        let mut after_id: Option<String> = None;
        for _ in 0..10 {
            let mut url = format!(
                "{}?limit=1000",
                model_url(&config.base_url).trim_end_matches('/')
            );
            if let Some(after) = &after_id {
                url.push_str(&format!("&after_id={after}"));
            }
            let response = client
                .get(&url)
                .header("x-api-key", &config.api_key)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(AppError::net)?;
            if !response.status().is_success() {
                let (status, body) = read_error_body(response).await;
                return Err(api_error(status, &body, &config.name));
            }
            let value: Value = response.json().await.map_err(AppError::net)?;
            if let Some(items) = value.get("data").and_then(|v| v.as_array()) {
                for item in items {
                    let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let mut remote = RemoteModel::new(id);
                    remote.name = item
                        .get("display_name")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    remote.context = item
                        .get("context_window")
                        .and_then(|v| v.as_u64())
                        .or(Some(200_000));
                    remote.raw = item.clone();
                    models.push(remote);
                }
            }
            let has_more = value
                .get("has_more")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !has_more {
                break;
            }
            let next = value
                .get("last_id")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            if next.is_none() || next == after_id {
                break;
            }
            after_id = next;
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
        let body = anthropic_request_body(&request);

        let url = format!("{}/messages", config.base_url.trim_end_matches('/'));
        let headers = vec![
            ("x-api-key", config.api_key.clone()),
            ("anthropic-version", ANTHROPIC_VERSION.to_string()),
        ];
        let response = send_with_retry(client, config, &url, &headers, &body, &cancel).await?;

        let mut blocks: BTreeMap<u64, BlockAccum> = BTreeMap::new();
        let mut usage = Usage {
            input_tokens: 0,
            output_tokens: 0,
            context_window: None,
        };
        let mut saw_usage = false;
        let mut finish = "stop".to_string();
        let mut stream_error: Option<AppError> = None;
        let mut saw_any = false;

        read_sse(response, &cancel, |event| {
            saw_any = true;
            process_event(
                event,
                &tx,
                &mut blocks,
                &mut usage,
                &mut saw_usage,
                &mut finish,
                &mut stream_error,
            )
        })
        .await?;

        if let Some(err) = stream_error {
            return Err(err);
        }
        if !saw_any {
            return Err(AppError::new(
                "stream-empty",
                "Anthropic closed the stream without sending a response.",
            ));
        }
        if saw_usage {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(finish));
        Ok(())
    }
}

fn process_event(
    event: SseEvent,
    tx: &mpsc::UnboundedSender<ProviderEvent>,
    blocks: &mut BTreeMap<u64, BlockAccum>,
    usage: &mut Usage,
    saw_usage: &mut bool,
    finish: &mut String,
    stream_error: &mut Option<AppError>,
) -> AppResult<()> {
    let kind = event.event.as_deref().unwrap_or("");
    if kind == "ping" || event.data.trim().is_empty() {
        return Ok(());
    }
    let value: Value = match serde_json::from_str(&event.data) {
        Ok(value) => value,
        Err(_) => return Ok(()),
    };
    match kind {
        "message_start" => {
            if let Some(usage_value) = value.pointer("/message/usage") {
                usage.input_tokens = usage_value
                    .get("input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0)
                    + usage_value
                        .get("cache_read_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0)
                    + usage_value
                        .get("cache_creation_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                *saw_usage = true;
            }
        }
        "content_block_start" => {
            let index = value
                .get("index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let block = value.get("content_block").cloned().unwrap_or(Value::Null);
            let block_type = block
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mut accum = BlockAccum {
                kind: block_type.clone(),
                ..Default::default()
            };
            if block_type == "tool_use" {
                accum.id = block
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
                accum.name = block
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
                if let Some(input) = block.get("input").filter(|v| !v.is_null()) {
                    if input.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                        accum.arguments = input.to_string();
                    }
                }
            }
            if block_type == "text" {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        let _ = tx.send(ProviderEvent::Text(text.to_string()));
                    }
                }
            }
            if block_type == "thinking" {
                if let Some(text) = block.get("thinking").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        let _ = tx.send(ProviderEvent::Reasoning(text.to_string()));
                    }
                }
            }
            blocks.insert(index, accum);
        }
        "content_block_delta" => {
            let index = value
                .get("index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let delta = value.get("delta").cloned().unwrap_or(Value::Null);
            let delta_type = delta
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match delta_type {
                "text_delta" => {
                    if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                        if !text.is_empty() {
                            let _ = tx.send(ProviderEvent::Text(text.to_string()));
                        }
                    }
                }
                "thinking_delta" => {
                    if let Some(text) = delta.get("thinking").and_then(|v| v.as_str()) {
                        if !text.is_empty() {
                            let _ = tx.send(ProviderEvent::Reasoning(text.to_string()));
                        }
                    }
                }
                "input_json_delta" => {
                    if let Some(part) = delta.get("partial_json").and_then(|v| v.as_str()) {
                        if let Some(accum) = blocks.get_mut(&index) {
                            accum.arguments.push_str(part);
                        }
                    }
                }
                _ => {}
            }
        }
        "content_block_stop" => {
            let index = value
                .get("index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            if let Some(accum) = blocks.remove(&index) {
                if accum.kind == "tool_use" {
                    let name = accum.name.unwrap_or_default();
                    if name.is_empty() {
                        *stream_error = Some(AppError::new(
                            "model-response",
                            "Anthropic sent a tool call with no name.",
                        ));
                        return Ok(());
                    }
                    let arguments: Value = if accum.arguments.trim().is_empty() {
                        json!({})
                    } else {
                        match serde_json::from_str(&accum.arguments) {
                            Ok(value) => value,
                            Err(err) => {
                                *stream_error = Some(AppError::new(
                                    "model-response",
                                    "Anthropic sent a tool call with invalid arguments.",
                                )
                                .with_detail(format!(
                                    "{err}\n{}",
                                    accum.arguments.chars().take(800).collect::<String>()
                                )));
                                return Ok(());
                            }
                        }
                    };
                    let _ = tx.send(ProviderEvent::ToolCall(ToolCall {
                        id: accum
                            .id
                            .unwrap_or_else(|| format!("toolu_{}", uuid::Uuid::new_v4().simple())),
                        name,
                        arguments,
                    }));
                }
            }
        }
        "message_delta" => {
            if let Some(usage_value) = value.get("usage") {
                usage.output_tokens = usage_value
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(usage.output_tokens);
                *saw_usage = true;
            }
            if let Some(reason) = value.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
                *finish = reason.to_string();
            }
        }
        "error" => {
            let message = value
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("Anthropic reported an error mid-stream.");
            *stream_error = Some(
                AppError::new("stream-error", message.to_string())
                    .with_detail(value.to_string().chars().take(800).collect::<String>()),
            );
        }
        _ => {}
    }
    Ok(())
}

#[derive(Default)]
struct BlockAccum {
    kind: String,
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

fn anthropic_thinking_budget(effort: Option<&str>) -> Option<u32> {
    match effort? {
        "minimal" => Some(1024),
        "low" => Some(4096),
        "medium" => Some(8192),
        "high" => Some(16384),
        "xhigh" => Some(24576),
        "max" => Some(32768),
        _ => None,
    }
}

fn anthropic_request_body(request: &ChatRequest) -> Value {
    let effort = effective_effort(request);
    let budget = anthropic_thinking_budget(effort.as_deref());
    let max_tokens = budget
        .map(|budget| (budget + 16384).max(32000))
        .unwrap_or(8192);
    let mut body = json!({
        "model": request.model,
        "max_tokens": max_tokens,
        "system": request.system,
        "messages": anthropic_messages(request),
        "stream": true,
    });
    if let Some(budget) = budget {
        body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
    }
    if !request.tools.is_empty() {
        body["tools"] = Value::Array(
            request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "input_schema": tool.parameters,
                    })
                })
                .collect(),
        );
        body["tool_choice"] = json!({ "type": "auto" });
    }
    body
}

fn anthropic_messages(request: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    for message in &request.messages {
        let mut content: Vec<Value> = Vec::new();
        match message.role {
            ChatRole::User => {
                for part in &message.parts {
                    match part {
                        ChatPart::ToolResult {
                            tool_call_id,
                            content: result,
                            is_error,
                            ..
                        } => content.push(json!({
                            "type": "tool_result",
                            "tool_use_id": tool_call_id,
                            "content": result,
                            "is_error": is_error,
                        })),
                        ChatPart::Text(text) => {
                            if !text.is_empty() {
                                content.push(json!({ "type": "text", "text": text }));
                            }
                        }
                        ChatPart::Image { mime, data } => content.push(json!({
                            "type": "image",
                            "source": { "type": "base64", "media_type": mime, "data": data }
                        })),
                        _ => {}
                    }
                }
                if !content.is_empty() {
                    messages.push(json!({ "role": "user", "content": content }));
                }
            }
            ChatRole::Assistant => {
                for part in &message.parts {
                    match part {
                        ChatPart::Text(text) => {
                            if !text.is_empty() {
                                content.push(json!({ "type": "text", "text": text }));
                            }
                        }
                        ChatPart::ToolCall(call) => content.push(json!({
                            "type": "tool_use",
                            "id": call.id,
                            "name": call.name,
                            "input": call.arguments,
                        })),
                        _ => {}
                    }
                }
                if !content.is_empty() {
                    messages.push(json!({ "role": "assistant", "content": content }));
                }
            }
        }
    }
    Value::Array(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::sse::SseDecoder;
    use crate::providers::{ChatMessage, ChatPart, ChatRole, ToolDefinition};

    struct Parsed {
        events: Vec<ProviderEvent>,
        usage_seen: bool,
        finish: String,
        error: Option<AppError>,
    }

    fn parse_fixture(fixture: &str, chunk_size: usize) -> Parsed {
        let mut decoder = SseDecoder::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut blocks: BTreeMap<u64, BlockAccum> = BTreeMap::new();
        let mut usage = Usage {
            input_tokens: 0,
            output_tokens: 0,
            context_window: None,
        };
        let mut saw_usage = false;
        let mut finish = "stop".to_string();
        let mut stream_error = None;
        let mut handle = |event: SseEvent| {
            process_event(
                event,
                &tx,
                &mut blocks,
                &mut usage,
                &mut saw_usage,
                &mut finish,
                &mut stream_error,
            )
            .unwrap();
        };
        for chunk in fixture.as_bytes().chunks(chunk_size.max(1)) {
            for event in decoder.feed(chunk) {
                handle(event);
            }
        }
        for event in decoder.finish() {
            handle(event);
        }
        if saw_usage {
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
            usage_seen: saw_usage,
            finish,
            error: stream_error,
        }
    }

    #[test]
    fn parses_recorded_anthropic_fixture_with_tools_and_utf8_boundaries() {
        let parsed = parse_fixture(include_str!("fixtures/anthropic_sse.txt"), 7);
        assert!(parsed.error.is_none());
        let text: String = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Hello 世界 🌍");
        let reasoning: String = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Reasoning(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reasoning, "secret plan");
        let calls: Vec<&ToolCall> = parsed
            .events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "toolu_1");
        assert_eq!(calls[0].name, "read_file");
        assert_eq!(calls[0].arguments["path"], "a.txt");
        assert!(parsed.usage_seen);
        assert!(parsed.events.iter().any(|event| matches!(
            event,
            ProviderEvent::Usage(usage)
                if usage.input_tokens == 15 && usage.output_tokens == 9
        )));
        assert_eq!(parsed.finish, "tool_use");
        assert!(parsed
            .events
            .iter()
            .any(|event| matches!(event, ProviderEvent::Finish(reason) if reason == "tool_use")));
    }

    #[test]
    fn anthropic_stream_without_usage_or_with_empty_content_does_not_invent_usage() {
        let fixture = concat!(
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n"
        );
        let parsed = parse_fixture(fixture, 11);
        assert!(parsed.error.is_none());
        assert!(!parsed.usage_seen);
        assert!(!parsed
            .events
            .iter()
            .any(|event| matches!(event, ProviderEvent::Usage(_))));
        assert_eq!(parsed.finish, "end_turn");
    }

    #[test]
    fn anthropic_error_event_and_partial_tool_json_are_reported() {
        let error_fixture = concat!(
            "event: error\n",
            "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n"
        );
        let parsed = parse_fixture(error_fixture, 64);
        let error = parsed.error.expect("stream error");
        assert_eq!(error.code, "stream-error");
        assert_eq!(error.message, "Overloaded");

        let partial_fixture = concat!(
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"read_file\",\"input\":{}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n"
        );
        let parsed = parse_fixture(partial_fixture, 64);
        let error = parsed.error.expect("invalid arguments error");
        assert_eq!(error.code, "model-response");
        assert!(error.message.contains("invalid arguments"));
    }

    fn request(effort: Option<&str>) -> ChatRequest {
        ChatRequest {
            model: "claude-sonnet-4-5".into(),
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
    fn maps_effort_to_anthropic_thinking_budgets() {
        assert!(anthropic_request_body(&request(None)).get("thinking").is_none());
        assert!(anthropic_request_body(&request(Some("none")))
            .get("thinking")
            .is_none());
        assert!(anthropic_request_body(&request(Some("off")))
            .get("thinking")
            .is_none());
        for (effort, budget, max_tokens) in [
            ("minimal", 1024, 32000),
            ("low", 4096, 32000),
            ("medium", 8192, 32000),
            ("high", 16384, 32768),
            ("xhigh", 24576, 40960),
            ("max", 32768, 49152),
        ] {
            let body = anthropic_request_body(&request(Some(effort)));
            assert_eq!(body["thinking"]["type"], "enabled", "{effort}");
            assert_eq!(body["thinking"]["budget_tokens"], budget, "{effort}");
            assert_eq!(body["max_tokens"], max_tokens, "{effort}");
            assert_eq!(body["tools"][0]["name"], "read_file");
            assert_eq!(body["tool_choice"]["type"], "auto");
        }
    }
}
