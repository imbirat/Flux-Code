use crate::error::{AppError, AppResult};
use crate::providers::models::RemoteModel;
use crate::providers::sse::read_sse;
use crate::providers::*;
use crate::types::Usage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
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
                .header("HTTP-Referer", crate::appinfo::source_url())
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
        if requires_responses_api(config, &request.model) {
            return stream_responses(client, config, request, tx, cancel).await;
        }
        stream_chat_completions(client, config, request, tx, cancel).await
    }
}

fn openai_headers(config: &ProviderConfig) -> Vec<(&'static str, String)> {
    let mut headers: Vec<(&'static str, String)> = Vec::new();
    if !config.api_key.trim().is_empty() {
        headers.push(("Authorization", format!("Bearer {}", config.api_key)));
    }
    if config.api == ApiKind::OpenRouter {
        headers.push(("HTTP-Referer", crate::appinfo::source_url()));
        headers.push(("X-Title", "Flux Code".into()));
    }
    headers
}

async fn stream_chat_completions(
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

    let headers = openai_headers(config);
    let url = format!(
        "{}/chat/completions",
        config.base_url.trim_end_matches('/')
    );
    let response = send_with_retry(client, config, &url, &headers, &body, &cancel).await?;

    let mut state = ChatStreamState::default();
    read_sse(response, &cancel, |event| {
        state.apply(&event.data, &tx);
        Ok(())
    })
    .await?;
    state.finish(&tx)
}

async fn stream_responses(
    client: &reqwest::Client,
    config: &ProviderConfig,
    request: ChatRequest,
    tx: mpsc::UnboundedSender<ProviderEvent>,
    cancel: CancellationToken,
) -> AppResult<()> {
    let body = responses_request_body(&request);
    let headers = openai_headers(config);
    let url = format!("{}/responses", config.base_url.trim_end_matches('/'));
    let response = send_with_retry(client, config, &url, &headers, &body, &cancel).await?;
    let mut state = ResponsesStreamState::default();
    read_sse(response, &cancel, |event| {
        let kind = event.event.as_deref().unwrap_or("");
        state.apply(kind, &event.data, &tx);
        Ok(())
    })
    .await?;
    state.finish(&tx)
}

fn responses_request_body(request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": request.model,
        "instructions": request.system,
        "input": responses_input(request),
        "stream": true,
        "store": false,
    });
    if !request.tools.is_empty() {
        body["tools"] = Value::Array(
            request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    })
                })
                .collect(),
        );
        body["tool_choice"] = json!("auto");
    }
    if let Some(effort) = effective_effort(request) {
        body["reasoning"] = json!({ "effort": effort });
    }
    body
}

fn responses_input(request: &ChatRequest) -> Value {
    let mut items: Vec<Value> = Vec::new();
    for message in &request.messages {
        match message.role {
            ChatRole::User => {
                let mut content: Vec<Value> = Vec::new();
                for part in &message.parts {
                    match part {
                        ChatPart::Text(text) => {
                            if !text.is_empty() {
                                content.push(json!({ "type": "input_text", "text": text }));
                            }
                        }
                        ChatPart::Image { mime, data } => {
                            content.push(json!({
                                "type": "input_image",
                                "image_url": format!("data:{mime};base64,{data}"),
                            }));
                        }
                        ChatPart::ToolResult {
                            tool_call_id,
                            content: result,
                            ..
                        } => {
                            if !content.is_empty() {
                                items.push(json!({ "role": "user", "content": content }));
                                content = Vec::new();
                            }
                            items.push(json!({
                                "type": "function_call_output",
                                "call_id": tool_call_id,
                                "output": result,
                            }));
                        }
                        _ => {}
                    }
                }
                if !content.is_empty() {
                    items.push(json!({ "role": "user", "content": content }));
                }
            }
            ChatRole::Assistant => {
                let mut text = String::new();
                for part in &message.parts {
                    match part {
                        ChatPart::Text(value) => text.push_str(value),
                        ChatPart::ToolCall(call) => {
                            if !text.is_empty() {
                                items.push(json!({ "role": "assistant", "content": text }));
                                text = String::new();
                            }
                            items.push(json!({
                                "type": "function_call",
                                "call_id": call.id,
                                "name": call.name,
                                "arguments": call.arguments.to_string(),
                            }));
                        }
                        _ => {}
                    }
                }
                if !text.is_empty() {
                    items.push(json!({ "role": "assistant", "content": text }));
                }
            }
        }
    }
    Value::Array(items)
}

#[derive(Default)]
struct PartialToolCall {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
}

#[derive(Default)]
struct ChatStreamState {
    tool_calls: BTreeMap<usize, PartialToolCall>,
    usage: Option<Usage>,
    finish_reason: Option<String>,
    stream_error: Option<AppError>,
    saw_any: bool,
}

impl ChatStreamState {
    fn apply(&mut self, data: &str, tx: &mpsc::UnboundedSender<ProviderEvent>) {
        if data == "[DONE]" || data.trim().is_empty() {
            return;
        }
        let chunk: Value = match serde_json::from_str(data) {
            Ok(value) => value,
            Err(_) => return,
        };
        self.saw_any = true;
        if let Some(error) = chunk.get("error") {
            let message = error
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("The provider sent an error mid-stream.");
            self.stream_error = Some(
                AppError::new("stream-error", message.to_string())
                    .with_detail(error.to_string().chars().take(800).collect::<String>()),
            );
            return;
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
            self.usage = Some(Usage {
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
            return;
        };
        if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            self.finish_reason = Some(reason.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            return;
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
                let entry = self.tool_calls.entry(index).or_default();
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
    }

    fn finish(self, tx: &mpsc::UnboundedSender<ProviderEvent>) -> AppResult<()> {
        if let Some(err) = self.stream_error {
            return Err(err);
        }
        if !self.saw_any {
            return Err(AppError::new(
                "stream-empty",
                "The provider closed the stream without sending a response.",
            ));
        }
        for partial in self.tool_calls.into_values() {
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
                    .with_detail(format!(
                        "{err}\n{}",
                        partial.arguments.chars().take(800).collect::<String>()
                    ))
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
        if let Some(usage) = self.usage {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(
            self.finish_reason.unwrap_or_else(|| "stop".into()),
        ));
        Ok(())
    }
}

#[derive(Default)]
struct ResponsesCall {
    item_id: Option<String>,
    call_id: Option<String>,
    name: Option<String>,
    arguments: String,
    emitted: bool,
}

#[derive(Default)]
struct ResponsesStreamState {
    calls: BTreeMap<usize, ResponsesCall>,
    index_by_item: HashMap<String, usize>,
    next_index: usize,
    usage: Option<Usage>,
    finish_reason: Option<String>,
    stream_error: Option<AppError>,
    saw_any: bool,
}

impl ResponsesStreamState {
    fn index_for(&mut self, output_index: Option<usize>, item_id: Option<&str>) -> usize {
        if let Some(index) = output_index {
            if let Some(id) = item_id {
                self.index_by_item.insert(id.to_string(), index);
            }
            self.calls.entry(index).or_default();
            return index;
        }
        if let Some(id) = item_id {
            if let Some(index) = self.index_by_item.get(id) {
                return *index;
            }
            let index = self.next_index;
            self.next_index += 1;
            self.index_by_item.insert(id.to_string(), index);
            self.calls.entry(index).or_default();
            return index;
        }
        let index = self.next_index;
        self.next_index += 1;
        self.calls.entry(index).or_default();
        index
    }

    fn update_from_item(&mut self, item: &Value) -> Option<usize> {
        if item.get("type").and_then(|v| v.as_str()) != Some("function_call") {
            return None;
        }
        let item_id = item.get("id").and_then(|v| v.as_str()).map(ToString::to_string);
        let index = self.index_for(
            item.get("output_index").and_then(|v| v.as_u64()).map(|v| v as usize),
            item_id.as_deref(),
        );
        if let Some(call) = self.calls.get_mut(&index) {
            if let Some(id) = item_id {
                call.item_id = Some(id);
            }
            if let Some(call_id) = item.get("call_id").and_then(|v| v.as_str()) {
                call.call_id = Some(call_id.to_string());
            }
            if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                call.name = Some(name.to_string());
            }
            if let Some(arguments) = item.get("arguments").and_then(|v| v.as_str()) {
                if !arguments.trim().is_empty() {
                    call.arguments = arguments.to_string();
                }
            }
        }
        Some(index)
    }

    fn emit_call(&mut self, index: usize, tx: &mpsc::UnboundedSender<ProviderEvent>) {
        let Some(call) = self.calls.get_mut(&index) else {
            return;
        };
        if call.emitted {
            return;
        }
        call.emitted = true;
        let name = call.name.clone().unwrap_or_default();
        let arguments_text = call.arguments.clone();
        let id = call
            .call_id
            .clone()
            .or_else(|| call.item_id.clone())
            .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
        if name.is_empty() {
            self.stream_error = Some(AppError::new(
                "model-response",
                "The model sent a tool call with no name.",
            ));
            return;
        }
        let arguments: Value = if arguments_text.trim().is_empty() {
            json!({})
        } else {
            match serde_json::from_str(&arguments_text) {
                Ok(value) => value,
                Err(err) => {
                    self.stream_error = Some(
                        AppError::new(
                            "model-response",
                            "The model sent a tool call with invalid arguments.",
                        )
                        .with_detail(format!(
                            "{err}\n{}",
                            arguments_text.chars().take(800).collect::<String>()
                        )),
                    );
                    return;
                }
            }
        };
        let _ = tx.send(ProviderEvent::ToolCall(ToolCall {
            id,
            name,
            arguments,
        }));
    }

    fn apply(
        &mut self,
        kind: &str,
        data: &str,
        tx: &mpsc::UnboundedSender<ProviderEvent>,
    ) {
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            return;
        }
        let value: Value = match serde_json::from_str(data) {
            Ok(value) => value,
            Err(_) => return,
        };
        self.saw_any = true;
        let event_type = if !kind.is_empty() {
            kind
        } else {
            value.get("type").and_then(|v| v.as_str()).unwrap_or("")
        };
        match event_type {
            "error" => {
                let message = value
                    .get("message")
                    .or_else(|| value.pointer("/error/message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("OpenAI sent an error mid-stream.");
                self.stream_error = Some(
                    AppError::new("stream-error", message.to_string())
                        .with_detail(value.to_string().chars().take(800).collect::<String>()),
                );
            }
            "response.output_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str()) {
                    if !delta.is_empty() {
                        let _ = tx.send(ProviderEvent::Text(delta.to_string()));
                    }
                }
            }
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => {
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str()) {
                    if !delta.is_empty() {
                        let _ = tx.send(ProviderEvent::Reasoning(delta.to_string()));
                    }
                }
            }
            "response.output_item.added" | "response.output_item.done" => {
                let item = value.get("item").cloned().unwrap_or(Value::Null);
                let mut item = item;
                if let Some(index) = value.get("output_index") {
                    if item.get("output_index").is_none() {
                        item["output_index"] = index.clone();
                    }
                }
                if let Some(index) = self.update_from_item(&item) {
                    if event_type == "response.output_item.done" {
                        self.emit_call(index, tx);
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let item_id = value.get("item_id").and_then(|v| v.as_str());
                let index = self.index_for(
                    value
                        .get("output_index")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize),
                    item_id,
                );
                if let Some(delta) = value.get("delta").and_then(|v| v.as_str()) {
                    if let Some(call) = self.calls.get_mut(&index) {
                        call.arguments.push_str(delta);
                    }
                }
            }
            "response.function_call_arguments.done" => {
                let item_id = value.get("item_id").and_then(|v| v.as_str());
                let index = self.index_for(
                    value
                        .get("output_index")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize),
                    item_id,
                );
                if let Some(arguments) = value.get("arguments").and_then(|v| v.as_str()) {
                    if let Some(call) = self.calls.get_mut(&index) {
                        call.arguments = arguments.to_string();
                    }
                }
            }
            "response.completed" | "response.done" | "response.incomplete" => {
                let response = value.get("response").unwrap_or(&value);
                if let Some(usage_value) = response.get("usage").filter(|v| !v.is_null()) {
                    let input = usage_value
                        .get("input_tokens")
                        .or_else(|| usage_value.get("prompt_tokens"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let output = usage_value
                        .get("output_tokens")
                        .or_else(|| usage_value.get("completion_tokens"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    self.usage = Some(Usage {
                        input_tokens: input,
                        output_tokens: output,
                        context_window: None,
                    });
                }
                if let Some(reason) = response
                    .pointer("/incomplete_details/reason")
                    .and_then(|v| v.as_str())
                {
                    self.finish_reason = Some(reason.to_string());
                } else if let Some(status) = response.get("status").and_then(|v| v.as_str()) {
                    self.finish_reason = Some(status.to_string());
                }
                if let Some(items) = response.get("output").and_then(|v| v.as_array()) {
                    for item in items {
                        let mut item = item.clone();
                        if item.get("type").and_then(|v| v.as_str()) == Some("function_call") {
                            let item_id = item
                                .get("id")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            if let Some(index) = item_id
                                .as_deref()
                                .and_then(|id| self.index_by_item.get(id).copied())
                            {
                                if let Some(call) = self.calls.get_mut(&index) {
                                    if let Some(arguments) =
                                        item.get("arguments").and_then(|v| v.as_str())
                                    {
                                        if !arguments.trim().is_empty() {
                                            call.arguments = arguments.to_string();
                                        }
                                    }
                                }
                                self.emit_call(index, tx);
                                continue;
                            }
                            if let Some(index) = self.update_from_item(&item) {
                                self.emit_call(index, tx);
                            }
                        }
                        item["output_index"] = Value::Null;
                    }
                }
            }
            "response.failed" => {
                let message = value
                    .pointer("/response/error/message")
                    .or_else(|| value.pointer("/error/message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("OpenAI reported that the response failed.");
                self.stream_error = Some(
                    AppError::new("stream-error", message.to_string())
                        .with_detail(value.to_string().chars().take(800).collect::<String>()),
                );
            }
            _ => {}
        }
    }

    fn finish(self, tx: &mpsc::UnboundedSender<ProviderEvent>) -> AppResult<()> {
        if let Some(err) = self.stream_error {
            return Err(err);
        }
        if !self.saw_any {
            return Err(AppError::new(
                "stream-empty",
                "OpenAI closed the stream without sending a response.",
            ));
        }
        let mut state = self;
        let indexes: Vec<usize> = state
            .calls
            .iter()
            .filter(|(_, call)| !call.emitted)
            .map(|(index, _)| *index)
            .collect();
        for index in indexes {
            state.emit_call(index, tx);
        }
        if let Some(err) = state.stream_error {
            return Err(err);
        }
        if let Some(usage) = state.usage {
            let _ = tx.send(ProviderEvent::Usage(usage));
        }
        let _ = tx.send(ProviderEvent::Finish(
            state.finish_reason.unwrap_or_else(|| "completed".into()),
        ));
        Ok(())
    }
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
    use crate::providers::sse::SseDecoder;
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

    #[test]
    fn routes_responses_only_models_for_builtin_openai() {
        let builtin = ProviderConfig {
            id: "openai".into(),
            name: "OpenAI".into(),
            api: ApiKind::OpenAi,
            base_url: "https://api.openai.com/v1".into(),
            api_key: "k".into(),
            is_custom: false,
        };
        assert!(requires_responses_api(&builtin, "gpt-5-codex"));
        assert!(requires_responses_api(&builtin, "o3-pro"));
        assert!(!requires_responses_api(&builtin, "gpt-4.1"));
        let custom = ProviderConfig {
            id: "custom:x".into(),
            is_custom: true,
            ..builtin.clone()
        };
        assert!(!requires_responses_api(&custom, "gpt-5-codex"));
    }

    #[test]
    fn builds_responses_input_with_tool_calls_and_outputs() {
        let request = ChatRequest {
            model: "gpt-5-codex".into(),
            system: "sys".into(),
            messages: vec![
                ChatMessage {
                    role: ChatRole::User,
                    parts: vec![ChatPart::Text("hello".into())],
                },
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
            effort: Some("high".into()),
            max_tokens: 1000,
        };
        let body = responses_request_body(&request);
        assert_eq!(body["stream"], true);
        assert_eq!(body["reasoning"]["effort"], "high");
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[0]["role"], "user");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["output"], "ok");
    }

    fn collect_events(
        mut rx: mpsc::UnboundedReceiver<ProviderEvent>,
    ) -> Vec<ProviderEvent> {
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        events
    }

    #[test]
    fn parses_recorded_chat_completions_fixture() {
        let fixture = include_str!("fixtures/openai_chat_sse.txt");
        let mut decoder = SseDecoder::new();
        let (tx, rx) = mpsc::unbounded_channel();
        let mut state = ChatStreamState::default();
        for event in decoder.feed(fixture.as_bytes()) {
            state.apply(&event.data, &tx);
        }
        for event in decoder.finish() {
            state.apply(&event.data, &tx);
        }
        state.finish(&tx).unwrap();
        drop(tx);
        let events = collect_events(rx);
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Hello world");
        let calls: Vec<&ToolCall> = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "read_file");
        assert_eq!(calls[0].arguments["path"], "a.txt");
        assert!(events.iter().any(|event| matches!(event, ProviderEvent::Usage(u) if u.input_tokens == 12 && u.output_tokens == 7)));
    }

    #[test]
    fn parses_recorded_responses_fixture_with_partial_tool_arguments() {
        let fixture = include_str!("fixtures/openai_responses_sse.txt");
        let mut decoder = SseDecoder::new();
        let (tx, rx) = mpsc::unbounded_channel();
        let mut state = ResponsesStreamState::default();
        for event in decoder.feed(fixture.as_bytes()) {
            state.apply(
                event.event.as_deref().unwrap_or(""),
                &event.data,
                &tx,
            );
        }
        for event in decoder.finish() {
            state.apply(
                event.event.as_deref().unwrap_or(""),
                &event.data,
                &tx,
            );
        }
        state.finish(&tx).unwrap();
        drop(tx);
        let events = collect_events(rx);
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Let me check.");
        let calls: Vec<&ToolCall> = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_abc");
        assert_eq!(calls[0].name, "edit_file");
        assert_eq!(calls[0].arguments["path"], "src/main.ts");
        assert!(events.iter().any(|event| matches!(event, ProviderEvent::Usage(u) if u.input_tokens == 30 && u.output_tokens == 9)));
    }

    #[test]
    fn responses_parser_reports_mid_stream_errors() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut state = ResponsesStreamState::default();
        state.apply(
            "response.failed",
            r#"{"type":"response.failed","response":{"error":{"message":"boom"}}}"#,
            &tx,
        );
        let err = state.finish(&tx).unwrap_err();
        assert_eq!(err.code, "stream-error");
        assert_eq!(err.message, "boom");
    }
}
