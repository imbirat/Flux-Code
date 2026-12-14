pub mod permissions;
pub mod terminal;
pub mod tools;

use crate::db;
use crate::error::{AppError, AppResult};
use crate::paths::slugify;
use crate::providers::models::find_model;
use crate::providers::{
    adapter_for, all_cached_models, resolve_config, ChatMessage, ChatPart, ChatRequest, ChatRole,
    ProviderConfig, ProviderEvent, ToolCall as ProviderToolCall,
};
use crate::state::AppState;
use crate::types::{
    AgentEvent, AttachmentMeta, ModelInfo, PermissionDecision, StoredMessage, TodoItem, ToolView,
    Usage,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri::ipc::Channel;
use tauri::AppHandle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct TurnOptions {
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub permission_mode: String,
    pub plan_mode: bool,
}

#[derive(Debug, Clone)]
pub struct TurnInput {
    pub text: String,
    pub attachments: Vec<AttachmentMeta>,
}

pub async fn run_turn(
    app: AppHandle,
    state: Arc<AppState>,
    chat_id: String,
    input: TurnInput,
    options: TurnOptions,
    channel: Channel<AgentEvent>,
) -> AppResult<()> {
    {
        let mut active = state
            .active_turns
            .lock()
            .map_err(|_| AppError::message("The turn state is unavailable."))?;
        if active.contains(&chat_id) {
            return Err(AppError::new(
                "turn-running",
                "This chat is already working. Stop it first.",
            ));
        }
        active.insert(chat_id.clone());
    }
    let cancel = CancellationToken::new();
    if let Ok(mut cancels) = state.cancels.lock() {
        cancels.insert(chat_id.clone(), cancel.clone());
    }

    let result = run_turn_inner(
        app,
        state.clone(),
        chat_id.clone(),
        input,
        options,
        channel,
        cancel,
    )
    .await;

    if let Ok(mut active) = state.active_turns.lock() {
        active.remove(&chat_id);
    }
    if let Ok(mut cancels) = state.cancels.lock() {
        cancels.remove(&chat_id);
    }
    result
}

async fn run_turn_inner(
    app: AppHandle,
    state: Arc<AppState>,
    chat_id: String,
    input: TurnInput,
    options: TurnOptions,
    channel: Channel<AgentEvent>,
    cancel: CancellationToken,
) -> AppResult<()> {
    let chat = {
        let db = state.lock_db();
        db::get_chat(&db, &chat_id)?
    };
    let root = chat
        .folder
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| state.paths.default_folder.clone());
    if !root.exists() {
        if root == state.paths.default_folder {
            std::fs::create_dir_all(&root)?;
        } else {
            return Err(AppError::new(
                "missing-folder",
                "This chat's working folder no longer exists. Choose another folder.",
            ));
        }
    }
    let root = crate::paths::canonical_root(&root)?;

    let model_info = {
        let db = state.lock_db();
        let models = all_cached_models(&db);
        find_model(&models, &options.provider, &options.model)
    };
    let Some(model) = model_info else {
        return Err(AppError::new(
            "model-not-found",
            "This model is no longer available. Choose another in the composer or connect its provider.",
        ));
    };
    if !model.supports_tools {
        return Err(AppError::new(
            "tools-unsupported",
            "This model cannot use tools, so it cannot work on files. Choose a model that supports tool calls.",
        ));
    }
    let config = {
        let db = state.lock_db();
        resolve_config(&db, &options.provider)?
    };
    if config.base_url.trim().is_empty() {
        return Err(AppError::new(
            "provider-config",
            "This provider has no base URL. Edit it in Settings → Providers.",
        ));
    }
    if options.permission_mode != "ask" && options.permission_mode != "full" {
        return Err(AppError::new(
            "invalid-permission",
            "The permission mode is not valid.",
        ));
    }
    let effort = if model.supports_effort
        && model
            .effort_levels
            .iter()
            .any(|level| level == &options.effort)
    {
        Some(options.effort.clone())
    } else {
        None
    };
    let tool_defs = tools::definitions(options.plan_mode);
    let system_prompt = build_system_prompt(&state, &chat_id, &root, options.plan_mode)?;

    {
        let db = state.lock_db();
        db::update_chat_model(&db, &chat_id, &options.provider, &model.id, &options.effort)?;
        db::update_chat_plan(&db, &chat_id, options.plan_mode)?;
    }

    let turn_id = uuid::Uuid::new_v4().to_string();
    let user_blocks = user_message_blocks(&input);
    if !user_blocks.is_empty() {
        let db = state.lock_db();
        db::insert_message(
            &db,
            &chat_id,
            "user",
            &Value::Array(user_blocks),
            Some(&turn_id),
            &json!({}),
        )?;
        if chat.title == "New chat" {
            let title = chat_title(&input.text, &input.attachments);
            let _ = db::rename_chat(&db, &chat_id, &title);
        }
    }

    let _ = channel.send(AgentEvent::TurnStart {
        turn_id: turn_id.clone(),
    });
    let _ = channel.send(AgentEvent::Status {
        kind: "thinking".into(),
        tool: None,
        detail: None,
    });
    if let Ok(db) = state.db.lock() {
        if let Ok(keys) = db::load_chat_permissions(&db, &chat_id) {
            for key in keys {
                state.allow(format!("{chat_id}:{key}"));
            }
        }
    }

    let mut iteration = 0usize;
    let mut compacted_this_turn = false;
    loop {
        if cancel.is_cancelled() {
            break;
        }
        iteration += 1;
        if iteration > 40 {
            let blocks = vec![json!({
                "type": "error",
                "code": "step-limit",
                "message": "The agent reached the step limit for one turn.",
                "detail": "Ask it to continue, or give it a narrower task."
            })];
            let db = state.lock_db();
            let _ = db::insert_message(
                &db,
                &chat_id,
                "assistant",
                &Value::Array(blocks),
                Some(&turn_id),
                &json!({ "provider": options.provider, "model": options.model }),
            );
            drop(db);
            let _ = channel.send(AgentEvent::Error {
                code: "step-limit".into(),
                message: "The agent reached the step limit for one turn.".into(),
                detail: Some("Ask it to continue, or give it a narrower task.".into()),
            });
            break;
        }

        let history = match build_history(&state, &chat_id, &root, model.supports_vision) {
            Ok(history) => history,
            Err(err) => {
                let blocks = vec![error_block(&err)];
                let db = state.lock_db();
                let _ = db::insert_message(
                    &db,
                    &chat_id,
                    "assistant",
                    &Value::Array(blocks),
                    Some(&turn_id),
                    &json!({ "provider": options.provider, "model": options.model }),
                );
                drop(db);
                let _ = channel.send(AgentEvent::Error {
                    code: err.code.clone(),
                    message: err.message.clone(),
                    detail: err.detail.clone(),
                });
                break;
            }
        };
        let mut history = history;
        if !compacted_this_turn
            && model.context_window.unwrap_or(0) > 0
            && needs_compaction(&history, model.context_window.unwrap_or(0))
        {
            compacted_this_turn = true;
            match compact_chat(
                &state,
                &chat_id,
                &config,
                &model.id,
                model.context_window.unwrap_or(0),
                &cancel,
            )
            .await
            {
                Ok(Some(compaction)) => {
                    let _ = channel.send(AgentEvent::Compacted {
                        summary: compaction.summary.clone(),
                        messages_removed: compaction.messages_removed,
                    });
                    if let Ok(rebuilt) =
                        build_history(&state, &chat_id, &root, model.supports_vision)
                    {
                        history = rebuilt;
                    }
                }
                Ok(None) => {}
                Err(err) if err.code == "cancelled" => {
                    persist_interrupted(
                        &state,
                        &chat_id,
                        &turn_id,
                        &options,
                        &Accum::new(),
                        &channel,
                    );
                    break;
                }
                Err(err) => {
                    tracing::warn!("context compaction failed: {}", err.message);
                }
            }
        }

        let request = ChatRequest {
            model: model.id.clone(),
            system: system_prompt.clone(),
            messages: history,
            tools: tool_defs.clone(),
            effort: effort.clone(),
            max_tokens: 8192,
        };

        let mut acc = Accum::new();
        let stream_result = collect_stream(
            &state.http,
            &config,
            request.clone(),
            &channel,
            &cancel,
            &mut acc,
        )
        .await;
        finalize_reasoning(&mut acc, &channel);

        if acc.usage.is_none() {
            let estimated = estimate_input_tokens(&request);
            acc.usage = Some(Usage {
                input_tokens: estimated,
                output_tokens: (acc.text.chars().count() as u64) / 4,
                context_window: model.context_window,
            });
        } else if let Some(usage) = &mut acc.usage {
            usage.context_window = model.context_window;
        }

        if let Err(err) = stream_result {
            if err.code == "cancelled" {
                persist_interrupted(
                    &state,
                    &chat_id,
                    &turn_id,
                    &options,
                    &acc,
                    &channel,
                );
                break;
            }
            let mut blocks = reasoning_and_text_blocks(&acc);
            blocks.push(error_block(&err));
            let meta = message_meta(&options, &acc);
            {
                let db = state.lock_db();
                let _ = db::insert_message(
                    &db,
                    &chat_id,
                    "assistant",
                    &Value::Array(blocks),
                    Some(&turn_id),
                    &meta,
                );
            }
            if let Some(usage) = &acc.usage {
                let _ = channel.send(AgentEvent::Usage {
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                    context_window: usage.context_window,
                });
            }
            let _ = channel.send(AgentEvent::Error {
                code: err.code.clone(),
                message: err.message.clone(),
                detail: err.detail.clone(),
            });
            break;
        }

        if let Some(usage) = &acc.usage {
            let _ = channel.send(AgentEvent::Usage {
                input_tokens: usage.input_tokens,
                output_tokens: usage.output_tokens,
                context_window: usage.context_window,
            });
        }

        let has_tools = !acc.tool_calls.is_empty();
        let plan_final = options.plan_mode && !has_tools;
        let blocks_value = if plan_final {
            let mut blocks = reasoning_and_text_blocks(&acc);
            blocks.pop(); // remove the text block; the plan block replaces it
            if acc.text.trim().is_empty() {
                blocks.push(json!({
                    "type": "error",
                    "code": "empty-plan",
                    "message": "The model returned an empty plan.",
                    "detail": null
                }));
                let db = state.lock_db();
                let _ = db::insert_message(
                    &db,
                    &chat_id,
                    "assistant",
                    &Value::Array(blocks),
                    Some(&turn_id),
                    &message_meta(&options, &acc),
                );
                drop(db);
                let _ = channel.send(AgentEvent::Error {
                    code: "empty-plan".into(),
                    message: "The model returned an empty plan.".into(),
                    detail: None,
                });
                break;
            }
            blocks.push(json!({ "type": "plan", "text": acc.text }));
            blocks
        } else {
            let mut blocks = reasoning_and_text_blocks(&acc);
            for call in &acc.tool_calls {
                blocks.push(json!({
                    "type": "tool",
                    "id": call.id,
                    "name": call.name,
                    "args": call.arguments,
                    "status": "running",
                    "result": null,
                    "error": null,
                    "diff": null,
                    "additions": 0,
                    "deletions": 0,
                    "durationMs": 0,
                    "meta": null
                }));
            }
            blocks
        };

        if blocks_value.is_empty() {
            let blocks = vec![json!({
                "type": "error",
                "code": "empty-response",
                "message": "The model returned an empty response.",
                "detail": null
            })];
            let db = state.lock_db();
            let _ = db::insert_message(
                &db,
                &chat_id,
                "assistant",
                &Value::Array(blocks),
                Some(&turn_id),
                &message_meta(&options, &acc),
            );
            drop(db);
            let _ = channel.send(AgentEvent::Error {
                code: "empty-response".into(),
                message: "The model returned an empty response.".into(),
                detail: None,
            });
            break;
        }

        let meta = message_meta(&options, &acc);
        let mut blocks = blocks_value;
        let message_id = {
            let db = state.lock_db();
            let stored = db::insert_message(
                &db,
                &chat_id,
                "assistant",
                &Value::Array(blocks.clone()),
                Some(&turn_id),
                &meta,
            )?;
            stored.id
        };

        if plan_final {
            let _ = channel.send(AgentEvent::Plan {
                text: acc.text.clone(),
            });
            break;
        }

        if acc.tool_calls.is_empty() {
            break;
        }

        let mut stopped = false;
        for call in acc.tool_calls.clone() {
            if cancel.is_cancelled() {
                stopped = true;
                break;
            }
            let block_index = blocks
                .iter()
                .position(|block| {
                    block.get("type").and_then(|v| v.as_str()) == Some("tool")
                        && block.get("id").and_then(|v| v.as_str()) == Some(call.id.as_str())
                })
                .unwrap_or(usize::MAX);
            if block_index == usize::MAX {
                continue;
            }
            let detail = tool_detail(&call.name, &call.arguments);
            let _ = channel.send(AgentEvent::Status {
                kind: "tool".into(),
                tool: Some(call.name.clone()),
                detail: detail.clone(),
            });
            let _ = channel.send(AgentEvent::ToolStart {
                tool: ToolView {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    args: call.arguments.clone(),
                    diff: None,
                    additions: None,
                    deletions: None,
                },
            });
            let started = Instant::now();
            let ctx = tools::ToolContext {
                app: app.clone(),
                state: state.clone(),
                chat_id: chat_id.clone(),
                turn_id: turn_id.clone(),
                root: root.clone(),
                permission_mode: options.permission_mode.clone(),
                channel: channel.clone(),
                cancel: cancel.clone(),
                plan_mode: options.plan_mode,
            };
            let outcome = match tools::execute(&ctx, &call.name, &call.arguments).await {
                Ok(outcome) => outcome,
                Err(err) => {
                    if err.code == "cancelled" {
                        blocks[block_index]["status"] = json!("cancelled");
                        blocks[block_index]["error"] = json!("Stopped");
                        blocks[block_index]["durationMs"] =
                            json!(started.elapsed().as_millis() as u64);
                        let db = state.lock_db();
                        let _ = db::update_message(
                            &db,
                            &message_id,
                            &Value::Array(blocks.clone()),
                            &message_meta(&options, &acc),
                        );
                        drop(db);
                        let _ = channel.send(AgentEvent::ToolEnd {
                            id: call.id.clone(),
                            ok: false,
                            result: None,
                            error: Some("Stopped".into()),
                            diff: None,
                            additions: None,
                            deletions: None,
                            duration_ms: started.elapsed().as_millis() as u64,
                        });
                        stopped = true;
                        break;
                    }
                    let message = err
                        .detail
                        .clone()
                        .filter(|detail| !detail.trim().is_empty())
                        .unwrap_or_else(|| err.message.clone());
                    tools::ToolOutcome {
                        ok: false,
                        result: format!("Error: {message}"),
                        error: Some(message),
                        diff: None,
                        additions: 0,
                        deletions: 0,
                        meta: Value::Null,
                    }
                }
            };
            let duration = started.elapsed().as_millis() as u64;
            let status = if outcome.ok { "ok" } else { "error" };
            blocks[block_index]["status"] = json!(status);
            blocks[block_index]["result"] = json!(truncate_for_store(&outcome.result, 120_000));
            blocks[block_index]["error"] = json!(outcome.error.clone());
            blocks[block_index]["diff"] = json!(outcome.diff.clone());
            blocks[block_index]["additions"] = json!(outcome.additions);
            blocks[block_index]["deletions"] = json!(outcome.deletions);
            blocks[block_index]["durationMs"] = json!(duration);
            blocks[block_index]["meta"] = outcome.meta.clone();
            {
                let db = state.lock_db();
                let _ = db::update_message(
                    &db,
                    &message_id,
                    &Value::Array(blocks.clone()),
                    &message_meta(&options, &acc),
                );
            }
            let _ = channel.send(AgentEvent::ToolEnd {
                id: call.id.clone(),
                ok: outcome.ok,
                result: Some(truncate_for_store(&outcome.result, 24_000)),
                error: outcome.error.clone(),
                diff: outcome.diff.clone(),
                additions: Some(outcome.additions),
                deletions: Some(outcome.deletions),
                duration_ms: duration,
            });
        }

        if stopped {
            let _ = channel.send(AgentEvent::Status {
                kind: "stopped".into(),
                tool: None,
                detail: None,
            });
            break;
        }

        let _ = channel.send(AgentEvent::Status {
            kind: "thinking".into(),
            tool: None,
            detail: None,
        });
    }

    let _ = channel.send(AgentEvent::Done { turn_id });
    Ok(())
}

async fn collect_stream(
    http: &reqwest::Client,
    config: &ProviderConfig,
    request: ChatRequest,
    channel: &Channel<AgentEvent>,
    cancel: &CancellationToken,
    acc: &mut Accum,
) -> AppResult<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<ProviderEvent>();
    let adapter = adapter_for(config.api);
    let client = http.clone();
    let config = config.clone();
    let cancel_for_task = cancel.clone();
    let handle = tokio::spawn(async move {
        adapter
            .stream_chat(&client, &config, request, tx, cancel_for_task)
            .await
    });

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                handle.abort();
                return Err(AppError::cancelled());
            }
            event = rx.recv() => {
                match event {
                    Some(event) => handle_provider_event(event, channel, acc),
                    None => break,
                }
            }
        }
    }
    match handle.await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => Err(err),
        Err(err) if err.is_cancelled() => Err(AppError::cancelled()),
        Err(err) => Err(AppError::message(format!("The provider task ended unexpectedly: {err}"))),
    }
}

fn handle_provider_event(event: ProviderEvent, channel: &Channel<AgentEvent>, acc: &mut Accum) {
    match event {
        ProviderEvent::Text(text) => {
            if !text.is_empty() {
                finalize_reasoning(acc, channel);
                acc.text.push_str(&text);
                let _ = channel.send(AgentEvent::TextDelta { text });
            }
        }
        ProviderEvent::Reasoning(text) => {
            if !text.is_empty() {
                if acc.reasoning_started.is_none() {
                    acc.reasoning_started = Some(Instant::now());
                }
                acc.reasoning.push_str(&text);
                let _ = channel.send(AgentEvent::ReasoningDelta { text });
            }
        }
        ProviderEvent::ToolCall(call) => {
            finalize_reasoning(acc, channel);
            acc.tool_calls.push(call);
        }
        ProviderEvent::Usage(usage) => {
            acc.usage = Some(usage);
        }
        ProviderEvent::Finish(_) => {}
    }
}

fn finalize_reasoning(acc: &mut Accum, channel: &Channel<AgentEvent>) {
    if acc.reasoning_done_ms.is_none() {
        if let Some(started) = acc.reasoning_started.take() {
            let ms = started.elapsed().as_millis() as u64;
            acc.reasoning_done_ms = Some(ms);
            let _ = channel.send(AgentEvent::ReasoningDone { duration_ms: ms });
        }
    }
}

#[derive(Default)]
struct Accum {
    text: String,
    reasoning: String,
    reasoning_started: Option<Instant>,
    reasoning_done_ms: Option<u64>,
    tool_calls: Vec<ProviderToolCall>,
    usage: Option<Usage>,
}

impl Accum {
    fn new() -> Self {
        Self::default()
    }
}

fn reasoning_and_text_blocks(acc: &Accum) -> Vec<Value> {
    let mut blocks = Vec::new();
    if !acc.reasoning.is_empty() {
        blocks.push(json!({
            "type": "reasoning",
            "text": acc.reasoning,
            "durationMs": acc.reasoning_done_ms.unwrap_or(0)
        }));
    }
    if !acc.text.trim().is_empty() {
        blocks.push(json!({ "type": "text", "text": acc.text }));
    }
    blocks
}

fn error_block(err: &AppError) -> Value {
    json!({
        "type": "error",
        "code": err.code,
        "message": err.message,
        "detail": err.detail,
    })
}

fn message_meta(options: &TurnOptions, acc: &Accum) -> Value {
    json!({
        "provider": options.provider,
        "model": options.model,
        "usage": acc.usage,
        "reasoningMs": acc.reasoning_done_ms,
    })
}

fn truncate_for_store(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn persist_interrupted(
    state: &AppState,
    chat_id: &str,
    turn_id: &str,
    options: &TurnOptions,
    acc: &Accum,
    channel: &Channel<AgentEvent>,
) {
    let mut blocks = reasoning_and_text_blocks(acc);
    if blocks.is_empty() {
        blocks.push(json!({ "type": "stopped" }));
    } else {
        blocks.push(json!({ "type": "stopped" }));
    }
    let meta = message_meta(options, acc);
    let db = state.lock_db();
    let _ = db::insert_message(
        &db,
        chat_id,
        "assistant",
        &Value::Array(blocks),
        Some(turn_id),
        &meta,
    );
    drop(db);
    if let Some(usage) = &acc.usage {
        let _ = channel.send(AgentEvent::Usage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            context_window: usage.context_window,
        });
    }
}

fn user_message_blocks(input: &TurnInput) -> Vec<Value> {
    let mut blocks = Vec::new();
    if !input.text.trim().is_empty() {
        blocks.push(json!({ "type": "text", "text": input.text }));
    }
    for attachment in &input.attachments {
        blocks.push(json!({
            "type": "attachment",
            "path": attachment.path,
            "name": attachment.name,
            "kind": attachment.kind,
            "size": attachment.size,
        }));
    }
    blocks
}

fn chat_title(text: &str, attachments: &[AttachmentMeta]) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .trim_start_matches(['#', '-', '*', ' '])
        .trim();
    let candidate = if line.is_empty() {
        attachments
            .first()
            .map(|a| a.name.as_str())
            .unwrap_or("New chat")
    } else {
        line
    };
    let mut title: String = candidate.chars().take(64).collect();
    if candidate.chars().count() > 64 {
        title.push('…');
    }
    if title.trim().is_empty() {
        "New chat".into()
    } else {
        title
    }
}

fn tool_detail(name: &str, args: &Value) -> Option<String> {
    let key = match name {
        "read_file" | "write_file" | "edit_file" | "create_dir" | "delete_path" => "path",
        "list_dir" | "search" => "path",
        "run_command" => "command",
        "move_path" => "from",
        "browser_open" | "web_fetch" => "url",
        _ => return None,
    };
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|value| value.chars().take(180).collect())
}

fn build_system_prompt(
    state: &AppState,
    chat_id: &str,
    root: &Path,
    plan_mode: bool,
) -> AppResult<String> {
    let template = std::fs::read_to_string(&state.paths.prompt_path)
        .unwrap_or_else(|_| include_str!("../../resources/system-prompt.md").to_string());
    let flux_md = {
        let path = root.join("FLUX.md");
        if path.exists() {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            format!(
                "The project has a FLUX.md. Follow it:\n\n# FLUX.md\n{}",
                text.chars().take(60_000).collect::<String>()
            )
        } else {
            "This folder has no FLUX.md.".to_string()
        }
    };
    let todos_text = {
        let db = state.lock_db();
        let items = db::list_todos(&db, chat_id).unwrap_or_default();
        if items.is_empty() {
            "No to-do list yet.".to_string()
        } else {
            items
                .iter()
                .map(|item| {
                    let box_mark = match item.status.as_str() {
                        "done" => "[x]",
                        "in_progress" => "[>]",
                        _ => "[ ]",
                    };
                    format!("{box_mark} {}", item.content)
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    };
    let plan_note = if plan_mode {
        "PLAN MODE IS ON. You may only use read_file, list_dir, search, todo_write and ask_user. Do not write, edit or run commands. Research the task, then end your turn with a concrete implementation plan in Markdown. Do not call more tools once the plan is ready."
    } else {
        ""
    };
    let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    Ok(template
        .replace("{{OS}}", &os)
        .replace("{{DATE}}", &date)
        .replace("{{CWD}}", &root.to_string_lossy())
        .replace(
            "{{PROJECTS}}",
            &state.paths.documents_project.to_string_lossy(),
        )
        .replace("{{FLUX_MD}}", &flux_md)
        .replace("{{TODOS}}", &todos_text)
        .replace("{{PLAN_MODE}}", plan_note))
}

fn build_history(
    state: &AppState,
    chat_id: &str,
    root: &Path,
    vision: bool,
) -> AppResult<Vec<ChatMessage>> {
    let (mut messages, compaction): (Vec<StoredMessage>, Option<db::Compaction>) = {
        let db = state.lock_db();
        (
            db::list_messages(&db, chat_id)?,
            db::latest_compaction(&db, chat_id)?,
        )
    };
    let mut history = Vec::new();
    if let Some(compaction) = &compaction {
        if let Some(position) = messages
            .iter()
            .position(|message| message.id == compaction.through_message_id)
        {
            messages.drain(..=position);
        }
        history.push(ChatMessage {
            role: ChatRole::User,
            parts: vec![ChatPart::Text(format!(
                "Context from earlier in this conversation, compacted to save space:\n\n{}\n\nContinue from here.",
                compaction.summary
            ))],
        });
    }
    for message in messages {
        let blocks = message.blocks.as_array().cloned().unwrap_or_default();
        if message.role == "user" {
            let mut parts = Vec::new();
            for block in &blocks {
                match block.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                            if !text.trim().is_empty() {
                                parts.push(ChatPart::Text(text.to_string()));
                            }
                        }
                    }
                    Some("attachment") => {
                        let path = block
                            .get("path")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let name = block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("attachment");
                        let kind = block
                            .get("kind")
                            .and_then(|v| v.as_str())
                            .unwrap_or("text");
                        if kind == "image" {
                            if vision {
                                if let Some((mime, data)) = read_image(path) {
                                    parts.push(ChatPart::Image { mime, data });
                                }
                            } else {
                                parts.push(ChatPart::Text(format!(
                                    "[Image attachment {name} omitted: this model cannot read images.]"
                                )));
                            }
                        } else if let Some(text) = read_text_attachment(path) {
                            parts.push(ChatPart::Text(format!(
                                "Attached file: {name}\n\n```\n{}\n```",
                                text
                            )));
                        }
                    }
                    _ => {}
                }
            }
            if !parts.is_empty() {
                history.push(ChatMessage {
                    role: ChatRole::User,
                    parts,
                });
            }
        } else if message.role == "assistant" {
            let mut parts = Vec::new();
            let mut results = Vec::new();
            for block in &blocks {
                match block.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                            if !text.trim().is_empty() {
                                parts.push(ChatPart::Text(text.to_string()));
                            }
                        }
                    }
                    Some("plan") => {
                        if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                            parts.push(ChatPart::Text(format!(
                                "Implementation plan:\n\n{text}"
                            )));
                        }
                    }
                    Some("tool") => {
                        let status = block.get("status").and_then(|v| v.as_str()).unwrap_or("");
                        if !matches!(status, "ok" | "error") {
                            continue;
                        }
                        let id = block
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        if id.is_empty() || name.is_empty() {
                            continue;
                        }
                        let arguments = block.get("args").cloned().unwrap_or_else(|| json!({}));
                        parts.push(ChatPart::ToolCall(ProviderToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            arguments,
                        }));
                        let result = block
                            .get("result")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                            .or_else(|| {
                                block
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .map(|error| format!("Error: {error}"))
                            })
                            .unwrap_or_else(|| "No result.".into());
                        results.push(ChatPart::ToolResult {
                            tool_call_id: id,
                            name,
                            content: result,
                            is_error: status == "error",
                        });
                    }
                    _ => {}
                }
            }
            if !parts.is_empty() {
                history.push(ChatMessage {
                    role: ChatRole::Assistant,
                    parts,
                });
            }
            if !results.is_empty() {
                history.push(ChatMessage {
                    role: ChatRole::User,
                    parts: results,
                });
            }
        }
    }
    let _ = root;
    Ok(history)
}

fn read_image(path: &str) -> Option<(String, String)> {
    let path = Path::new(path);
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() > 8_000_000 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let mime = match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    use base64::Engine;
    Some((mime.to_string(), base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn read_text_attachment(path: &str) -> Option<String> {
    let path = Path::new(path);
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() > 500_000 {
        return Some("[File is larger than 500 KB and was not attached.]".into());
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return Some("[Binary file was not attached.]".into());
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    Some(text.chars().take(100_000).collect())
}

fn estimate_input_tokens(request: &ChatRequest) -> u64 {
    let mut chars = request.system.chars().count();
    for message in &request.messages {
        for part in &message.parts {
            match part {
                ChatPart::Text(text) => chars += text.chars().count(),
                ChatPart::Image { data, .. } => chars += data.len() / 4,
                ChatPart::ToolCall(call) => chars += call.arguments.to_string().len() + call.name.len(),
                ChatPart::ToolResult { content, .. } => chars += content.len(),
            }
        }
    }
    for tool in &request.tools {
        chars += tool.description.len() + tool.parameters.to_string().len();
    }
    (chars as u64 / 4).max(1)
}

fn estimate_messages_tokens(messages: &[ChatMessage]) -> u64 {
    let mut chars = 0usize;
    for message in messages {
        for part in &message.parts {
            match part {
                ChatPart::Text(text) => chars += text.chars().count(),
                ChatPart::Image { .. } => chars += 1200,
                ChatPart::ToolCall(call) => {
                    chars += call.name.len() + call.arguments.to_string().len()
                }
                ChatPart::ToolResult { content, .. } => chars += content.len(),
            }
        }
    }
    (chars as u64 / 4).max(1)
}

fn needs_compaction(history: &[ChatMessage], context_window: u64) -> bool {
    if history.len() < 6 || context_window == 0 {
        return false;
    }
    let threshold = ((context_window as f64) * 0.80) as u64;
    estimate_messages_tokens(history) > threshold
}

/// Summarizes older messages and records a compaction. Returns `None` when the
/// chat is too short to compact.
pub async fn compact_chat(
    state: &AppState,
    chat_id: &str,
    config: &ProviderConfig,
    model_id: &str,
    context_window: u64,
    cancel: &CancellationToken,
) -> AppResult<Option<db::Compaction>> {
    const KEEP_MESSAGES: usize = 4;
    let (messages, previous) = {
        let db = state.lock_db();
        (
            db::list_messages(&db, chat_id)?,
            db::latest_compaction(&db, chat_id)?,
        )
    };
    if messages.len() <= KEEP_MESSAGES + 2 {
        return Ok(None);
    }
    let cutoff_index = messages.len() - KEEP_MESSAGES - 1;
    let through_id = messages[cutoff_index].id.clone();
    let start_index = previous
        .as_ref()
        .and_then(|compaction| {
            messages
                .iter()
                .position(|message| message.id == compaction.through_message_id)
                .map(|position| position + 1)
        })
        .unwrap_or(0)
        .min(cutoff_index.saturating_add(1));

    let previous_summary = previous
        .as_ref()
        .map(|compaction| compaction.summary.clone())
        .unwrap_or_default();
    let mut transcript = String::new();
    for message in messages.iter().take(cutoff_index + 1).skip(start_index) {
        transcript.push_str(&render_message_for_summary(message));
    }
    let max_chars = ((context_window.max(16_000) as f64) * 0.45 * 4.0) as usize;
    let max_chars = max_chars.clamp(24_000, 220_000);
    let mut transcript_budget = max_chars.saturating_sub(previous_summary.chars().count());
    transcript_budget = transcript_budget.max(12_000);
    if transcript.chars().count() > transcript_budget {
        let tail: String = transcript
            .chars()
            .rev()
            .take(transcript_budget)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        transcript = format!("… earlier messages omitted\n{tail}");
    }
    if transcript.trim().is_empty() {
        return Ok(None);
    }

    let system = "You maintain a compact working summary of a coding-agent session. Preserve the user's goals and constraints, decisions already made, files and paths that matter, commands and their outcomes, unfinished work, and the current to-do state. Use short sections and terse bullet points. Keep exact identifiers, paths and error messages. Do not invent details. Return only the updated summary in Markdown, no preamble.";
    let user = format!(
        "Existing summary:\n{}\n\nNew transcript to fold into the summary:\n{}\n\nWrite the updated summary now. Keep it under 700 words.",
        if previous_summary.trim().is_empty() {
            "(none)"
        } else {
            previous_summary.as_str()
        },
        transcript
    );
    let request = ChatRequest {
        model: model_id.to_string(),
        system: system.to_string(),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            parts: vec![ChatPart::Text(user)],
        }],
        tools: Vec::new(),
        effort: None,
        max_tokens: 4096,
    };
    let summary = collect_summary(state, config, request, cancel).await?;
    let summary = summary.trim().to_string();
    if summary.is_empty() {
        return Err(AppError::new(
            "compaction",
            "The model returned an empty summary, so the conversation was not compacted.",
        ));
    }
    let messages_removed = messages.len() - KEEP_MESSAGES;
    {
        let db = state.lock_db();
        db::insert_compaction(&db, chat_id, &summary, &through_id, messages_removed)?;
    }
    Ok(Some(db::Compaction {
        summary,
        through_message_id: through_id,
        messages_removed,
    }))
}

fn render_message_for_summary(message: &StoredMessage) -> String {
    let blocks = message.blocks.as_array().cloned().unwrap_or_default();
    let mut out = String::new();
    for block in &blocks {
        let kind = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "text" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        out.push_str(&format!("{}: {}\n", message.role, trim_summary_text(text, 6000)));
                    }
                }
            }
            "plan" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    out.push_str(&format!("assistant plan: {}\n", trim_summary_text(text, 4000)));
                }
            }
            "tool" => {
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                let args = block
                    .get("args")
                    .map(|value| trim_summary_text(&value.to_string(), 800))
                    .unwrap_or_default();
                let status = block
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let result = block
                    .get("result")
                    .and_then(|v| v.as_str())
                    .map(|text| trim_summary_text(text, 1200))
                    .or_else(|| {
                        block
                            .get("error")
                            .and_then(|v| v.as_str())
                            .map(|text| format!("error: {}", trim_summary_text(text, 800)))
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "tool {name}({args}) [{status}]: {result}\n"
                ));
            }
            "error" => {
                let message = block
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("error");
                out.push_str(&format!("error: {message}\n"));
            }
            "attachment" => {
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("file");
                out.push_str(&format!("attachment: {name}\n"));
            }
            "summary" => {
                if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                    out.push_str(&format!("summary: {}\n", trim_summary_text(text, 4000)));
                }
            }
            _ => {}
        }
    }
    out
}

fn trim_summary_text(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

async fn collect_summary(
    state: &AppState,
    config: &ProviderConfig,
    request: ChatRequest,
    cancel: &CancellationToken,
) -> AppResult<String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<ProviderEvent>();
    let adapter = adapter_for(config.api);
    let client = state.http.clone();
    let provider = config.clone();
    let task_cancel = cancel.clone();
    let handle = tokio::spawn(async move {
        adapter
            .stream_chat(&client, &provider, request, tx, task_cancel)
            .await
    });
    let mut text = String::new();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                handle.abort();
                return Err(AppError::cancelled());
            }
            event = rx.recv() => {
                match event {
                    Some(ProviderEvent::Text(delta)) => text.push_str(&delta),
                    Some(_) => {}
                    None => break,
                }
            }
        }
    }
    match handle.await {
        Ok(Ok(())) => Ok(text),
        Ok(Err(err)) => Err(err),
        Err(err) if err.is_cancelled() => Err(AppError::cancelled()),
        Err(err) => Err(AppError::new(
            "compaction",
            "The summarization task ended unexpectedly.",
        )
        .with_detail(err.to_string())),
    }
}

pub fn create_project_subfolder(state: &AppState, chat_id: &str, text: &str) -> AppResult<()> {
    let chat = {
        let db = state.lock_db();
        db::get_chat(&db, chat_id)?
    };
    if chat.folder.is_some() {
        return Ok(());
    }
    if !crate::paths::looks_like_build_request(text) || crate::paths::looks_like_question(text) {
        return Ok(());
    }
    let base = slugify(text, 42);
    let mut candidate = state.paths.default_folder.join(&base);
    let mut counter = 2;
    while candidate.exists() {
        candidate = state.paths.default_folder.join(format!("{base}-{counter}"));
        counter += 1;
        if counter > 100 {
            break;
        }
    }
    std::fs::create_dir_all(&candidate)?;
    let db = state.lock_db();
    db::update_chat_folder(&db, chat_id, &candidate.to_string_lossy())?;
    Ok(())
}

pub fn approve_plan_todos(state: &AppState, chat_id: &str, plan: &str) -> AppResult<Vec<TodoItem>> {
    let mut items = Vec::new();
    for line in plan.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let content = if let Some(rest) = trimmed.strip_prefix("- [ ]") {
            rest.trim()
        } else if let Some(rest) = trimmed.strip_prefix("- [x]") {
            rest.trim()
        } else if let Some(rest) = trimmed.strip_prefix("- ") {
            rest.trim()
        } else if let Some((_, rest)) = trimmed.split_once(". ") {
            if trimmed.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                rest.trim()
            } else {
                continue;
            }
        } else {
            continue;
        };
        if content.is_empty() || content.len() > 160 {
            continue;
        }
        items.push(TodoItem {
            id: uuid::Uuid::new_v4().to_string(),
            content: content.to_string(),
            status: "pending".into(),
        });
        if items.len() >= 12 {
            break;
        }
    }
    if items.is_empty() {
        items.push(TodoItem {
            id: uuid::Uuid::new_v4().to_string(),
            content: "Execute the approved plan".into(),
            status: "pending".into(),
        });
    }
    if let Some(first) = items.first_mut() {
        first.status = "in_progress".into();
    }
    {
        let db = state.lock_db();
        db::replace_todos(&db, chat_id, &items)?;
    }
    Ok(items)
}

pub fn save_inline_image(
    state: &AppState,
    name: &str,
    mime: &str,
    data: &str,
) -> AppResult<AttachmentMeta> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| AppError::new("invalid-image", "The dropped image could not be read."))?;
    if bytes.len() > 10_000_000 {
        return Err(AppError::new(
            "image-too-large",
            "Images must be smaller than 10 MB.",
        ));
    }
    let extension = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        _ => "png",
    };
    let dir = state.paths.data_dir.join("attachments");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.{}", uuid::Uuid::new_v4(), extension));
    std::fs::write(&path, &bytes)?;
    Ok(AttachmentMeta {
        path: path.to_string_lossy().to_string(),
        name: name.to_string(),
        kind: "image".into(),
        size: bytes.len() as u64,
    })
}

pub fn clamp_attachment(path: &str) -> AppResult<AttachmentMeta> {
    let path = PathBuf::from(path);
    let metadata = std::fs::metadata(&path)
        .map_err(|_| AppError::new("attachment-missing", "An attachment could not be found."))?;
    if metadata.len() > 20_000_000 {
        return Err(AppError::new(
            "attachment-too-large",
            "Attachments must be smaller than 20 MB.",
        ));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "attachment".into());
    let kind = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => "image",
        _ => "text",
    };
    Ok(AttachmentMeta {
        path: path.to_string_lossy().to_string(),
        name,
        kind: kind.into(),
        size: metadata.len(),
    })
}

#[allow(dead_code)]
fn _unused(_: PermissionDecision, _: ModelInfo) {}
