use crate::agent::permissions::{
    ensure_permission, is_catastrophic_command, is_catastrophic_delete, is_high_risk_command,
    is_sensitive_path, PermissionCheck,
};
use crate::agent::terminal::{first_line, start_process, tail, ProcessRequest};
use crate::error::{AppError, AppResult};
use crate::paths::{is_inside, relative_display, resolve_path, temp_write_atomic};
use crate::providers::ToolDefinition;
use crate::state::AppState;
use crate::types::{
    AgentEvent, AskOption, AskQuestion, AskRequest, BrowserAutoOpen, FilesChangedEvent, TodoItem,
};
use globset::Glob;
use ignore::WalkBuilder;
use serde_json::{json, Value};
use similar::TextDiff;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

pub struct ToolContext {
    pub app: AppHandle,
    pub state: Arc<AppState>,
    pub chat_id: String,
    pub turn_id: String,
    pub root: PathBuf,
    pub permission_mode: String,
    pub channel: Channel<AgentEvent>,
    pub cancel: CancellationToken,
    pub plan_mode: bool,
}

#[derive(Debug, Clone)]
pub struct ToolOutcome {
    pub ok: bool,
    pub result: String,
    pub error: Option<String>,
    pub diff: Option<String>,
    pub additions: u64,
    pub deletions: u64,
    pub meta: Value,
}

impl ToolOutcome {
    fn ok(result: impl Into<String>) -> Self {
        Self {
            ok: true,
            result: result.into(),
            error: None,
            diff: None,
            additions: 0,
            deletions: 0,
            meta: Value::Null,
        }
    }

    fn error(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            ok: false,
            result: format!("Error: {message}"),
            error: Some(message),
            diff: None,
            additions: 0,
            deletions: 0,
            meta: Value::Null,
        }
    }

    fn with_diff(mut self, diff: Option<String>, additions: u64, deletions: u64) -> Self {
        self.diff = diff;
        self.additions = additions;
        self.deletions = deletions;
        self
    }
}

pub fn definitions(plan_mode: bool) -> Vec<ToolDefinition> {
    let mut tools = vec![
        ToolDefinition {
            name: "read_file".into(),
            description: "Read a text file in the working folder. Returns numbered lines. Read a file before editing it.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path, absolute or relative to the working folder." },
                    "start_line": { "type": "integer", "description": "Optional first line, 1-based." },
                    "end_line": { "type": "integer", "description": "Optional last line, inclusive." }
                },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "list_dir".into(),
            description: "List the immediate contents of a folder. Folders end with a slash. Use search for content.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Folder path. Defaults to the working folder." }
                }
            }),
        },
        ToolDefinition {
            name: "search".into(),
            description: "Search file contents in the working folder, respecting .gitignore. Returns path:line matches. Use it to locate symbols and text before reading files.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Text or regular expression to find." },
                    "path": { "type": "string", "description": "Optional subfolder to search." },
                    "glob": { "type": "string", "description": "Optional file glob, for example *.tsx." },
                    "regex": { "type": "boolean", "description": "Treat pattern as a Rust regular expression. Defaults to false (literal, case-insensitive)." }
                },
                "required": ["pattern"]
            }),
        },
    ];

    if !plan_mode {
        tools.extend([
            ToolDefinition {
                name: "write_file".into(),
                description: "Create a file or replace its full contents. Creates parent folders. Use edit_file for small changes to existing files.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "File path." },
                        "content": { "type": "string", "description": "Full file contents." }
                    },
                    "required": ["path", "content"]
                }),
            },
            ToolDefinition {
                name: "edit_file".into(),
                description: "Replace an exact block of text in a file. old_text must match the file exactly, including whitespace. Read the file first. If old_text is not unique, provide more context or set replace_all.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "File path." },
                        "old_text": { "type": "string", "description": "Exact text to replace." },
                        "new_text": { "type": "string", "description": "Replacement text." },
                        "replace_all": { "type": "boolean", "description": "Replace every occurrence instead of requiring a unique match." }
                    },
                    "required": ["path", "old_text", "new_text"]
                }),
            },
            ToolDefinition {
                name: "create_dir".into(),
                description: "Create a folder, including missing parents.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Folder path." }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "move_path".into(),
                description: "Move or rename a file or folder. The destination must not already exist.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "from": { "type": "string", "description": "Existing path." },
                        "to": { "type": "string", "description": "New path." }
                    },
                    "required": ["from", "to"]
                }),
            },
            ToolDefinition {
                name: "delete_path".into(),
                description: "Delete a file or folder and everything inside it. The user must approve this. Prefer deleting individual files.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to remove." }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "run_command".into(),
                description: "Run a PowerShell command in the working folder. Streams output to the Terminal tab. Set background to true for dev servers and other long-running processes. The user must approve commands in Ask mode.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "PowerShell command to run." },
                        "cwd": { "type": "string", "description": "Optional working folder. Defaults to the chat's working folder." },
                        "timeout_ms": { "type": "integer", "description": "Optional timeout in milliseconds for foreground commands. Default 120000, max 600000." },
                        "background": { "type": "boolean", "description": "Start the command and return without waiting. Use for dev servers." }
                    },
                    "required": ["command"]
                }),
            },
            ToolDefinition {
                name: "browser_open".into(),
                description: "Open a URL or a local HTML file in the Browser tab. Use it to show a preview of what you built.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "http(s) URL or a path to a local HTML file." }
                    },
                    "required": ["url"]
                }),
            },
            ToolDefinition {
                name: "web_fetch".into(),
                description: "Fetch a public http(s) page and return its text. Needs approval in Ask mode.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Public http(s) URL." }
                    },
                    "required": ["url"]
                }),
            },
        ]);
        if web_search_configured() {
            tools.push(ToolDefinition {
                name: "web_search".into(),
                description: "Search the public web and return result titles, URLs and snippets. Needs approval in Ask mode.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query." }
                    },
                    "required": ["query"]
                }),
            });
        }
    }

    tools.push(ToolDefinition {
        name: "todo_write".into(),
        description: "Replace the chat's to-do list. Use 3 to 7 short, concrete items. Exactly one item may be in_progress at a time. Statuses: pending, in_progress, done.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "todos": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "content": { "type": "string" },
                            "status": { "type": "string", "enum": ["pending", "in_progress", "done"] }
                        },
                        "required": ["content", "status"]
                    }
                }
            },
            "required": ["todos"]
        }),
    });

    tools.push(ToolDefinition {
        name: "ask_user".into(),
        description: "Ask the user one or more clarifying questions and wait for the answers. Each question has 2 to 4 options plus an Other field. Use this instead of guessing when a choice materially changes the work.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "header": { "type": "string", "description": "Very short label, at most 30 characters." },
                            "question": { "type": "string" },
                            "options": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": { "type": "string" },
                                        "description": { "type": "string" }
                                    },
                                    "required": ["label"]
                                }
                            },
                            "multiple": { "type": "boolean" }
                        },
                        "required": ["header", "question", "options"]
                    }
                }
            },
            "required": ["questions"]
        }),
    });

    tools
}

pub async fn execute(ctx: &ToolContext, name: &str, args: &Value) -> AppResult<ToolOutcome> {
    if ctx.plan_mode && matches!(name, "write_file" | "edit_file" | "create_dir" | "move_path" | "delete_path" | "run_command" | "browser_open" | "web_fetch" | "web_search") {
        return Ok(ToolOutcome::error(
            "Plan mode only allows reading tools, ask_user and todo_write. Present a plan instead.",
        ));
    }
    match name {
        "read_file" => read_file(ctx, args).await,
        "list_dir" => list_dir(ctx, args).await,
        "search" => search(ctx, args).await,
        "write_file" => write_file(ctx, args).await,
        "edit_file" => edit_file(ctx, args).await,
        "create_dir" => create_dir(ctx, args).await,
        "move_path" => move_path(ctx, args).await,
        "delete_path" => delete_path(ctx, args).await,
        "run_command" => run_command(ctx, args).await,
        "todo_write" => todo_write(ctx, args).await,
        "ask_user" => ask_user(ctx, args).await,
        "browser_open" => browser_open(ctx, args).await,
        "web_fetch" => web_fetch(ctx, args).await,
        "web_search" if web_search_configured() => web_search(ctx, args).await,
        other => Ok(ToolOutcome::error(format!(
            "Unknown tool: {other}. Use only the provided tools."
        ))),
    }
}

fn required_str<'a>(args: &'a Value, key: &str) -> AppResult<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| AppError::new("invalid-arguments", format!("Missing `{key}`.")))
}

fn optional_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
}

fn optional_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn display_path(ctx: &ToolContext, path: &Path) -> String {
    relative_display(&ctx.root, path)
}

fn text_hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(&hasher.finalize()[..10])
}

async fn require_path_read(ctx: &ToolContext, path: &Path, tool: &str) -> AppResult<()> {
    if is_inside(&ctx.root, path) {
        return Ok(());
    }
    ensure_permission(
        ctx,
        PermissionCheck {
            tool,
            summary: path.to_string_lossy().to_string(),
            detail: Some("This path is outside the working folder.".into()),
            command: None,
            path: Some(path.to_string_lossy().to_string()),
            diff: None,
            catastrophic: false,
            high_risk: true,
            key: format!("read:{}", path.to_string_lossy()),
        },
    )
    .await
}

async fn require_write(
    ctx: &ToolContext,
    tool: &str,
    path: &Path,
    detail: Option<String>,
    diff: Option<String>,
    catastrophic: bool,
    version: Option<&str>,
) -> AppResult<()> {
    let key = match version {
        Some(version) => format!("{tool}:{}:{version}", path.to_string_lossy()),
        None => format!("{tool}:{}", path.to_string_lossy()),
    };
    ensure_permission(
        ctx,
        PermissionCheck {
            tool,
            summary: display_path(ctx, path),
            detail,
            command: None,
            path: Some(path.to_string_lossy().to_string()),
            diff,
            catastrophic,
            high_risk: is_sensitive_path(path) || !is_inside(&ctx.root, path),
            key,
        },
    )
    .await
}

fn safe_text(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() > 2_000_000 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub fn diff_text(old: &str, new: &str, path: &str) -> (String, u64, u64) {
    let diff = TextDiff::from_lines(old, new);
    let mut additions = 0;
    let mut deletions = 0;
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Insert => additions += 1,
            similar::ChangeTag::Delete => deletions += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    let unified = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string();
    let unified = if unified.chars().count() > 40_000 {
        format!("{}\n… diff truncated", unified.chars().take(40_000).collect::<String>())
    } else {
        unified
    };
    (unified, additions, deletions)
}

fn snapshot_root(ctx: &ToolContext) -> PathBuf {
    ctx.state
        .paths
        .checkpoints_dir
        .join(&ctx.chat_id)
        .join(&ctx.turn_id)
}

fn snapshot_path(ctx: &ToolContext, path: &Path) -> AppResult<Option<Value>> {
    let existed = path.exists();
    let db = ctx.state.lock_db();
    let already: bool = db
        .query_row(
            "SELECT 1 FROM checkpoints WHERE chat_id = ?1 AND turn_id = ?2 AND path = ?3",
            rusqlite::params![ctx.chat_id, ctx.turn_id, path.to_string_lossy()],
            |_| Ok(true),
        )
        .optional()
        .unwrap_or(None)
        .unwrap_or(false);
    if already {
        return Ok(if existed {
            Some(json!({ "existed": true }))
        } else {
            Some(json!({ "existed": false }))
        });
    }
    if !existed {
        crate::db::insert_checkpoint(&db, &ctx.chat_id, &ctx.turn_id, &path.to_string_lossy(), None, false)?;
        return Ok(Some(json!({ "existed": false })));
    }
    let root = snapshot_root(ctx);
    std::fs::create_dir_all(&root)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "path".into());
    let hash = crate::paths::file_snapshot_name(path);
    let dest = root.join(format!("{hash}-{name}"));
    let metadata = std::fs::metadata(path)?;
    let snapshot = if metadata.is_dir() {
        copy_dir_all(path, &dest)?;
        Some(dest)
    } else {
        if metadata.len() > 25_000_000 {
            None
        } else {
            std::fs::copy(path, &dest)?;
            Some(dest)
        }
    };
    crate::db::insert_checkpoint(
        &db,
        &ctx.chat_id,
        &ctx.turn_id,
        &path.to_string_lossy(),
        snapshot.as_ref().map(|p| p.to_string_lossy().to_string()).as_deref(),
        true,
    )?;
    Ok(Some(json!({ "existed": true, "isDir": metadata.is_dir() })))
}

fn copy_dir_all(from: &Path, to: &Path) -> AppResult<()> {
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

fn existing_change_base(
    ctx: &ToolContext,
    path: &Path,
    fallback: Option<String>,
) -> Option<String> {
    let db = ctx.state.lock_db();
    let existing: Option<Option<String>> = db
        .query_row(
            "SELECT old_content FROM changes WHERE chat_id = ?1 AND turn_id = ?2 AND path = ?3",
            rusqlite::params![ctx.chat_id, ctx.turn_id, path.to_string_lossy()],
            |row| row.get(0),
        )
        .optional()
        .unwrap_or(None);
    match existing {
        Some(value) => value,
        None => fallback,
    }
}

fn record_change(
    ctx: &ToolContext,
    path: &Path,
    new_content: Option<&str>,
    existed_before: bool,
    kind: &str,
    incremental_old: Option<String>,
) -> AppResult<(Option<String>, u64, u64)> {
    let base = existing_change_base(ctx, path, incremental_old.clone());
    let (diff, additions, deletions) = match (&base, new_content) {
        (Some(old), Some(new)) => {
            let (_, additions, deletions) = diff_text(old, new, &display_path(ctx, path));
            let full = diff_text(old, new, &display_path(ctx, path)).0;
            (Some(full), additions, deletions)
        }
        (Some(old), None) => {
            let (d, additions, deletions) = diff_text(old, "", &display_path(ctx, path));
            (Some(d), additions, deletions)
        }
        (None, Some(new)) => {
            let (d, additions, deletions) = diff_text("", new, &display_path(ctx, path));
            (Some(d), additions, deletions)
        }
        (None, None) => (None, 0, 0),
    };
    let db = ctx.state.lock_db();
    let entry = crate::db::upsert_change(
        &db,
        &ctx.chat_id,
        &ctx.turn_id,
        &path.to_string_lossy(),
        &display_path(ctx, path),
        additions,
        deletions,
        base.as_deref(),
        new_content,
        existed_before,
        kind,
    )?;
    drop(db);
    let _ = ctx.channel.send(AgentEvent::Change {
        change: entry.clone(),
    });
    let _ = ctx.app.emit(
        "changes-updated",
        FilesChangedEvent {
            chat_id: ctx.chat_id.clone(),
            path: Some(display_path(ctx, path)),
        },
    );
    Ok((diff, additions, deletions))
}

async fn read_file(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "path")?;
    let path = resolve_path(&ctx.root, raw)?;
    require_path_read(ctx, &path, "read_file").await?;
    if !path.exists() {
        return Ok(ToolOutcome::error(format!("{raw} does not exist.")));
    }
    if path.is_dir() {
        return Ok(ToolOutcome::error(format!(
            "{raw} is a folder. Use list_dir instead."
        )));
    }
    let bytes = std::fs::read(&path)?;
    if bytes.len() > 3_000_000 {
        return Ok(ToolOutcome::error("That file is too large to read. Use search to find a section, then read a line range."));
    }
    if bytes.contains(&0) {
        return Ok(ToolOutcome::error("That file is binary."));
    }
    let text = String::from_utf8_lossy(&bytes);
    let start = args
        .get("start_line")
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .max(1) as usize;
    let end = args
        .get("end_line")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(usize::MAX);
    let mut output = String::new();
    let mut total = 0usize;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        total = number;
        if number < start || number > end {
            continue;
        }
        output.push_str(&format!("{number:>5}  {line}\n"));
        if output.len() > 80_000 {
            output.push_str("… output truncated. Read a smaller line range.\n");
            break;
        }
    }
    let header = format!(
        "{}\n{} lines{}\n",
        display_path(ctx, &path),
        total,
        if end < usize::MAX {
            format!(", showing {start}-{}", end.min(total))
        } else {
            String::new()
        }
    );
    let mut result = header + &output;
    if result.chars().count() > 90_000 {
        result = result.chars().take(90_000).collect();
    }
    Ok(ToolOutcome::ok(result))
}

async fn list_dir(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = optional_str(args, "path").unwrap_or(".");
    let path = resolve_path(&ctx.root, raw)?;
    require_path_read(ctx, &path, "list_dir").await?;
    if !path.exists() {
        return Ok(ToolOutcome::error(format!("{raw} does not exist.")));
    }
    if !path.is_dir() {
        return Ok(ToolOutcome::error(format!("{raw} is a file.")));
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&path)?.take(500) {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let name = entry.file_name().to_string_lossy().to_string();
        if metadata.is_dir() {
            entries.push((false, format!("{name}/")));
        } else {
            entries.push((true, format!("{name}  ({} bytes)", metadata.len())));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut result = format!("Contents of {}:\n", display_path(ctx, &path));
    if entries.is_empty() {
        result.push_str("(empty folder)\n");
    }
    for (_, line) in entries {
        result.push_str(&format!("{line}\n"));
    }
    Ok(ToolOutcome::ok(result))
}

async fn search(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let pattern = required_str(args, "pattern")?;
    let base = resolve_path(
        &ctx.root,
        optional_str(args, "path").unwrap_or("."),
    )?;
    require_path_read(ctx, &base, "search").await?;
    if !base.exists() {
        return Ok(ToolOutcome::error(format!(
            "{} does not exist.",
            optional_str(args, "path").unwrap_or(".")
        )));
    }
    let use_regex = optional_bool(args, "regex");
    let matcher = if use_regex {
        regex::Regex::new(pattern)
            .map_err(|err| AppError::new("invalid-regex", format!("Invalid regular expression: {err}")))?
    } else {
        regex::RegexBuilder::new(&regex::escape(pattern))
            .case_insensitive(true)
            .build()
            .map_err(|err| AppError::new("invalid-regex", err.to_string()))?
    };
    let glob = optional_str(args, "glob")
        .map(|pattern| {
            Glob::new(pattern)
                .map(|glob| glob.compile_matcher())
                .map_err(|err| AppError::new("invalid-glob", format!("Invalid glob: {err}")))
        })
        .transpose()?;

    let mut walker = WalkBuilder::new(&base);
    walker
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .parents(true)
        .follow_links(false)
        .max_depth(Some(24));
    let skip = ["node_modules", ".git", "target", ".next", "dist", "build", "coverage", "vendor", ".turbo"];
    walker.filter_entry(move |entry| {
        let name = entry.file_name().to_string_lossy();
        !(entry.file_type().map(|t| t.is_dir()).unwrap_or(false) && skip.contains(&name.as_ref()))
    });

    let mut results: Vec<String> = Vec::new();
    let mut files = 0usize;
    for entry in walker.build() {
        if results.len() >= 200 {
            break;
        }
        let Ok(entry) = entry else { continue };
        let Some(file_type) = entry.file_type() else { continue };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let relative = display_path(ctx, path);
        if let Some(glob) = &glob {
            if !glob.is_match(&relative) && !glob.is_match(path) {
                continue;
            }
        }
        let Some(text) = safe_text(path) else { continue };
        files += 1;
        let mut per_file = 0;
        for (index, line) in text.lines().enumerate() {
            if results.len() >= 200 {
                break;
            }
            if matcher.is_match(line) {
                let trimmed = line.trim();
                let display = if trimmed.chars().count() > 240 {
                    trimmed.chars().take(240).collect::<String>()
                } else {
                    trimmed.to_string()
                };
                results.push(format!("{relative}:{}: {display}", index + 1));
                per_file += 1;
                if per_file >= 8 {
                    break;
                }
            }
        }
    }
    let mut output = if results.is_empty() {
        format!("No matches for `{pattern}` in {}.", display_path(ctx, &base))
    } else {
        format!(
            "{} matches for `{}` in {} files (limit 200):\n\n{}",
            results.len(),
            pattern,
            files,
            results.join("\n")
        )
    };
    if results.len() >= 200 {
        output.push_str("\n… results truncated. Narrow the glob or search a subfolder.");
    }
    Ok(ToolOutcome::ok(output))
}

async fn write_file(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "path")?;
    let content = args
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::new("invalid-arguments", "Missing `content`."))?;
    if content.len() > 10_000_000 {
        return Ok(ToolOutcome::error("That file is too large to write."));
    }
    let path = resolve_path(&ctx.root, raw)?;
    if path.exists() && path.is_dir() {
        return Ok(ToolOutcome::error(format!("{raw} is a folder.")));
    }
    let old = if path.exists() { safe_text(&path) } else { None };
    let existed = path.exists();
    let (incremental_diff, _, _) = match &old {
        Some(old) => diff_text(old, content, &display_path(ctx, &path)),
        None => diff_text("", content, &display_path(ctx, &path)),
    };
    let write_version = format!(
        "{}:{}",
        text_hash(old.as_deref().unwrap_or("")),
        text_hash(content)
    );
    require_write(
        ctx,
        "write_file",
        &path,
        Some(if existed {
            "Replace this file.".into()
        } else {
            "Create this file.".into()
        }),
        Some(incremental_diff.clone()),
        false,
        Some(&write_version),
    )
    .await?;
    snapshot_path(ctx, &path)?;
    temp_write_atomic(&path, content.as_bytes())?;
    let (_, additions, deletions) = record_change(
        ctx,
        &path,
        Some(content),
        existed,
        "file",
        old,
    )?;
    let _ = ctx.app.emit(
        "file-changed",
        FilesChangedEvent {
            chat_id: ctx.chat_id.clone(),
            path: Some(display_path(ctx, &path)),
        },
    );
    let line_count = content.lines().count();
    Ok(ToolOutcome::ok(format!(
        "Wrote {} line{} to {}.",
        line_count,
        if line_count == 1 { "" } else { "s" },
        display_path(ctx, &path)
    ))
    .with_diff(Some(incremental_diff), additions, deletions))
}

async fn edit_file(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "path")?;
    let old_text = required_str(args, "old_text")?;
    let new_text = args
        .get("new_text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let replace_all = optional_bool(args, "replace_all");
    let path = resolve_path(&ctx.root, raw)?;
    require_path_read(ctx, &path, "edit_file").await?;
    if !path.exists() {
        return Ok(ToolOutcome::error(format!("{raw} does not exist.")));
    }
    let Some(old_content) = safe_text(&path) else {
        return Ok(ToolOutcome::error("That file is binary or too large to edit."));
    };
    let count = old_content.matches(old_text).count();
    if count == 0 {
        return Ok(ToolOutcome::error(
            "old_text was not found. Read the file again and copy the exact text, including whitespace.",
        ));
    }
    if count > 1 && !replace_all {
        return Ok(ToolOutcome::error(format!(
            "old_text appears {count} times. Add more surrounding context or set replace_all."
        )));
    }
    let new_content = if replace_all {
        old_content.replace(old_text, new_text)
    } else {
        old_content.replacen(old_text, new_text, 1)
    };
    let (incremental, _, _) = diff_text(&old_content, &new_content, &display_path(ctx, &path));
    let edit_version = format!(
        "{}:{}",
        text_hash(&old_content),
        text_hash(&new_content)
    );
    require_write(
        ctx,
        "edit_file",
        &path,
        Some("Apply this edit.".into()),
        Some(incremental.clone()),
        false,
        Some(&edit_version),
    )
    .await?;
    snapshot_path(ctx, &path)?;
    temp_write_atomic(&path, new_content.as_bytes())?;
    let (_, additions, deletions) = record_change(
        ctx,
        &path,
        Some(&new_content),
        true,
        "file",
        Some(old_content),
    )?;
    let _ = ctx.app.emit(
        "file-changed",
        FilesChangedEvent {
            chat_id: ctx.chat_id.clone(),
            path: Some(display_path(ctx, &path)),
        },
    );
    Ok(ToolOutcome::ok(format!(
        "Edited {} ({} replacement{}).",
        display_path(ctx, &path),
        count.min(if replace_all { count } else { 1 }),
        if count == 1 { "" } else { "s" }
    ))
    .with_diff(Some(incremental), additions, deletions))
}

async fn create_dir(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "path")?;
    let path = resolve_path(&ctx.root, raw)?;
    if path.exists() {
        if path.is_dir() {
            return Ok(ToolOutcome::ok(format!("{} already exists.", display_path(ctx, &path))));
        }
        return Ok(ToolOutcome::error(format!("{raw} is a file.")));
    }
    require_write(
        ctx,
        "create_dir",
        &path,
        Some("Create this folder.".into()),
        None,
        false,
        None,
    )
    .await?;
    snapshot_path(ctx, &path)?;
    std::fs::create_dir_all(&path)?;
    let (diff, additions, deletions) =
        record_change(ctx, &path, None, false, "directory", None)?;
    Ok(ToolOutcome::ok(format!(
        "Created folder {}.",
        display_path(ctx, &path)
    ))
    .with_diff(diff, additions, deletions))
}

async fn move_path(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let from = resolve_path(&ctx.root, required_str(args, "from")?)?;
    let to = resolve_path(&ctx.root, required_str(args, "to")?)?;
    if !from.exists() {
        return Ok(ToolOutcome::error("The source path does not exist."));
    }
    if from == ctx.root || to == ctx.root {
        return Ok(ToolOutcome::error(
            "Refusing to move the working folder itself.",
        ));
    }
    if to.exists() {
        return Ok(ToolOutcome::error("The destination already exists."));
    }
    let catastrophic = is_catastrophic_delete(&from) || is_catastrophic_delete(&to);
    let outside = !is_inside(&ctx.root, &from) || !is_inside(&ctx.root, &to);
    ensure_permission(
        ctx,
        PermissionCheck {
            tool: "move_path",
            summary: format!("{} → {}", display_path(ctx, &from), display_path(ctx, &to)),
            detail: Some(if outside {
                "Move touches a path outside the working folder.".into()
            } else {
                "Move this path.".into()
            }),
            command: None,
            path: Some(to.to_string_lossy().to_string()),
            diff: None,
            catastrophic,
            high_risk: true,
            key: format!("move_path:{}:{}", from.to_string_lossy(), to.to_string_lossy()),
        },
    )
    .await?;
    let is_dir = from.is_dir();
    let old = if is_dir { None } else { safe_text(&from) };
    snapshot_path(ctx, &from)?;
    snapshot_path(ctx, &to)?;
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&from, &to)?;
    let kind = if is_dir { "directory" } else { "file" };
    record_change(ctx, &from, None, true, kind, old.clone())?;
    let new_text = if is_dir {
        None
    } else {
        safe_text(&to).as_deref().map(ToString::to_string)
    };
    record_change(ctx, &to, new_text.as_deref(), false, kind, None)?;
    Ok(ToolOutcome::ok(format!(
        "Moved {} to {}.",
        display_path(ctx, &from),
        display_path(ctx, &to)
    )))
}

async fn delete_path(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "path")?;
    let path = resolve_path(&ctx.root, raw)?;
    if !path.exists() {
        return Ok(ToolOutcome::error(format!("{raw} does not exist.")));
    }
    if path == ctx.root {
        return Ok(ToolOutcome::error("Refusing to delete the working folder itself."));
    }
    let metadata = std::fs::metadata(&path)?;
    let is_dir = metadata.is_dir();
    let old = if is_dir { None } else { safe_text(&path) };
    let (preview, _, _) = match &old {
        Some(old) => {
            let (diff, _, _) = diff_text(old, "", &display_path(ctx, &path));
            (Some(diff), 0, 0)
        }
        None => (None, 0, 0),
    };
    ensure_permission(
        ctx,
        PermissionCheck {
            tool: "delete_path",
            summary: display_path(ctx, &path),
            detail: Some(if is_dir {
                "Delete this folder and everything inside it.".into()
            } else {
                "Delete this file.".into()
            }),
            command: None,
            path: Some(path.to_string_lossy().to_string()),
            diff: preview,
            catastrophic: is_catastrophic_delete(&path),
            high_risk: true,
            key: format!("delete_path:{}", path.to_string_lossy()),
        },
    )
    .await?;
    snapshot_path(ctx, &path)?;
    if is_dir {
        std::fs::remove_dir_all(&path)?;
    } else {
        std::fs::remove_file(&path)?;
    }
    let (diff, additions, deletions) = record_change(
        ctx,
        &path,
        None,
        true,
        if is_dir { "directory" } else { "file" },
        old,
    )?;
    Ok(ToolOutcome::ok(format!("Deleted {}.", display_path(ctx, &path)))
        .with_diff(diff, additions, deletions))
}

async fn run_command(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let command = required_str(args, "command")?;
    let background = optional_bool(args, "background");
    let cwd = match optional_str(args, "cwd") {
        Some(raw) => resolve_path(&ctx.root, raw)?,
        None => ctx.root.clone(),
    };
    if !cwd.is_dir() {
        return Ok(ToolOutcome::error("The working folder does not exist."));
    }
    let timeout = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(120_000)
        .clamp(1_000, 600_000);
    let catastrophic = is_catastrophic_command(command);
    let outside = !is_inside(&ctx.root, &cwd);
    ensure_permission(
        ctx,
        PermissionCheck {
            tool: "run_command",
            summary: first_line(command, 120),
            detail: Some(format!(
                "Runs in {}{}",
                cwd.to_string_lossy(),
                if outside { " (outside the working folder)" } else { "" }
            )),
            command: Some(command.to_string()),
            path: Some(cwd.to_string_lossy().to_string()),
            diff: None,
            catastrophic,
            high_risk: is_high_risk_command(command) || outside,
            key: format!("run_command:{}|{}", command, cwd.to_string_lossy()),
        },
    )
    .await?;

    let result = start_process(
        ctx.app.clone(),
        ctx.state.clone(),
        ProcessRequest {
            chat_id: ctx.chat_id.clone(),
            title: Some(first_line(command, 64)),
            command: command.to_string(),
            cwd: cwd.to_string_lossy().to_string(),
            timeout_ms: timeout,
            background,
            cancel: Some(ctx.cancel.clone()),
        },
    )
    .await?;

    let output_tail = tail(&result.output, 14_000);
    let summary = if result.background {
        format!(
            "Started in the background. Terminal session {}.\n\n{}",
            result.session_id, output_tail
        )
    } else {
        format!(
            "Exit code: {}\nStatus: {}\n\n{}",
            result
                .exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "none".into()),
            result.status,
            output_tail
        )
    };
    let ok = result.background || result.exit_code == Some(0) || result.status == "exited";
    let mut outcome = if ok {
        ToolOutcome::ok(summary)
    } else {
        let mut error = ToolOutcome::error(if result.status == "timeout" {
            "The command timed out."
        } else {
            "The command failed."
        });
        error.result = summary.clone();
        error
    };
    outcome.meta = json!({
        "sessionId": result.session_id,
        "status": result.status,
        "exitCode": result.exit_code,
        "background": result.background,
    });
    Ok(outcome)
}

async fn todo_write(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let Some(items) = args.get("todos").and_then(|v| v.as_array()) else {
        return Ok(ToolOutcome::error("Missing `todos`."));
    };
    let mut todos = Vec::new();
    for item in items.iter().take(20) {
        let content = item
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if content.is_empty() {
            continue;
        }
        let status = match item.get("status").and_then(|v| v.as_str()) {
            Some("done") | Some("completed") => "done",
            Some("in_progress") | Some("in-progress") | Some("active") => "in_progress",
            _ => "pending",
        };
        todos.push(TodoItem {
            id: item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            content: content.to_string(),
            status: status.to_string(),
        });
    }
    if todos.is_empty() {
        return Ok(ToolOutcome::error("The to-do list is empty."));
    }
    {
        let db = ctx.state.lock_db();
        crate::db::replace_todos(&db, &ctx.chat_id, &todos)?;
    }
    let _ = ctx.channel.send(AgentEvent::Todo { items: todos.clone() });
    let _ = ctx.app.emit("todos-updated", todos.clone());
    let done = todos.iter().filter(|t| t.status == "done").count();
    Ok(ToolOutcome::ok(format!(
        "To-do list updated: {}/{} done.",
        done,
        todos.len()
    )))
}

async fn ask_user(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let Some(items) = args.get("questions").and_then(|v| v.as_array()) else {
        return Ok(ToolOutcome::error("Missing `questions`."));
    };
    let mut questions = Vec::new();
    for item in items.iter().take(8) {
        let question = item
            .get("question")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if question.is_empty() {
            continue;
        }
        let header = item
            .get("header")
            .and_then(|v| v.as_str())
            .unwrap_or("Question")
            .trim()
            .chars()
            .take(30)
            .collect::<String>();
        let options = item
            .get("options")
            .and_then(|v| v.as_array())
            .map(|options| {
                options
                    .iter()
                    .filter_map(|option| {
                        if let Some(label) = option.as_str() {
                            let label = label.trim();
                            if label.is_empty() {
                                return None;
                            }
                            return Some(AskOption {
                                label: label.to_string(),
                                description: None,
                            });
                        }
                        let label = option.get("label")?.as_str()?.trim();
                        if label.is_empty() {
                            return None;
                        }
                        Some(AskOption {
                            label: label.to_string(),
                            description: option
                                .get("description")
                                .and_then(|v| v.as_str())
                                .map(|value| value.trim().to_string())
                                .filter(|value| !value.is_empty()),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if options.len() < 2 || options.len() > 4 {
            return Ok(ToolOutcome::error(
                "Each question must have 2 to 4 selectable options. The user can also type their own answer in Other.",
            ));
        }
        questions.push(AskQuestion {
            id: uuid::Uuid::new_v4().to_string(),
            question: question.to_string(),
            header,
            options,
            multiple: item
                .get("multiple")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        });
    }
    if questions.is_empty() {
        return Ok(ToolOutcome::error(
            "At least one question with 2 to 4 options is required.",
        ));
    }

    let request_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut pending = ctx
            .state
            .asks
            .lock()
            .map_err(|_| AppError::message("Question state is unavailable."))?;
        pending.insert(request_id.clone(), tx);
    }
    let _ = ctx.channel.send(AgentEvent::Ask {
        request: AskRequest {
            request_id: request_id.clone(),
            questions: questions.clone(),
        },
    });
    let answers = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            if let Ok(mut pending) = ctx.state.asks.lock() { pending.remove(&request_id); }
            return Err(AppError::cancelled());
        }
        result = rx => result.map_err(|_| AppError::message("The question was closed."))?,
    };

    let mut answer_json = Vec::new();
    for question in &questions {
        let answer = answers.iter().find(|a| a.question_id == question.id);
        let values = answer.map(|a| a.values.clone()).unwrap_or_default();
        let other = answer.and_then(|a| a.other.clone());
        answer_json.push(json!({
            "question": question.question,
            "header": question.header,
            "values": values,
            "other": other,
        }));
    }
    let result = json!({ "answers": answer_json });
    let mut outcome = ToolOutcome::ok(result.to_string());
    outcome.meta = json!({
        "ask": {
            "questions": questions,
            "answers": answers,
        }
    });
    Ok(outcome)
}

async fn browser_open(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "url")?.trim();
    let is_web_target = raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("localhost:")
        || raw.starts_with("127.0.0.1:");
    let target = if raw.starts_with("http://") || raw.starts_with("https://") {
        let parsed = url::Url::parse(raw)
            .map_err(|_| AppError::new("invalid-url", "That URL is not valid."))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Ok(ToolOutcome::error("Only http and https URLs can be opened."));
        }
        parsed.to_string()
    } else if raw.starts_with("file://") {
        let parsed = url::Url::parse(raw).map_err(|_| AppError::new("invalid-url", "That file URL is not valid."))?;
        let path = parsed
            .to_file_path()
            .map_err(|_| AppError::new("invalid-path", "That file URL is not valid."))?;
        require_path_read(ctx, &path, "browser_open").await?;
        parsed.to_string()
    } else if raw.starts_with("localhost:") || raw.starts_with("127.0.0.1:") {
        format!("http://{raw}")
    } else {
        let path = resolve_path(&ctx.root, raw)?;
        if !path.exists() {
            return Ok(ToolOutcome::error(format!("{raw} does not exist.")));
        }
        require_path_read(ctx, &path, "browser_open").await?;
        url::Url::from_file_path(&path)
            .map_err(|_| AppError::new("invalid-path", "That path cannot be opened in the browser."))?
            .to_string()
    };
    if is_web_target {
        ensure_permission(
            ctx,
            PermissionCheck {
                tool: "browser_open",
                summary: target.clone(),
                detail: Some("Open this address in the Browser tab.".into()),
                command: None,
                path: None,
                diff: None,
                catastrophic: false,
                high_risk: true,
                key: format!("browser_open:{target}"),
            },
        )
        .await?;
    }
    let _ = ctx
        .app
        .emit("browser-auto-open", BrowserAutoOpen { url: target.clone() });
    Ok(ToolOutcome::ok(format!("Opened {target} in the Browser tab.")))
}

async fn web_fetch(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let raw = required_str(args, "url")?.trim();
    let parsed = url::Url::parse(raw)
        .map_err(|_| AppError::new("invalid-url", "That URL is not valid."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Ok(ToolOutcome::error("Only public http and https URLs can be fetched."));
    }
    ensure_permission(
        ctx,
        PermissionCheck {
            tool: "web_fetch",
            summary: raw.to_string(),
            detail: Some("Fetch this page into the conversation.".into()),
            command: None,
            path: None,
            diff: None,
            catastrophic: false,
            high_risk: true,
            key: format!("web_fetch:{raw}"),
        },
    )
    .await?;
    let response = ctx
        .state
        .http
        .get(parsed.clone())
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(AppError::net)?;
    let status = response.status();
    if !status.is_success() {
        return Ok(ToolOutcome::error(format!("The page returned HTTP {}.", status.as_u16())));
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = response.text().await.map_err(AppError::net)?;
    let body = if content_type.contains("html") {
        html_to_text(&body)
    } else {
        body
    };
    let mut trimmed: String = body.chars().take(60_000).collect();
    if body.chars().count() > 60_000 {
        trimmed.push_str("\n… page truncated");
    }
    Ok(ToolOutcome::ok(format!(
        "Fetched {} (HTTP {}).\n\n{}",
        parsed,
        status.as_u16(),
        trimmed
    )))
}

pub fn web_search_configured() -> bool {
    crate::providers::search::configured()
}

async fn web_search(ctx: &ToolContext, args: &Value) -> AppResult<ToolOutcome> {
    let query = required_str(args, "query")?.trim().to_string();
    ensure_permission(
        ctx,
        PermissionCheck {
            tool: "web_search",
            summary: query.clone(),
            detail: Some("Search the public web for this query.".into()),
            command: None,
            path: None,
            diff: None,
            catastrophic: false,
            high_risk: true,
            key: format!("web_search:{query}"),
        },
    )
    .await?;
    let brave = crate::providers::search::active_key("brave");
    let tavily = crate::providers::search::active_key("tavily");
    let results = if let Some(key) = brave {
        let response = ctx
            .state
            .http
            .get("https://api.search.brave.com/res/v1/web/search")
            .header("X-Subscription-Token", key)
            .header("Accept", "application/json")
            .query(&[("q", query.as_str()), ("count", "6")])
            .timeout(std::time::Duration::from_secs(25))
            .send()
            .await
            .map_err(AppError::net)?;
        let status = response.status();
        if !status.is_success() {
            return Ok(ToolOutcome::error(format!(
                "The search provider returned HTTP {}.",
                status.as_u16()
            )));
        }
        let value: Value = response.json().await.map_err(AppError::net)?;
        let mut out = Vec::new();
        if let Some(items) = value.pointer("/web/results").and_then(|v| v.as_array()) {
            for item in items.iter().take(6) {
                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let url = item.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let snippet = item
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !url.is_empty() {
                    out.push(format!("- {title}\n  {url}\n  {}", html_to_text(snippet)));
                }
            }
        }
        out
    } else if let Some(key) = tavily {
        let response = ctx
            .state
            .http
            .post("https://api.tavily.com/search")
            .json(&json!({
                "api_key": key,
                "query": query,
                "max_results": 6,
                "search_depth": "basic"
            }))
            .timeout(std::time::Duration::from_secs(25))
            .send()
            .await
            .map_err(AppError::net)?;
        let status = response.status();
        if !status.is_success() {
            return Ok(ToolOutcome::error(format!(
                "The search provider returned HTTP {}.",
                status.as_u16()
            )));
        }
        let value: Value = response.json().await.map_err(AppError::net)?;
        let mut out = Vec::new();
        if let Some(items) = value.get("results").and_then(|v| v.as_array()) {
            for item in items.iter().take(6) {
                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let url = item.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let snippet = item.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if !url.is_empty() {
                    out.push(format!(
                        "- {title}\n  {url}\n  {}",
                        snippet.chars().take(400).collect::<String>()
                    ));
                }
            }
        }
        out
    } else {
        return Ok(ToolOutcome::error(
            "Web search is not configured. Add a Brave Search or Tavily key in Settings > Providers.",
        ));
    };
    if results.is_empty() {
        return Ok(ToolOutcome::ok(format!(
            "No web results were returned for `{query}`."
        )));
    }
    let mut text = format!("Search results for `{query}`:\n\n{}", results.join("\n"));
    if text.chars().count() > 20_000 {
        text = text.chars().take(20_000).collect::<String>();
        text.push_str("\n… results truncated");
    }
    Ok(ToolOutcome::ok(text))
}

fn html_to_text(html: &str) -> String {
    static SCRIPT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static STYLE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static TAGS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let script = SCRIPT.get_or_init(|| regex::Regex::new(r"(?is)<script.*?</script>").unwrap());
    let style = STYLE.get_or_init(|| regex::Regex::new(r"(?is)<style.*?</style>").unwrap());
    let tags = TAGS.get_or_init(|| regex::Regex::new(r"(?s)<[^>]+>").unwrap());
    let text = script.replace_all(html, " ");
    let text = style.replace_all(&text, " ");
    let text = tags.replace_all(&text, " ");
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

use rusqlite::OptionalExtension;
