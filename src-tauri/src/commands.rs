use crate::agent::{self, permissions, terminal, tools, TurnInput, TurnOptions};
use crate::appinfo;
use crate::browser::{self, BrowserBounds};
use crate::db;
use crate::error::{AppError, AppResult};
use crate::export;
use crate::paths::{self, ensure_folder, relative_display, resolve_path};
use crate::providers::{self, models, ProviderConfig};
use crate::state::{AppState, PermissionReply};
use crate::types::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

fn state_of(state: &State<'_, Arc<AppState>>) -> Arc<AppState> {
    state.inner().clone()
}

#[tauri::command]
pub fn bootstrap(state: State<'_, Arc<AppState>>) -> AppResult<Bootstrap> {
    state.ensure_db_ready()?;
    let db = state.lock_db();
    let settings = db::load_settings(&db);
    let chats = db::list_chats(&db)?;
    let providers = providers::provider_infos(&db);
    let models = providers::all_cached_models(&db);
    let flux_md_loaded = state.paths.default_folder.join("FLUX.md").exists();
    Ok(Bootstrap {
        settings,
        chats,
        providers,
        models,
        app: appinfo::app_info(),
        default_folder: state.paths.default_folder.to_string_lossy().to_string(),
        documents_project: state.paths.documents_project.to_string_lossy().to_string(),
        documents_project_created: state.paths.documents_project_created,
        app_data: state.paths.data_dir.to_string_lossy().to_string(),
        prompt_path: state.paths.prompt_path.to_string_lossy().to_string(),
        flux_md_loaded,
    })
}

#[tauri::command]
pub fn get_app_info() -> AppInfo {
    appinfo::app_info()
}

/// True while an agent turn is running or a background terminal process is
/// still active. The updater uses this to avoid restarting mid-work.
#[tauri::command]
pub fn has_active_work(state: State<'_, Arc<AppState>>) -> bool {
    if let Ok(active) = state.active_turns.lock() {
        if !active.is_empty() {
            return true;
        }
    }
    if let Ok(terminal) = state.terminal.lock() {
        if terminal.values().any(|session| session.status == "running") {
            return true;
        }
    }
    false
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, Arc<AppState>>,
    mut settings: AppSettings,
) -> AppResult<AppSettings> {
    validate_settings(&mut settings);
    {
        let db = state.lock_db();
        if let Some(chat_id) = &settings.last_chat_id {
            if db::get_chat(&db, chat_id).is_err() {
                settings.last_chat_id = None;
            }
        }
        // These fields have dedicated commands. A settings save from the UI must
        // never roll back a key list, model cache choice, recent folder or the
        // last browser address that the backend recorded in the meantime.
        let existing = db::load_settings(&db);
        settings.recent_folders = existing.recent_folders;
        settings.last_browser_url = existing.last_browser_url;
        settings.enabled_models = existing.enabled_models;
        settings.model_effort_overrides = existing.model_effort_overrides;
        settings.recent_folders.retain(|folder| !folder.trim().is_empty());
        settings.recent_folders.truncate(10);
        db::save_settings(&db, &settings)?;
    }
    Ok(settings)
}

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> AppResult<AppSettings> {
    let db = state.lock_db();
    Ok(db::load_settings(&db))
}

fn validate_settings(settings: &mut AppSettings) {
    if !matches!(settings.theme.as_str(), "system" | "dark" | "light") {
        settings.theme = "system".into();
    }
    if !matches!(
        settings.accent.as_str(),
        "default" | "blue" | "purple" | "red" | "white"
    ) {
        settings.accent = "blue".into();
    }
    if !matches!(
        settings.language.as_str(),
        "default" | "en-US" | "pt-BR" | "es-ES"
    ) {
        settings.language = "default".into();
    }
    if !matches!(
        settings.permission_mode.as_str(),
        "ask" | "approve" | "full"
    ) {
        settings.permission_mode = "ask".into();
    }
    if !matches!(
        settings.right_panel_tab.as_str(),
        "todo" | "browser" | "changes" | "terminal"
    ) {
        settings.right_panel_tab = "todo".into();
    }
}

#[tauri::command]
pub fn list_chats(state: State<'_, Arc<AppState>>) -> AppResult<Vec<ChatSummary>> {
    let db = state.lock_db();
    db::list_chats(&db)
}

#[tauri::command]
pub fn create_chat(
    state: State<'_, Arc<AppState>>,
    folder: Option<String>,
) -> AppResult<ChatSummary> {
    let folder = normalize_chat_folder(&state, folder)?;
    let mut summary = {
        let db = state.lock_db();
        db::create_chat(&db, folder.clone())?
    };
    {
        let db = state.lock_db();
        let mut settings = db::load_settings(&db);
        if let Some(folder) = &folder {
            remember_folder(&mut settings, folder);
        }
        settings.last_chat_id = Some(summary.id.clone());
        db::save_settings(&db, &settings)?;
    }
    summary.title = "New chat".into();
    Ok(summary)
}

#[tauri::command]
pub fn get_chat(state: State<'_, Arc<AppState>>, chat_id: String) -> AppResult<ChatDetail> {
    let db = state.lock_db();
    db::chat_detail(&db, &chat_id, &state.paths.default_folder)
}

#[tauri::command]
pub fn rename_chat(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    title: String,
) -> AppResult<()> {
    let db = state.lock_db();
    db::rename_chat(&db, &chat_id, &title)
}

#[tauri::command]
pub fn delete_chat(state: State<'_, Arc<AppState>>, chat_id: String) -> AppResult<()> {
    cancel_chat(&state, &chat_id);
    {
        let db = state.lock_db();
        db::delete_chat(&db, &chat_id)?;
    }
    let checkpoints = state.paths.checkpoints_dir.join(&chat_id);
    if checkpoints.exists() {
        let _ = std::fs::remove_dir_all(checkpoints);
    }
    Ok(())
}

#[tauri::command]
pub fn delete_all_chats(state: State<'_, Arc<AppState>>) -> AppResult<()> {
    if let Ok(cancels) = state.cancels.lock() {
        for token in cancels.values() {
            token.cancel();
        }
    }
    {
        let db = state.lock_db();
        db::delete_all_chats(&db)?;
    }
    if state.paths.checkpoints_dir.exists() {
        let _ = std::fs::remove_dir_all(&state.paths.checkpoints_dir);
        let _ = std::fs::create_dir_all(&state.paths.checkpoints_dir);
    }
    Ok(())
}

#[tauri::command]
pub fn set_chat_folder(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    folder: Option<String>,
) -> AppResult<ChatDetail> {
    let folder = normalize_chat_folder(&state, folder)?;
    {
        let db = state.lock_db();
        match &folder {
            Some(path) => db::update_chat_folder(&db, &chat_id, path)?,
            None => db::clear_chat_folder(&db, &chat_id)?,
        }
        let mut settings = db::load_settings(&db);
        if let Some(path) = &folder {
            remember_folder(&mut settings, path);
        }
        db::save_settings(&db, &settings)?;
    }
    let db = state.lock_db();
    db::chat_detail(&db, &chat_id, &state.paths.default_folder)
}

#[tauri::command]
pub fn set_chat_options(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    plan_mode: Option<bool>,
) -> AppResult<ChatSummary> {
    let db = state.lock_db();
    let chat = db::get_chat(&db, &chat_id)?;
    if let (Some(provider), Some(model)) = (
        provider.filter(|value| !value.trim().is_empty()),
        model.filter(|value| !value.trim().is_empty()),
    ) {
        let models = providers::all_cached_models(&db);
        let info = models::find_model(&models, &provider, &model).ok_or_else(|| {
            AppError::new(
                "model-not-found",
                "That model is no longer available. Choose another one.",
            )
        })?;
        let effort = effort
            .filter(|value| info.effort_levels.iter().any(|level| level == value))
            .or_else(|| {
                if info.effort_levels.iter().any(|level| level == "medium") {
                    Some("medium".to_string())
                } else {
                    info.effort_levels.first().cloned()
                }
            })
            .unwrap_or_else(|| "medium".to_string());
        db::update_chat_model(&db, &chat_id, &provider, &model, &effort)?;
    }
    if let Some(plan) = plan_mode {
        if plan != chat.plan_mode {
            db::update_chat_plan(&db, &chat_id, plan)?;
        }
    }
    db::get_chat(&db, &chat_id)
}

fn normalize_chat_folder(
    state: &AppState,
    folder: Option<String>,
) -> AppResult<Option<String>> {
    let Some(raw) = folder.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };
    let resolved = resolve_path(&state.paths.default_folder, &raw)?;
    ensure_folder(&resolved)?;
    let resolved = paths::canonical_root(&resolved)?;
    let default = paths::canonical_root(&state.paths.default_folder)?;
    if resolved == default {
        Ok(None)
    } else {
        Ok(Some(resolved.to_string_lossy().to_string()))
    }
}

fn remember_folder(settings: &mut AppSettings, folder: &str) {
    settings.recent_folders.retain(|item| item != folder);
    settings.recent_folders.insert(0, folder.to_string());
    settings.recent_folders.truncate(8);
}

fn cancel_chat(state: &AppState, chat_id: &str) {
    if let Ok(cancels) = state.cancels.lock() {
        if let Some(token) = cancels.get(chat_id) {
            token.cancel();
        }
    }
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request: SendMessageRequest,
    channel: Channel<AgentEvent>,
) -> AppResult<()> {
    let state = state_of(&state);
    if request.text.trim().is_empty()
        && request.attachments.is_empty()
        && request.images.is_empty()
    {
        return Err(AppError::new("empty-message", "Write a message first."));
    }
    {
        let db = state.lock_db();
        db::get_chat(&db, &request.chat_id)?;
    }
    if state
        .active_turns
        .lock()
        .map(|active| active.contains(&request.chat_id))
        .unwrap_or(false)
    {
        return Err(AppError::new(
            "turn-running",
            "This chat is already working. Stop it first.",
        ));
    }

    if let Err(err) = agent::create_project_subfolder(&state, &request.chat_id, &request.text) {
        tracing::warn!("could not create project folder: {}", err.message);
    }

    let mut attachments = Vec::new();
    for path in &request.attachments {
        let attachment = agent::clamp_attachment(path)?;
        if !attachments
            .iter()
            .any(|existing: &AttachmentMeta| existing.path == attachment.path)
        {
            attachments.push(attachment);
        }
    }
    for image in &request.images {
        if image.data.trim().is_empty() {
            continue;
        }
        attachments.push(agent::save_inline_image(
            &state,
            &image.name,
            &image.mime,
            &image.data,
        )?);
    }

    let options = TurnOptions {
        provider: request.provider.clone(),
        model: request.model.clone(),
        effort: request.effort.clone(),
        permission_mode: request.permission_mode.clone(),
        plan_mode: request.plan_mode,
    };
    agent::run_turn(
        app,
        state,
        request.chat_id,
        TurnInput {
            text: request.text,
            attachments,
        },
        options,
        channel,
    )
    .await
}

#[tauri::command]
pub fn stop_turn(state: State<'_, Arc<AppState>>, chat_id: String) -> AppResult<()> {
    cancel_chat(&state, &chat_id);
    Ok(())
}

#[tauri::command]
pub fn permission_reply(
    state: State<'_, Arc<AppState>>,
    request_id: String,
    decision: PermissionDecision,
    reason: Option<String>,
) -> AppResult<()> {
    let sender = state
        .permissions
        .lock()
        .map_err(|_| AppError::message("Permission state is unavailable."))?
        .remove(&request_id);
    let Some(sender) = sender else {
        return Err(AppError::new(
            "permission-expired",
            "That permission request is no longer active.",
        ));
    };
    sender
        .send(PermissionReply { decision, reason })
        .map_err(|_| AppError::new("permission-expired", "That permission request is no longer active."))
}

#[tauri::command]
pub fn ask_reply(
    state: State<'_, Arc<AppState>>,
    request_id: String,
    answers: Vec<AskAnswer>,
) -> AppResult<()> {
    let sender = state
        .asks
        .lock()
        .map_err(|_| AppError::message("Question state is unavailable."))?
        .remove(&request_id);
    let Some(sender) = sender else {
        return Err(AppError::new(
            "question-expired",
            "That question is no longer active.",
        ));
    };
    sender
        .send(answers)
        .map_err(|_| AppError::new("question-expired", "That question is no longer active."))
}

#[tauri::command]
pub fn approve_plan(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    plan: String,
) -> AppResult<Vec<TodoItem>> {
    let todos = agent::approve_plan_todos(&state, &chat_id, &plan)?;
    {
        let db = state.lock_db();
        db::update_chat_plan(&db, &chat_id, false)?;
    }
    Ok(todos)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResult {
    pub summary: String,
    pub messages_removed: usize,
}

#[tauri::command]
pub async fn compact_chat(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    provider: String,
    model: String,
) -> AppResult<CompactionResult> {
    let state = state_of(&state);
    if state
        .active_turns
        .lock()
        .map(|active| active.contains(&chat_id))
        .unwrap_or(false)
    {
        return Err(AppError::new(
            "turn-running",
            "Stop the current turn before compacting.",
        ));
    }
    let config = {
        let db = state.lock_db();
        providers::resolve_config(&db, &provider)?
    };
    let model_info = {
        let db = state.lock_db();
        let all = providers::all_cached_models(&db);
        models::find_model(&all, &provider, &model)
    };
    let context = model_info
        .as_ref()
        .and_then(|info| info.context_window)
        .unwrap_or(128_000);
    let cancel = CancellationToken::new();
    let compaction = agent::compact_chat(
        &state,
        &chat_id,
        &config,
        &model,
        context,
        &cancel,
    )
    .await?
    .ok_or_else(|| {
        AppError::new(
            "too-short",
            "This conversation is too short to compact.",
        )
    })?;
    let _ = app.emit(
        "chat-compacted",
        json!({
            "chatId": chat_id,
            "summary": compaction.summary,
            "messagesRemoved": compaction.messages_removed,
        }),
    );
    Ok(CompactionResult {
        summary: compaction.summary,
        messages_removed: compaction.messages_removed,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeDiff {
    pub diff: String,
    pub kind: String,
}

#[tauri::command]
pub fn get_change_diff(
    state: State<'_, Arc<AppState>>,
    change_id: String,
) -> AppResult<ChangeDiff> {
    let db = state.lock_db();
    let (change, old, new) = db::get_change(&db, &change_id)?;
    if change.kind != "file" {
        return Ok(ChangeDiff {
            diff: String::new(),
            kind: change.kind,
        });
    }
    let (diff, _, _) = tools::diff_text(
        old.as_deref().unwrap_or(""),
        new.as_deref().unwrap_or(""),
        &change.relative_path,
    );
    Ok(ChangeDiff {
        diff,
        kind: change.kind,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub restored: usize,
    pub skipped: Vec<String>,
}

fn same_path(a: &str, b: &str) -> bool {
    a.replace('\\', "/")
        .eq_ignore_ascii_case(&b.replace('\\', "/"))
}

#[tauri::command]
pub fn accept_change(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    change_id: String,
) -> AppResult<()> {
    let chat_id = {
        let db = state.lock_db();
        db::get_change(&db, &change_id)?;
        let chat_id = db::change_chat_id(&db, &change_id)?;
        db::set_change_status(&db, &change_id, "accepted")?;
        chat_id
    };
    let _ = app.emit(
        "changes-updated",
        FilesChangedEvent {
            chat_id,
            path: None,
        },
    );
    Ok(())
}

#[tauri::command]
pub fn reject_change(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    change_id: String,
) -> AppResult<RestoreResult> {
    let (change, chat_id, checkpoint) = {
        let db = state.lock_db();
        let (change, _, _) = db::get_change(&db, &change_id)?;
        let chat_id = db::change_chat_id(&db, &change_id)?;
        if state
            .active_turns
            .lock()
            .map(|active| active.contains(&chat_id))
            .unwrap_or(false)
        {
            return Err(AppError::new(
                "turn-running",
                "Stop the current turn before rejecting a change.",
            ));
        }
        let checkpoint = db::checkpoints_for_turn(&db, &chat_id, &change.turn_id)?
            .into_iter()
            .find(|checkpoint| same_path(&checkpoint.path, &change.path));
        (change, chat_id, checkpoint)
    };

    let mut restored = 0usize;
    let mut skipped: Vec<String> = Vec::new();
    match checkpoint {
        Some(checkpoint) => {
            let target = PathBuf::from(&checkpoint.path);
            if checkpoint.existed {
                let result = checkpoint
                    .snapshot_path
                    .as_deref()
                    .map(PathBuf::from)
                    .filter(|snapshot| snapshot.exists())
                    .map(|snapshot| restore_snapshot(&snapshot, &target))
                    .unwrap_or_else(|| {
                        Err(std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "snapshot missing",
                        ))
                    });
                match result {
                    Ok(()) => restored = 1,
                    Err(err) => {
                        tracing::warn!("reject failed for {}: {}", checkpoint.path, err);
                        skipped.push(checkpoint.path.clone());
                    }
                }
            } else if permissions::is_catastrophic_delete(&target) {
                skipped.push(checkpoint.path.clone());
            } else {
                match remove_path(&target) {
                    Ok(()) => restored = 1,
                    Err(err) => {
                        tracing::warn!("reject failed for {}: {}", checkpoint.path, err);
                        skipped.push(checkpoint.path.clone());
                    }
                }
            }
        }
        None => skipped.push(change.path.clone()),
    }

    if restored > 0 {
        let db = state.lock_db();
        let _ = db::set_change_status(&db, &change.id, "reverted");
    }
    let _ = app.emit(
        "changes-updated",
        FilesChangedEvent {
            chat_id: chat_id.clone(),
            path: Some(change.path.clone()),
        },
    );
    Ok(RestoreResult { restored, skipped })
}

#[tauri::command]
pub fn restore_turn(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    turn_id: String,
) -> AppResult<RestoreResult> {
    if state
        .active_turns
        .lock()
        .map(|active| active.contains(&chat_id))
        .unwrap_or(false)
    {
        return Err(AppError::new(
            "turn-running",
            "Stop the current turn before restoring files.",
        ));
    }
    let db = state.lock_db();
    let checkpoints = db::checkpoints_for_turn(&db, &chat_id, &turn_id)?;
    let changes = db::changes_for_turn(&db, &chat_id, &turn_id)?;
    drop(db);

    let mut restored = 0usize;
    let mut skipped: Vec<String> = Vec::new();
    let mut restored_paths: Vec<String> = Vec::new();
    for checkpoint in &checkpoints {
        let target = PathBuf::from(&checkpoint.path);
        if checkpoint.existed {
            let Some(snapshot) = checkpoint.snapshot_path.as_deref().map(PathBuf::from) else {
                skipped.push(checkpoint.path.clone());
                continue;
            };
            if !snapshot.exists() {
                skipped.push(checkpoint.path.clone());
                continue;
            }
            match restore_snapshot(&snapshot, &target) {
                Ok(()) => {
                    restored += 1;
                    restored_paths.push(checkpoint.path.clone());
                }
                Err(err) => {
                    tracing::warn!("restore failed for {}: {}", checkpoint.path, err);
                    skipped.push(checkpoint.path.clone());
                }
            }
        } else {
            if permissions::is_catastrophic_delete(&target) {
                skipped.push(checkpoint.path.clone());
                continue;
            }
            match remove_path(&target) {
                Ok(()) => {
                    restored += 1;
                    restored_paths.push(checkpoint.path.clone());
                }
                Err(err) => {
                    tracing::warn!("remove failed for {}: {}", checkpoint.path, err);
                    skipped.push(checkpoint.path.clone());
                }
            }
        }
    }

    {
        let db = state.lock_db();
        for change in &changes {
            if !restored_paths.iter().any(|path| path == &change.path) {
                continue;
            }
            let _ = db::set_change_status(&db, &change.id, "reverted");
        }
    }
    let _ = app.emit(
        "changes-updated",
        FilesChangedEvent {
            chat_id: chat_id.clone(),
            path: None,
        },
    );
    let _ = app.emit(
        "files-restored",
        json!({ "chatId": chat_id, "restored": restored, "skipped": skipped.clone() }),
    );
    Ok(RestoreResult { restored, skipped })
}

fn restore_snapshot(snapshot: &Path, target: &Path) -> std::io::Result<()> {
    let metadata = std::fs::metadata(snapshot)?;
    if metadata.is_dir() {
        remove_path(target)?;
        copy_dir_all(snapshot, target)?;
    } else {
        if target.is_dir() {
            std::fs::remove_dir_all(target)?;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(snapshot, target)?;
    }
    Ok(())
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let metadata = std::fs::metadata(path)?;
    if metadata.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn terminal_start(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    command: String,
    cwd: Option<String>,
) -> AppResult<TerminalSessionInfo> {
    let state = state_of(&state);
    if command.trim().is_empty() {
        return Err(AppError::new("empty-command", "Type a command first."));
    }
    let root = {
        let db = state.lock_db();
        let chat = db::get_chat(&db, &chat_id)?;
        chat.folder
            .map(PathBuf::from)
            .unwrap_or_else(|| state.paths.default_folder.clone())
    };
    let working = match cwd.filter(|value| !value.trim().is_empty()) {
        Some(raw) => resolve_path(&root, &raw)?,
        None => root,
    };
    ensure_folder(&working)?;
    let result = terminal::start_process(
        app,
        state.clone(),
        terminal::ProcessRequest {
            chat_id: chat_id.clone(),
            title: None,
            command,
            cwd: working.to_string_lossy().to_string(),
            timeout_ms: 30 * 60 * 1000,
            background: true,
            cancel: None,
        },
    )
    .await?;
    let db = state.lock_db();
    let sessions = db::list_terminal_sessions(&db, &chat_id)?;
    sessions
        .into_iter()
        .find(|session| session.id == result.session_id)
        .ok_or_else(|| AppError::new("terminal", "The terminal session could not be loaded."))
}

#[tauri::command]
pub fn terminal_list(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
) -> AppResult<Vec<TerminalSessionInfo>> {
    let db = state.lock_db();
    db::list_terminal_sessions(&db, &chat_id)
}

#[tauri::command]
pub fn terminal_output(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<String> {
    Ok(terminal::session_output_for(&state, &session_id).unwrap_or_default())
}

#[tauri::command]
pub fn terminal_stop(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<()> {
    terminal::stop_session(&app, state.inner().as_ref(), &session_id)
}

#[tauri::command]
pub fn terminal_clear(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<()> {
    if let Ok(mut map) = state.terminal.lock() {
        if let Some(runtime) = map.get_mut(&session_id) {
            runtime.output.clear();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn list_providers(state: State<'_, Arc<AppState>>) -> AppResult<Vec<ProviderInfo>> {
    let db = state.lock_db();
    Ok(providers::provider_infos(&db))
}

#[tauri::command]
pub fn all_models(state: State<'_, Arc<AppState>>) -> AppResult<Vec<ModelInfo>> {
    let db = state.lock_db();
    Ok(providers::all_cached_models(&db))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectResult {
    pub provider: ProviderInfo,
    pub models: Vec<ModelInfo>,
    pub selected: Vec<String>,
}

struct FetchedModels {
    models: Vec<ModelInfo>,
    selected: Vec<String>,
}

async fn fetch_and_cache_models(
    state: &AppState,
    provider: &ProviderInfo,
    config: &ProviderConfig,
) -> AppResult<FetchedModels> {
    let adapter = providers::adapter_for(config.api);
    let remote = adapter.list_models(&state.http, config).await?;
    let filtered: Vec<models::RemoteModel> = remote
        .into_iter()
        .filter(|model| models::is_chat_model(&provider.id, model))
        .collect();
    if filtered.is_empty() {
        return Err(AppError::new(
            "no-models",
            format!(
                "{} accepted the connection but returned no chat models.",
                provider.name
            ),
        ));
    }
    let overrides = {
        let db = state.lock_db();
        db::load_settings(&db).model_effort_overrides
    };
    let normalized: Vec<ModelInfo> = filtered
        .into_iter()
        .map(|remote| models::normalize_model(provider, remote, &overrides))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let normalized: Vec<ModelInfo> = normalized
        .into_iter()
        .filter(|model| seen.insert(model.id.clone()))
        .collect();

    let mut selected;
    {
        let db = state.lock_db();
        db::cache_provider_models(&db, &provider.id, &normalized)?;
        let mut settings = db::load_settings(&db);
        let ids: Vec<String> = normalized.iter().map(|model| model.id.clone()).collect();
        selected = match settings.enabled_models.get(&provider.id) {
            Some(existing) => {
                let filtered: Vec<String> = existing
                    .iter()
                    .filter(|id| ids.contains(id))
                    .cloned()
                    .collect();
                filtered
            }
            None => {
                let picked = models::preselect(&provider.id, &normalized);
                settings
                    .enabled_models
                    .insert(provider.id.clone(), picked.clone());
                picked
            }
        };
        if selected.is_empty() && !settings.enabled_models.contains_key(&provider.id) {
            selected = models::preselect(&provider.id, &normalized);
        }
        settings
            .enabled_models
            .insert(provider.id.clone(), selected.clone());
        db::save_settings(&db, &settings)?;
    }
    Ok(FetchedModels {
        models: normalized,
        selected,
    })
}

#[tauri::command]
pub async fn connect_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    api_key: String,
) -> AppResult<ConnectResult> {
    let state = state_of(&state);
    let key = api_key.trim();
    if key.is_empty() {
        return Err(AppError::new("missing-key", "Paste an API key first."));
    }
    let def = providers::builtin(&provider_id)
        .ok_or_else(|| AppError::new("provider-not-found", "That provider is not built in."))?;
    if providers::is_custom_id(&provider_id) {
        return Err(AppError::new(
            "provider-invalid",
            "Use Add provider for custom providers.",
        ));
    }
    let config = ProviderConfig {
        id: def.id.to_string(),
        name: def.name.to_string(),
        api: def.api,
        base_url: def.base_url.to_string(),
        api_key: key.to_string(),
        is_custom: false,
    };
    let provider = providers::builtin_info(def, true, &[]);
    let fetched = fetch_and_cache_models(&state, &provider, &config).await?;
    providers::keys::set_key(&provider_id, key)?;
    let provider = {
        let db = state.lock_db();
        providers::provider_infos(&db)
            .into_iter()
            .find(|info| info.id == provider_id)
            .unwrap_or(provider)
    };
    Ok(ConnectResult {
        provider,
        models: fetched.models,
        selected: fetched.selected,
    })
}

#[tauri::command]
pub async fn refresh_provider_models(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    provider_id: String,
) -> AppResult<Vec<ModelInfo>> {
    let state = state_of(&state);
    let (provider, config) = {
        let db = state.lock_db();
        let provider = providers::provider_infos(&db)
            .into_iter()
            .find(|info| info.id == provider_id)
            .ok_or_else(|| {
                AppError::new("provider-not-found", "That provider no longer exists.")
            })?;
        let config = providers::resolve_config(&db, &provider_id)?;
        (provider, config)
    };
    let fetched = fetch_and_cache_models(&state, &provider, &config).await?;
    let _ = app.emit(
        "provider-models-updated",
        ModelUpdateEvent {
            provider_id: provider_id.clone(),
        },
    );
    Ok(fetched.models)
}

#[tauri::command]
pub fn disconnect_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
) -> AppResult<Vec<ProviderInfo>> {
    if providers::is_custom_id(&provider_id) {
        return Err(AppError::new(
            "provider-custom",
            "Remove a custom provider instead of disconnecting it.",
        ));
    }
    providers::keys::delete_key(&provider_id)?;
    let db = state.lock_db();
    Ok(providers::provider_infos(&db))
}

fn search_provider_infos() -> Vec<SearchProviderInfo> {
    providers::search::PROVIDERS
        .iter()
        .map(|def| SearchProviderInfo {
            id: def.id.to_string(),
            name: def.name.to_string(),
            key_url: def.key_url.to_string(),
            connected: providers::search::active_key(def.id).is_some(),
        })
        .collect()
}

#[tauri::command]
pub fn get_search_providers() -> Vec<SearchProviderInfo> {
    search_provider_infos()
}

async fn validate_search_key(state: &AppState, id: &str, key: &str) -> AppResult<()> {
    let response = if id == "brave" {
        state
            .http
            .get("https://api.search.brave.com/res/v1/web/search")
            .header("X-Subscription-Token", key)
            .header("Accept", "application/json")
            .query(&[("q", "Flux Code"), ("count", "1")])
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .map_err(AppError::net)?
    } else {
        state
            .http
            .post("https://api.tavily.com/search")
            .json(&json!({
                "api_key": key,
                "query": "Flux Code",
                "max_results": 1,
                "search_depth": "basic"
            }))
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .map_err(AppError::net)?
    };
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    if matches!(status.as_u16(), 401 | 403) {
        return Err(AppError::new(
            "invalid-key",
            "That key was not accepted by the search provider.",
        ));
    }
    Err(AppError::new(
        "search-provider",
        format!("The search provider returned HTTP {}.", status.as_u16()),
    ))
}

#[tauri::command]
pub async fn connect_search_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    api_key: String,
) -> AppResult<Vec<SearchProviderInfo>> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(AppError::new("missing-key", "Paste an API key first."));
    }
    let def = providers::search::find(&provider_id).ok_or_else(|| {
        AppError::new("provider-not-found", "That search provider is not supported.")
    })?;
    validate_search_key(state.inner().as_ref(), def.id, key).await?;
    providers::search::set_key(def.id, key)?;
    Ok(search_provider_infos())
}

#[tauri::command]
pub fn disconnect_search_provider(provider_id: String) -> AppResult<Vec<SearchProviderInfo>> {
    let def = providers::search::find(&provider_id).ok_or_else(|| {
        AppError::new("provider-not-found", "That search provider is not supported.")
    })?;
    providers::search::delete_key(def.id)?;
    Ok(search_provider_infos())
}

#[tauri::command]
pub async fn add_custom_provider(
    state: State<'_, Arc<AppState>>,
    name: String,
    base_url: String,
    api_key: Option<String>,
) -> AppResult<ConnectResult> {
    let state = state_of(&state);
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::new("invalid-name", "Give the provider a name."));
    }
    let base_url = normalize_base_url(&base_url)?;
    let key = api_key.unwrap_or_default().trim().to_string();
    let id = format!("custom:{}", uuid::Uuid::new_v4());
    let provider = ProviderInfo {
        id: id.clone(),
        name: name.clone(),
        kind: "custom".into(),
        base_url: Some(base_url.clone()),
        key_url: None,
        connected: true,
        model_count: 0,
    };
    let config = ProviderConfig {
        id: id.clone(),
        name: name.clone(),
        api: providers::ApiKind::OpenAi,
        base_url: base_url.clone(),
        api_key: key.clone(),
        is_custom: true,
    };
    let fetched = fetch_and_cache_models(&state, &provider, &config).await;
    {
        let db = state.lock_db();
        db::insert_custom_provider(&db, &id, &name, &base_url)?;
    }
    if !key.is_empty() {
        providers::keys::set_key(&id, &key)?;
    }
    let (models, selected) = match fetched {
        Ok(fetched) => (fetched.models, fetched.selected),
        Err(err) => {
            tracing::warn!(
                "custom provider model list failed; manual models can be added: {}",
                err.message
            );
            (Vec::new(), Vec::new())
        }
    };
    let provider = {
        let db = state.lock_db();
        providers::provider_infos(&db)
            .into_iter()
            .find(|info| info.id == id)
            .unwrap_or(provider)
    };
    Ok(ConnectResult {
        provider,
        models,
        selected,
    })
}

#[tauri::command]
pub async fn update_custom_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    name: String,
    base_url: String,
    api_key: Option<String>,
) -> AppResult<ConnectResult> {
    let state = state_of(&state);
    if !providers::is_custom_id(&provider_id) {
        return Err(AppError::new(
            "provider-invalid",
            "Only custom providers can be edited here.",
        ));
    }
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::new("invalid-name", "Give the provider a name."));
    }
    let base_url = normalize_base_url(&base_url)?;
    let key = match api_key {
        Some(value) => value.trim().to_string(),
        None => providers::keys::get_key(&provider_id)?.unwrap_or_default(),
    };
    let provider = ProviderInfo {
        id: provider_id.clone(),
        name: name.clone(),
        kind: "custom".into(),
        base_url: Some(base_url.clone()),
        key_url: None,
        connected: true,
        model_count: 0,
    };
    let config = ProviderConfig {
        id: provider_id.clone(),
        name: name.clone(),
        api: providers::ApiKind::OpenAi,
        base_url: base_url.clone(),
        api_key: key.clone(),
        is_custom: true,
    };
    let fetched = fetch_and_cache_models(&state, &provider, &config).await;
    {
        let db = state.lock_db();
        db::update_custom_provider(&db, &provider_id, &name, &base_url)?;
    }
    if key.is_empty() {
        let _ = providers::keys::delete_key(&provider_id);
    } else {
        providers::keys::set_key(&provider_id, &key)?;
    }
    let (models, selected) = match fetched {
        Ok(fetched) => (fetched.models, fetched.selected),
        Err(err) => {
            tracing::warn!(
                "custom provider model list failed; keeping the saved provider: {}",
                err.message
            );
            let db = state.lock_db();
            (
                db::cached_provider_models(&db, &provider_id).unwrap_or_default(),
                db::load_settings(&db)
                    .enabled_models
                    .get(&provider_id)
                    .cloned()
                    .unwrap_or_default(),
            )
        }
    };
    let provider = {
        let db = state.lock_db();
        providers::provider_infos(&db)
            .into_iter()
            .find(|info| info.id == provider_id)
            .unwrap_or(provider)
    };
    Ok(ConnectResult {
        provider,
        models,
        selected,
    })
}

#[tauri::command]
pub fn remove_custom_provider(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
) -> AppResult<Vec<ProviderInfo>> {
    if !providers::is_custom_id(&provider_id) {
        return Err(AppError::new(
            "provider-invalid",
            "Only custom providers can be removed.",
        ));
    }
    {
        let db = state.lock_db();
        let uses: i64 = db.query_row(
            "SELECT COUNT(*) FROM chats WHERE provider = ?1",
            rusqlite::params![provider_id],
            |row| row.get(0),
        )?;
        if uses > 0 {
            return Err(AppError::new(
                "provider-in-use",
                "Switch the chats that use this provider to another model first.",
            ));
        }
        db::delete_custom_provider(&db, &provider_id)?;
        let _ = providers::keys::delete_key(&provider_id);
        let mut settings = db::load_settings(&db);
        settings.enabled_models.remove(&provider_id);
        settings
            .model_effort_overrides
            .retain(|key, _| !key.starts_with(&format!("{provider_id}:")));
        let _ = db::save_settings(&db, &settings);
    }
    let db = state.lock_db();
    Ok(providers::provider_infos(&db))
}

fn normalize_base_url(raw: &str) -> AppResult<String> {
    let value = raw.trim().trim_end_matches('/');
    if value.is_empty() {
        return Err(AppError::new("invalid-url", "Enter the provider's base URL."));
    }
    let parsed = url::Url::parse(value)
        .map_err(|_| AppError::new("invalid-url", "That base URL is not valid."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::new(
            "invalid-url",
            "The base URL must start with http:// or https://.",
        ));
    }
    Ok(parsed.to_string().trim_end_matches('/').to_string())
}

#[tauri::command]
pub fn add_manual_model(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    model_id: String,
    name: String,
) -> AppResult<Vec<ModelInfo>> {
    let model_id = model_id.trim().to_string();
    if model_id.is_empty() {
        return Err(AppError::new("missing-model", "Type the model ID."));
    }
    let name = {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            model_id.clone()
        } else {
            trimmed.to_string()
        }
    };
    let (provider, overrides) = {
        let db = state.lock_db();
        let provider = providers::provider_infos(&db)
            .into_iter()
            .find(|info| info.id == provider_id)
            .ok_or_else(|| {
                AppError::new("provider-not-found", "That provider no longer exists.")
            })?;
        let overrides = db::load_settings(&db).model_effort_overrides;
        (provider, overrides)
    };
    if !providers::is_custom_id(&provider_id) && providers::builtin(&provider_id).is_none() {
        return Err(AppError::new(
            "provider-not-found",
            "That provider no longer exists.",
        ));
    }
    let normalized = models::normalize_model(
        &provider,
        models::RemoteModel {
            id: model_id.clone(),
            name: Some(name),
            context: None,
            tools: Some(true),
            vision: None,
            effort: None,
            raw: json!({ "id": model_id, "manual": true }),
        },
        &overrides,
    );
    let cached = {
        let db = state.lock_db();
        let mut cached = db::cached_provider_models(&db, &provider_id).unwrap_or_default();
        cached.retain(|model| model.id != normalized.id);
        cached.push(normalized.clone());
        db::cache_provider_models(&db, &provider_id, &cached)?;
        let mut settings = db::load_settings(&db);
        let enabled = settings
            .enabled_models
            .entry(provider_id.clone())
            .or_default();
        if !enabled.contains(&normalized.id) {
            enabled.push(normalized.id.clone());
        }
        db::save_settings(&db, &settings)?;
        cached
    };
    let _ = app.emit(
        "provider-models-updated",
        ModelUpdateEvent {
            provider_id: provider_id.clone(),
        },
    );
    Ok(cached)
}

#[tauri::command]
pub fn set_enabled_models(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    model_ids: Vec<String>,
) -> AppResult<AppSettings> {
    let db = state.lock_db();
    let cached = db::cached_provider_models(&db, &provider_id)?;
    let existing: std::collections::HashSet<String> =
        cached.into_iter().map(|model| model.id).collect();
    let filtered: Vec<String> = model_ids
        .into_iter()
        .filter(|id| existing.contains(id))
        .collect();
    let mut settings = db::load_settings(&db);
    settings.enabled_models.insert(provider_id, filtered);
    db::save_settings(&db, &settings)?;
    Ok(settings)
}

#[tauri::command]
pub fn set_effort_override(
    state: State<'_, Arc<AppState>>,
    provider_id: String,
    model_id: String,
    enabled: bool,
) -> AppResult<Vec<ModelInfo>> {
    let db = state.lock_db();
    let provider = providers::provider_infos(&db)
        .into_iter()
        .find(|info| info.id == provider_id)
        .ok_or_else(|| AppError::new("provider-not-found", "That provider no longer exists."))?;
    let mut cached = db::cached_provider_models(&db, &provider_id)?;
    {
        let Some(model) = cached.iter_mut().find(|model| model.id == model_id) else {
            return Err(AppError::new("model-not-found", "That model no longer exists."));
        };
        model.supports_effort = enabled;
        if enabled {
            if model.effort_levels.is_empty() {
                model.effort_levels = vec!["low".into(), "medium".into(), "high".into()];
            }
        } else {
            model.effort_levels.clear();
        }
    }
    db::cache_provider_models(&db, &provider_id, &cached)?;
    let mut settings = db::load_settings(&db);
    let key = format!("{}:{}", provider.id, model_id);
    if enabled {
        settings.model_effort_overrides.insert(key, true);
    } else {
        settings.model_effort_overrides.insert(key, false);
    }
    db::save_settings(&db, &settings)?;
    Ok(cached)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: i64,
}

#[tauri::command]
pub fn search_files(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    query: String,
) -> AppResult<Vec<FileItem>> {
    let root = {
        let db = state.lock_db();
        let chat = db::get_chat(&db, &chat_id)?;
        chat.folder
            .map(PathBuf::from)
            .unwrap_or_else(|| state.paths.default_folder.clone())
    };
    if !root.exists() {
        return Ok(Vec::new());
    }
    let query = query.trim().trim_start_matches('@').to_ascii_lowercase();
    let mut builder = ignore::WalkBuilder::new(&root);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .parents(true)
        .follow_links(false)
        .max_depth(Some(14));
    const SKIP: &[&str] = &[
        "node_modules",
        ".git",
        "target",
        ".next",
        "dist",
        "build",
        "coverage",
        "vendor",
        ".turbo",
        ".venv",
        "__pycache__",
    ];
    builder.filter_entry(move |entry| {
        let name = entry.file_name().to_string_lossy();
        !(entry.file_type().map(|t| t.is_dir()).unwrap_or(false) && SKIP.contains(&name.as_ref()))
    });
    let mut items: Vec<FileItem> = Vec::new();
    for entry in builder.build().take(12_000) {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        let relative = relative_display(&root, path);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| relative.clone());
        let lower = relative.to_ascii_lowercase();
        if !query.is_empty() && !lower.contains(&query) {
            continue;
        }
        let metadata = entry.metadata().ok();
        let size = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
        let modified = metadata
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        items.push(FileItem {
            path: relative,
            name,
            size,
            modified,
        });
        if items.len() >= 80 {
            break;
        }
    }
    if query.is_empty() {
        items.sort_by(|a, b| b.modified.cmp(&a.modified));
    } else {
        items.sort_by(|a, b| {
            let a_name = a.name.to_ascii_lowercase();
            let b_name = b.name.to_ascii_lowercase();
            let a_rank = if a_name.starts_with(&query) { 0 } else { 1 };
            let b_rank = if b_name.starts_with(&query) { 0 } else { 1 };
            a_rank
                .cmp(&b_rank)
                .then(a.path.len().cmp(&b.path.len()))
                .then(a.path.cmp(&b.path))
        });
    }
    items.truncate(40);
    Ok(items)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FluxMdInfo {
    pub path: String,
    pub content: String,
    pub exists: bool,
}

#[tauri::command]
pub fn read_flux_md(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
) -> AppResult<FluxMdInfo> {
    let root = {
        let db = state.lock_db();
        let chat = db::get_chat(&db, &chat_id)?;
        chat.folder
            .map(PathBuf::from)
            .unwrap_or_else(|| state.paths.default_folder.clone())
    };
    let path = root.join("FLUX.md");
    let exists = path.exists();
    let content = if exists {
        std::fs::read_to_string(&path).unwrap_or_default()
    } else {
        String::new()
    };
    Ok(FluxMdInfo {
        path: path.to_string_lossy().to_string(),
        content,
        exists,
    })
}

#[tauri::command]
pub fn write_flux_md(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    content: String,
) -> AppResult<FluxMdInfo> {
    let root = {
        let db = state.lock_db();
        let chat = db::get_chat(&db, &chat_id)?;
        chat.folder
            .map(PathBuf::from)
            .unwrap_or_else(|| state.paths.default_folder.clone())
    };
    std::fs::create_dir_all(&root)?;
    let path = root.join("FLUX.md");
    paths::temp_write_atomic(&path, content.as_bytes())?;
    Ok(FluxMdInfo {
        path: path.to_string_lossy().to_string(),
        content,
        exists: true,
    })
}

#[tauri::command]
pub fn export_chat(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    path: Option<String>,
) -> AppResult<ChatExport> {
    let db = state.lock_db();
    let export = export::chat_markdown(&db, &chat_id, &state.paths.default_folder)?;
    drop(db);
    if let Some(path) = path {
        let target = PathBuf::from(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, export.markdown.as_bytes())?;
    }
    Ok(export)
}

#[tauri::command]
pub fn open_path(path: String) -> AppResult<()> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(AppError::new("missing-path", "That path does not exist."));
    }
    open::that_detached(&target)
        .map_err(|err| AppError::new("open-path", "Flux could not open that path.").with_detail(err.to_string()))
}

#[tauri::command]
pub fn reveal_path(path: String) -> AppResult<()> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(AppError::new("missing-path", "That path does not exist."));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", target.to_string_lossy()))
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|err| {
                AppError::new("open-path", "Flux could not open Explorer.").with_detail(err.to_string())
            })?;
    }
    #[cfg(not(windows))]
    {
        open::that_detached(target.parent().unwrap_or(&target)).map_err(|err| {
            AppError::new("open-path", "Flux could not open the folder.").with_detail(err.to_string())
        })?;
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_show(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    url: Option<String>,
    bounds: BrowserBounds,
) -> AppResult<String> {
    browser::show(&app, state.inner().as_ref(), url, bounds).await?;
    Ok(browser::current_url(&app).unwrap_or_default())
}

#[tauri::command]
pub async fn browser_set_bounds(
    app: AppHandle,
    bounds: BrowserBounds,
) -> AppResult<()> {
    browser::set_bounds(&app, bounds)
}

#[tauri::command]
pub async fn browser_hide(app: AppHandle) -> AppResult<()> {
    browser::hide(&app)
}

#[tauri::command]
pub async fn browser_navigate(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    url: String,
) -> AppResult<String> {
    browser::navigate(&app, &state, &url)
}

#[tauri::command]
pub async fn browser_reload(app: AppHandle) -> AppResult<()> {
    browser::reload(&app)
}

#[tauri::command]
pub async fn browser_history(app: AppHandle, direction: String) -> AppResult<()> {
    browser::history(&app, &direction)
}

#[tauri::command]
pub async fn browser_state(app: AppHandle) -> AppResult<Option<String>> {
    Ok(browser::current_url(&app))
}

#[tauri::command]
pub fn default_folder(state: State<'_, Arc<AppState>>) -> String {
    state.paths.default_folder.to_string_lossy().to_string()
}

#[tauri::command]
pub fn path_exists(path: String) -> bool {
    Path::new(&path).exists()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTextFileRequest {
    pub path: String,
    pub content: String,
}

#[tauri::command]
pub fn save_text_file(request: SaveTextFileRequest) -> AppResult<()> {
    let path = PathBuf::from(&request.path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, request.content.as_bytes())?;
    Ok(())
}
