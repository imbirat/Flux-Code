use crate::error::{AppError, AppResult};
use crate::types::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Value};
use std::path::Path;

/// Current SQLite schema version stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 2;

pub fn open(path: &Path) -> AppResult<Connection> {
    let existed = std::fs::metadata(path)
        .map(|meta| meta.len() > 0)
        .unwrap_or(false);
    let mut conn = Connection::open(path).map_err(|err| {
        AppError::new(
            "database-open",
            "Flux Code could not open its local database. Your data was not deleted.",
        )
        .with_detail(format!("{}: {err}", path.display()))
    })?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| database_file_error("prepare", path, err))?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|err| database_file_error("prepare", path, err))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|err| database_file_error("prepare", path, err))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(&mut conn, path, existed)?;
    Ok(conn)
}

fn database_file_error(action: &str, path: &Path, err: rusqlite::Error) -> AppError {
    AppError::new(
        "database-open",
        format!(
            "Flux Code could not {action} its local database at {}. Your data was not deleted. Check that the file is not read-only or locked by another program, then restart.",
            path.display()
        ),
    )
    .with_detail(err.to_string())
}

fn has_user_tables(conn: &Connection) -> AppResult<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn migrate(conn: &mut Connection, db_path: &Path, existed: bool) -> AppResult<()> {
    let stored_version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let has_tables = has_user_tables(conn)?;

    // Databases created before schema versioning have user_version = 0 but
    // already contain the v1 tables. Treat them as v1 and only apply the newer
    // migrations, never recreating or dropping their data.
    let current = if stored_version == 0 && has_tables {
        1
    } else {
        stored_version
    };

    if current > SCHEMA_VERSION {
        return Err(AppError::new(
            "db-newer",
            format!(
                "Your Flux Code database uses schema version {current}, but this build only supports version {SCHEMA_VERSION}. Your data was not changed. Install the newer Flux Code version that created it, or restore a compatible backup, then restart. Database: {}",
                db_path.display()
            ),
        ));
    }
    if current == SCHEMA_VERSION {
        return Ok(());
    }

    let backup = if existed && has_tables {
        Some(backup_database(conn, db_path, current, SCHEMA_VERSION)?)
    } else {
        None
    };

    for target in (current + 1)..=SCHEMA_VERSION {
        if let Err(err) = apply_migration(conn, target) {
            tracing::error!(
                "database migration to schema {} failed: {} ({:?})",
                target,
                err.message,
                err.detail
            );
            let recovery = match &backup {
                Some(path) => format!(
                    "A backup of your database from before the upgrade was saved to {}. Restore that backup or reinstall the previous Flux Code version, then restart.",
                    path.display()
                ),
                None => "No existing database contents were changed. Free some disk space or fix the folder permissions, then restart.".to_string(),
            };
            return Err(AppError::new(
                "db-migration",
                format!(
                    "Flux Code could not upgrade its local database to schema version {SCHEMA_VERSION}. Your database was not erased. {recovery}"
                ),
            )
            .with_detail(format!(
                "Migration step {target} failed: {} {}",
                err.message,
                err.detail.unwrap_or_default()
            )));
        }
    }
    Ok(())
}

fn backup_database(
    conn: &Connection,
    db_path: &Path,
    from_version: i64,
    to_version: i64,
) -> AppResult<std::path::PathBuf> {
    let backup_dir = db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|err| {
        AppError::new(
            "db-backup",
            format!(
                "Flux Code could not create the database backup folder at {}. The upgrade was stopped before your database was changed. Check folder permissions and free space, then restart.",
                backup_dir.display()
            ),
        )
        .with_detail(err.to_string())
    })?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let backup_path = backup_dir.join(format!(
        "flux-schema-v{from_version}-to-v{to_version}-{stamp}.db"
    ));
    conn.execute(
        "VACUUM INTO ?1",
        params![backup_path.to_string_lossy().to_string()],
    )
    .map_err(|err| {
        AppError::new(
            "db-backup",
            format!(
                "Flux Code could not back up its local database before upgrading it. The upgrade was stopped and your database was not changed. Check free space and permissions for {}, then restart.",
                backup_dir.display()
            ),
        )
        .with_detail(err.to_string())
    })?;
    Ok(backup_path)
}

fn apply_migration(conn: &mut Connection, target: i64) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    match target {
        1 => tx.execute_batch(BASE_SCHEMA)?,
        2 => tx.execute_batch(V2_INDEXES)?,
        other => {
            return Err(AppError::new(
                "db-migration",
                format!("Unknown database schema migration {other}."),
            ))
        }
    }
    tx.pragma_update(None, "user_version", target)?;
    tx.commit()?;
    Ok(())
}

const BASE_SCHEMA: &str = r#"
        CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            json TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS chats (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            folder TEXT,
            provider TEXT,
            model TEXT,
            effort TEXT,
            plan_mode INTEGER NOT NULL DEFAULT 0,
            summary TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_chats_updated ON chats(updated_at DESC);
        CREATE TABLE IF NOT EXISTS messages (
            id TEXT PRIMARY KEY,
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            role TEXT NOT NULL,
            blocks TEXT NOT NULL,
            meta TEXT NOT NULL DEFAULT '{}',
            turn_id TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_messages_chat ON messages(chat_id, created_at);
        CREATE TABLE IF NOT EXISTS todos (
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            id TEXT NOT NULL,
            content TEXT NOT NULL,
            status TEXT NOT NULL,
            sort INTEGER NOT NULL,
            PRIMARY KEY (chat_id, id)
        );
        CREATE TABLE IF NOT EXISTS changes (
            id TEXT PRIMARY KEY,
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            turn_id TEXT NOT NULL,
            path TEXT NOT NULL,
            relative_path TEXT NOT NULL,
            additions INTEGER NOT NULL DEFAULT 0,
            deletions INTEGER NOT NULL DEFAULT 0,
            old_content TEXT,
            new_content TEXT,
            existed INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'pending',
            kind TEXT NOT NULL DEFAULT 'file',
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_changes_chat ON changes(chat_id, created_at);
        CREATE TABLE IF NOT EXISTS checkpoints (
            id TEXT PRIMARY KEY,
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            turn_id TEXT NOT NULL,
            path TEXT NOT NULL,
            snapshot_path TEXT,
            existed INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_checkpoints_turn ON checkpoints(chat_id, turn_id);
        CREATE TABLE IF NOT EXISTS provider_models (
            provider_id TEXT PRIMARY KEY,
            json TEXT NOT NULL,
            fetched_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS custom_providers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            base_url TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS terminal_sessions (
            id TEXT PRIMARY KEY,
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            command TEXT NOT NULL,
            cwd TEXT NOT NULL,
            status TEXT NOT NULL,
            pid INTEGER,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS chat_permissions (
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            permission_key TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (chat_id, permission_key)
        );
        CREATE TABLE IF NOT EXISTS chat_compactions (
            id TEXT PRIMARY KEY,
            chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            summary TEXT NOT NULL,
            through_message_id TEXT NOT NULL,
            messages_removed INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        );
"#;

const V2_INDEXES: &str = r#"
        CREATE INDEX IF NOT EXISTS idx_messages_chat_turn ON messages(chat_id, turn_id);
        CREATE INDEX IF NOT EXISTS idx_checkpoints_path ON checkpoints(chat_id, path);
        CREATE INDEX IF NOT EXISTS idx_changes_turn ON changes(chat_id, turn_id);
"#;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn load_settings(conn: &Connection) -> AppSettings {
    let stored: Option<String> = conn
        .query_row("SELECT json FROM settings WHERE id = 1", [], |row| row.get(0))
        .optional()
        .ok()
        .flatten();
    match stored.and_then(|json| serde_json::from_str::<AppSettings>(&json).ok()) {
        Some(settings) => settings,
        None => AppSettings::default(),
    }
}

pub fn save_settings(conn: &Connection, settings: &AppSettings) -> AppResult<()> {
    let json = serde_json::to_string(settings)?;
    conn.execute(
        "INSERT INTO settings (id, json) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET json = excluded.json",
        params![json],
    )?;
    Ok(())
}

fn chat_from_row(row: &Row<'_>) -> rusqlite::Result<ChatSummary> {
    Ok(ChatSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        folder: row.get(2)?,
        provider: row.get(3)?,
        model: row.get(4)?,
        effort: row.get(5)?,
        plan_mode: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

const CHAT_COLUMNS: &str =
    "id, title, folder, provider, model, effort, plan_mode, created_at, updated_at";

pub fn list_chats(conn: &Connection) -> AppResult<Vec<ChatSummary>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {CHAT_COLUMNS} FROM chats ORDER BY updated_at DESC"
    ))?;
    let chats = stmt
        .query_map([], chat_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(chats)
}

pub fn get_chat(conn: &Connection, chat_id: &str) -> AppResult<ChatSummary> {
    conn.query_row(
        &format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?1"),
        params![chat_id],
        chat_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::new("chat-not-found", "This chat no longer exists."))
}

pub fn create_chat(conn: &Connection, folder: Option<String>) -> AppResult<ChatSummary> {
    let id = uuid::Uuid::new_v4().to_string();
    let ts = now();
    conn.execute(
        "INSERT INTO chats (id, title, folder, created_at, updated_at)
         VALUES (?1, 'New chat', ?2, ?3, ?3)",
        params![id, folder, ts],
    )?;
    get_chat(conn, &id)
}

pub fn rename_chat(conn: &Connection, chat_id: &str, title: &str) -> AppResult<()> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err(AppError::new("invalid-title", "A chat needs a name."));
    }
    conn.execute(
        "UPDATE chats SET title = ?1, updated_at = ?2 WHERE id = ?3",
        params![clean.chars().take(120).collect::<String>(), now(), chat_id],
    )?;
    Ok(())
}

pub fn touch_chat(conn: &Connection, chat_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE chats SET updated_at = ?1 WHERE id = ?2",
        params![now(), chat_id],
    )?;
    Ok(())
}

pub fn update_chat_folder(conn: &Connection, chat_id: &str, folder: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE chats SET folder = ?1, updated_at = ?2 WHERE id = ?3",
        params![folder, now(), chat_id],
    )?;
    Ok(())
}

pub fn clear_chat_folder(conn: &Connection, chat_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE chats SET folder = NULL, updated_at = ?1 WHERE id = ?2",
        params![now(), chat_id],
    )?;
    Ok(())
}

pub fn update_chat_model(
    conn: &Connection,
    chat_id: &str,
    provider: &str,
    model: &str,
    effort: &str,
) -> AppResult<()> {
    conn.execute(
        "UPDATE chats SET provider = ?1, model = ?2, effort = ?3 WHERE id = ?4",
        params![provider, model, effort, chat_id],
    )?;
    Ok(())
}

pub fn update_chat_plan(conn: &Connection, chat_id: &str, plan: bool) -> AppResult<()> {
    conn.execute(
        "UPDATE chats SET plan_mode = ?1, updated_at = ?2 WHERE id = ?3",
        params![if plan { 1 } else { 0 }, now(), chat_id],
    )?;
    Ok(())
}

pub fn delete_chat(conn: &Connection, chat_id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM chats WHERE id = ?1", params![chat_id])?;
    Ok(())
}

pub fn delete_all_chats(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("DELETE FROM chats;")?;
    Ok(())
}

pub fn insert_message(
    conn: &Connection,
    chat_id: &str,
    role: &str,
    blocks: &Value,
    turn_id: Option<&str>,
    meta: &Value,
) -> AppResult<StoredMessage> {
    let id = uuid::Uuid::new_v4().to_string();
    let ts = now();
    let blocks_text = serde_json::to_string(blocks)?;
    let meta_text = serde_json::to_string(meta)?;
    conn.execute(
        "INSERT INTO messages (id, chat_id, role, blocks, meta, turn_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, chat_id, role, blocks_text, meta_text, turn_id, ts],
    )?;
    touch_chat(conn, chat_id)?;
    Ok(StoredMessage {
        id,
        role: role.to_string(),
        blocks: blocks.clone(),
        created_at: ts,
        turn_id: turn_id.map(ToString::to_string),
        meta: meta.clone(),
    })
}

pub fn update_message(
    conn: &Connection,
    message_id: &str,
    blocks: &Value,
    meta: &Value,
) -> AppResult<()> {
    conn.execute(
        "UPDATE messages SET blocks = ?1, meta = ?2 WHERE id = ?3",
        params![
            serde_json::to_string(blocks)?,
            serde_json::to_string(meta)?,
            message_id
        ],
    )?;
    Ok(())
}

pub fn list_messages(conn: &Connection, chat_id: &str) -> AppResult<Vec<StoredMessage>> {
    let mut stmt = conn.prepare(
        "SELECT id, role, blocks, created_at, turn_id, meta
         FROM messages WHERE chat_id = ?1 ORDER BY created_at ASC, rowid ASC",
    )?;
    let messages = stmt
        .query_map(params![chat_id], |row| {
            let blocks: String = row.get(2)?;
            let meta: String = row.get(5)?;
            Ok(StoredMessage {
                id: row.get(0)?,
                role: row.get(1)?,
                blocks: serde_json::from_str(&blocks).unwrap_or_else(|_| json!([])),
                created_at: row.get(3)?,
                turn_id: row.get(4)?,
                meta: serde_json::from_str(&meta).unwrap_or_else(|_| json!({})),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(messages)
}

pub fn chat_detail(conn: &Connection, chat_id: &str, default_folder: &Path) -> AppResult<ChatDetail> {
    let chat = get_chat(conn, chat_id)?;
    let messages = list_messages(conn, chat_id)?;
    let todos = list_todos(conn, chat_id)?;
    let changes = list_changes(conn, chat_id)?;
    let last_usage = messages.iter().rev().find_map(|m| {
        m.meta
            .get("usage")
            .and_then(|u| serde_json::from_value::<Usage>(u.clone()).ok())
    });
    let folder = chat
        .folder
        .as_deref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| default_folder.to_path_buf());
    Ok(ChatDetail {
        id: chat.id,
        title: chat.title,
        folder: chat.folder,
        provider: chat.provider,
        model: chat.model,
        effort: chat.effort,
        plan_mode: chat.plan_mode,
        created_at: chat.created_at,
        updated_at: chat.updated_at,
        messages,
        todos,
        changes,
        last_usage,
        flux_md_loaded: folder.join("FLUX.md").exists(),
    })
}

pub fn replace_todos(conn: &Connection, chat_id: &str, items: &[TodoItem]) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM todos WHERE chat_id = ?1", params![chat_id])?;
    for (index, item) in items.iter().enumerate() {
        tx.execute(
            "INSERT INTO todos (chat_id, id, content, status, sort)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                chat_id,
                if item.id.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    item.id.clone()
                },
                item.content,
                item.status,
                index as i64
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn list_todos(conn: &Connection, chat_id: &str) -> AppResult<Vec<TodoItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, content, status FROM todos WHERE chat_id = ?1 ORDER BY sort ASC",
    )?;
    let items = stmt
        .query_map(params![chat_id], |row| {
            Ok(TodoItem {
                id: row.get(0)?,
                content: row.get(1)?,
                status: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

fn change_from_row(row: &Row<'_>) -> rusqlite::Result<ChangeEntry> {
    Ok(ChangeEntry {
        id: row.get(0)?,
        path: row.get(1)?,
        relative_path: row.get(2)?,
        additions: row.get::<_, i64>(3)? as u64,
        deletions: row.get::<_, i64>(4)? as u64,
        status: row.get(5)?,
        turn_id: row.get(6)?,
        created_at: row.get(7)?,
        kind: row.get(8)?,
    })
}

pub fn list_changes(conn: &Connection, chat_id: &str) -> AppResult<Vec<ChangeEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, path, relative_path, additions, deletions, status, turn_id, created_at, kind
         FROM changes WHERE chat_id = ?1 ORDER BY created_at ASC",
    )?;
    let items = stmt
        .query_map(params![chat_id], change_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn get_change(conn: &Connection, change_id: &str) -> AppResult<(ChangeEntry, Option<String>, Option<String>)> {
    conn.query_row(
        "SELECT id, path, relative_path, additions, deletions, status, turn_id, created_at, kind,
                old_content, new_content
         FROM changes WHERE id = ?1",
        params![change_id],
        |row| {
            Ok((
                change_from_row(row)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| AppError::new("change-not-found", "This change no longer exists."))
}

pub fn change_chat_id(conn: &Connection, change_id: &str) -> AppResult<String> {
    conn.query_row(
        "SELECT chat_id FROM changes WHERE id = ?1",
        params![change_id],
        |row| row.get(0),
    )
    .optional()?
    .ok_or_else(|| AppError::new("change-not-found", "This change no longer exists."))
}

pub fn upsert_change(
    conn: &Connection,
    chat_id: &str,
    turn_id: &str,
    path: &str,
    relative_path: &str,
    additions: u64,
    deletions: u64,
    old_content: Option<&str>,
    new_content: Option<&str>,
    existed: bool,
    kind: &str,
) -> AppResult<ChangeEntry> {
    let existing: Option<(String, i64)> = conn
        .query_row(
            "SELECT id, created_at FROM changes WHERE chat_id = ?1 AND turn_id = ?2 AND path = ?3",
            params![chat_id, turn_id, path],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((id, created_at)) = existing {
        conn.execute(
            "UPDATE changes SET additions = ?1, deletions = ?2, new_content = ?3,
                    existed = ?4, status = 'pending' WHERE id = ?5",
            params![
                additions as i64,
                deletions as i64,
                new_content,
                if existed { 1 } else { 0 },
                id
            ],
        )?;
        return Ok(ChangeEntry {
            id,
            path: path.to_string(),
            relative_path: relative_path.to_string(),
            additions,
            deletions,
            status: "pending".into(),
            turn_id: turn_id.to_string(),
            created_at,
            kind: kind.to_string(),
        });
    }
    let id = uuid::Uuid::new_v4().to_string();
    let created_at = now();
    conn.execute(
        "INSERT INTO changes (id, chat_id, turn_id, path, relative_path, additions, deletions,
             old_content, new_content, existed, status, kind, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'pending', ?11, ?12)",
        params![
            id,
            chat_id,
            turn_id,
            path,
            relative_path,
            additions as i64,
            deletions as i64,
            old_content,
            new_content,
            if existed { 1 } else { 0 },
            kind,
            created_at
        ],
    )?;
    Ok(ChangeEntry {
        id,
        path: path.to_string(),
        relative_path: relative_path.to_string(),
        additions,
        deletions,
        status: "pending".into(),
        turn_id: turn_id.to_string(),
        created_at,
        kind: kind.to_string(),
    })
}

pub fn set_change_status(conn: &Connection, change_id: &str, status: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE changes SET status = ?1 WHERE id = ?2",
        params![status, change_id],
    )?;
    Ok(())
}

pub fn set_turn_change_status(conn: &Connection, chat_id: &str, turn_id: &str, status: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE changes SET status = ?1 WHERE chat_id = ?2 AND turn_id = ?3",
        params![status, chat_id, turn_id],
    )?;
    Ok(())
}

pub fn changes_for_turn(conn: &Connection, chat_id: &str, turn_id: &str) -> AppResult<Vec<ChangeEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, path, relative_path, additions, deletions, status, turn_id, created_at, kind
         FROM changes WHERE chat_id = ?1 AND turn_id = ?2 ORDER BY created_at ASC",
    )?;
    let items = stmt
        .query_map(params![chat_id, turn_id], change_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub struct Checkpoint {
    pub path: String,
    pub snapshot_path: Option<String>,
    pub existed: bool,
}

pub fn insert_checkpoint(
    conn: &Connection,
    chat_id: &str,
    turn_id: &str,
    path: &str,
    snapshot_path: Option<&str>,
    existed: bool,
) -> AppResult<()> {
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM checkpoints WHERE chat_id = ?1 AND turn_id = ?2 AND path = ?3",
            params![chat_id, turn_id, path],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if exists {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO checkpoints (id, chat_id, turn_id, path, snapshot_path, existed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            uuid::Uuid::new_v4().to_string(),
            chat_id,
            turn_id,
            path,
            snapshot_path,
            if existed { 1 } else { 0 },
            now()
        ],
    )?;
    Ok(())
}

pub fn checkpoints_for_turn(conn: &Connection, chat_id: &str, turn_id: &str) -> AppResult<Vec<Checkpoint>> {
    let mut stmt = conn.prepare(
        "SELECT path, snapshot_path, existed FROM checkpoints
         WHERE chat_id = ?1 AND turn_id = ?2 ORDER BY created_at DESC",
    )?;
    let items = stmt
        .query_map(params![chat_id, turn_id], |row| {
            Ok(Checkpoint {
                path: row.get(0)?,
                snapshot_path: row.get(1)?,
                existed: row.get::<_, i64>(2)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn cache_provider_models(conn: &Connection, provider_id: &str, models: &[ModelInfo]) -> AppResult<()> {
    conn.execute(
        "INSERT INTO provider_models (provider_id, json, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(provider_id) DO UPDATE SET json = excluded.json, fetched_at = excluded.fetched_at",
        params![provider_id, serde_json::to_string(models)?, now()],
    )?;
    Ok(())
}

pub fn cached_provider_models(conn: &Connection, provider_id: &str) -> AppResult<Vec<ModelInfo>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT json FROM provider_models WHERE provider_id = ?1",
            params![provider_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(json
        .and_then(|s| serde_json::from_str::<Vec<ModelInfo>>(&s).ok())
        .unwrap_or_default())
}

pub fn provider_models_fetched_at(conn: &Connection, provider_id: &str) -> AppResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT fetched_at FROM provider_models WHERE provider_id = ?1",
            params![provider_id],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn list_custom_providers(conn: &Connection) -> AppResult<Vec<ProviderInfo>> {
    let mut stmt = conn.prepare("SELECT id, name, base_url FROM custom_providers ORDER BY created_at ASC")?;
    let items = stmt
        .query_map([], |row| {
            Ok(ProviderInfo {
                id: row.get(0)?,
                name: row.get(1)?,
                kind: "custom".into(),
                base_url: row.get(2)?,
                key_url: None,
                connected: false,
                model_count: 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn get_custom_provider(conn: &Connection, id: &str) -> AppResult<ProviderInfo> {
    conn.query_row(
        "SELECT id, name, base_url FROM custom_providers WHERE id = ?1",
        params![id],
        |row| {
            Ok(ProviderInfo {
                id: row.get(0)?,
                name: row.get(1)?,
                kind: "custom".into(),
                base_url: row.get(2)?,
                key_url: None,
                connected: false,
                model_count: 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::new("provider-not-found", "This provider no longer exists."))
}

pub fn insert_custom_provider(conn: &Connection, id: &str, name: &str, base_url: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO custom_providers (id, name, base_url, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, name, base_url, now()],
    )?;
    Ok(())
}

pub fn update_custom_provider(conn: &Connection, id: &str, name: &str, base_url: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE custom_providers SET name = ?1, base_url = ?2 WHERE id = ?3",
        params![name, base_url, id],
    )?;
    Ok(())
}

pub fn delete_custom_provider(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM custom_providers WHERE id = ?1", params![id])?;
    conn.execute("DELETE FROM provider_models WHERE provider_id = ?1", params![id])?;
    Ok(())
}

pub fn add_terminal_session(
    conn: &Connection,
    id: &str,
    chat_id: &str,
    title: &str,
    command: &str,
    cwd: &str,
    status: &str,
    pid: Option<u32>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO terminal_sessions (id, chat_id, title, command, cwd, status, pid, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, chat_id, title, command, cwd, status, pid.map(|p| p as i64), now()],
    )?;
    Ok(())
}

pub fn update_terminal_session(conn: &Connection, id: &str, status: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE terminal_sessions SET status = ?1 WHERE id = ?2",
        params![status, id],
    )?;
    Ok(())
}

pub fn list_terminal_sessions(conn: &Connection, chat_id: &str) -> AppResult<Vec<TerminalSessionInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, command, cwd, status, created_at, pid
         FROM terminal_sessions WHERE chat_id = ?1 ORDER BY created_at ASC",
    )?;
    let items = stmt
        .query_map(params![chat_id], |row| {
            Ok(TerminalSessionInfo {
                id: row.get(0)?,
                title: row.get(1)?,
                command: row.get(2)?,
                cwd: row.get(3)?,
                status: row.get(4)?,
                created_at: row.get(5)?,
                pid: row.get::<_, Option<i64>>(6)?.map(|p| p as u32),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn mark_stale_sessions(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "UPDATE terminal_sessions SET status = 'exited' WHERE status = 'running'",
        [],
    )?;
    Ok(())
}

pub fn add_chat_permission(conn: &Connection, chat_id: &str, key: &str) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO chat_permissions (chat_id, permission_key, created_at)
         VALUES (?1, ?2, ?3)",
        params![chat_id, key, now()],
    )?;
    Ok(())
}

pub fn load_chat_permissions(conn: &Connection, chat_id: &str) -> AppResult<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT permission_key FROM chat_permissions WHERE chat_id = ?1")?;
    let items = stmt
        .query_map(params![chat_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

#[derive(Debug, Clone)]
pub struct Compaction {
    pub summary: String,
    pub through_message_id: String,
    pub messages_removed: usize,
}

pub fn insert_compaction(
    conn: &Connection,
    chat_id: &str,
    summary: &str,
    through_message_id: &str,
    messages_removed: usize,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO chat_compactions (id, chat_id, summary, through_message_id, messages_removed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            uuid::Uuid::new_v4().to_string(),
            chat_id,
            summary,
            through_message_id,
            messages_removed as i64,
            now()
        ],
    )?;
    Ok(())
}

pub fn latest_compaction(conn: &Connection, chat_id: &str) -> AppResult<Option<Compaction>> {
    conn.query_row(
        "SELECT summary, through_message_id, messages_removed FROM chat_compactions
         WHERE chat_id = ?1 ORDER BY created_at DESC LIMIT 1",
        params![chat_id],
        |row| {
            Ok(Compaction {
                summary: row.get(0)?,
                through_message_id: row.get(1)?,
                messages_removed: row.get::<_, i64>(2)? as usize,
            })
        },
    )
    .optional()
    .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flux-db-test-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("flux.db")
    }

    fn user_version(conn: &Connection) -> i64 {
        conn.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn fresh_database_migrates_to_latest_without_backup() {
        let path = temp_db("fresh");
        let conn = open(&path).expect("open fresh database");
        assert_eq!(user_version(&conn), SCHEMA_VERSION);
        let index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_messages_chat_turn'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index, 1);
        assert!(!path.parent().unwrap().join("backups").exists());
        drop(conn);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn legacy_unversioned_database_is_backed_up_and_preserved() {
        let path = temp_db("legacy");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(BASE_SCHEMA).unwrap();
            conn.execute(
                "INSERT INTO chats (id, title, created_at, updated_at) VALUES ('c1', 'Keep me', 1, 1)",
                [],
            )
            .unwrap();
            assert_eq!(user_version(&conn), 0);
        }
        let conn = open(&path).expect("upgrade legacy database");
        assert_eq!(user_version(&conn), SCHEMA_VERSION);
        let title: String = conn
            .query_row("SELECT title FROM chats WHERE id = 'c1'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Keep me");
        let index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_changes_turn'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index, 1);
        let backups: Vec<_> = std::fs::read_dir(path.parent().unwrap().join("backups"))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].file_name().to_string_lossy().contains("v1-to-v2"));
        drop(conn);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn newer_database_is_rejected_without_changes() {
        let path = temp_db("newer");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE future_data (value TEXT); INSERT INTO future_data VALUES ('safe'); PRAGMA user_version = 99;").unwrap();
        }
        let err = match open(&path) {
            Ok(_) => panic!("newer schema must be rejected"),
            Err(err) => err,
        };
        assert_eq!(err.code, "db-newer");
        assert!(err.message.contains("was not changed"));
        assert!(!path.parent().unwrap().join("backups").exists());
        let conn = Connection::open(&path).unwrap();
        assert_eq!(user_version(&conn), 99);
        let value: String = conn
            .query_row("SELECT value FROM future_data", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "safe");
        drop(conn);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn failed_migration_keeps_database_and_reports_backup() {
        let path = temp_db("failed");
        {
            let conn = Connection::open(&path).unwrap();
            // Looks like an old database but is missing the tables the v2
            // indexes need, so the index migration fails.
            conn.execute_batch(
                "CREATE TABLE chats (id TEXT PRIMARY KEY, title TEXT);
                 INSERT INTO chats (id, title) VALUES ('c1', 'Still here');",
            )
            .unwrap();
        }
        let err = match open(&path) {
            Ok(_) => panic!("broken schema must fail migration"),
            Err(err) => err,
        };
        assert_eq!(err.code, "db-migration");
        assert!(err.message.contains("not erased"));
        assert!(err.message.contains("backup"));
        let backup_dir = path.parent().unwrap().join("backups");
        let backups: Vec<_> = std::fs::read_dir(&backup_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(backups.len(), 1);
        let backup = Connection::open(backups[0].path()).unwrap();
        let title: String = backup
            .query_row("SELECT title FROM chats WHERE id = 'c1'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Still here");
        drop(backup);

        let original = Connection::open(&path).unwrap();
        assert_eq!(user_version(&original), 0);
        let title: String = original
            .query_row("SELECT title FROM chats WHERE id = 'c1'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Still here");
        let index: i64 = original
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_messages_chat_turn'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index, 0);
        drop(original);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
