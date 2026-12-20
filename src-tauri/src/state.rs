use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::types::{AskAnswer, PermissionDecision};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct PermissionReply {
    pub decision: PermissionDecision,
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TerminalRuntime {
    pub id: String,
    pub chat_id: String,
    pub title: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    pub pid: Option<u32>,
    pub output: String,
    pub created_at: i64,
}

pub struct AppState {
    pub paths: AppPaths,
    pub db: Mutex<Connection>,
    pub http: reqwest::Client,
    pub cancels: Mutex<HashMap<String, CancellationToken>>,
    pub permissions: Mutex<HashMap<String, oneshot::Sender<PermissionReply>>>,
    pub asks: Mutex<HashMap<String, oneshot::Sender<Vec<AskAnswer>>>>,
    pub allowed: Mutex<HashSet<String>>,
    pub terminal: Mutex<HashMap<String, TerminalRuntime>>,
    pub active_turns: Mutex<HashSet<String>>,
    /// Set when the local database could not be opened or migrated at startup.
    /// The app still opens so the UI can show an actionable error instead of
    /// crashing, and keeps the original database untouched on disk.
    pub init_error: Mutex<Option<AppError>>,
}

impl AppState {
    pub fn new(paths: AppPaths, db: Connection) -> Self {
        Self::with_init_error(paths, db, None)
    }

    pub fn with_init_error(paths: AppPaths, db: Connection, init_error: Option<AppError>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(format!("Flux-Code/{}", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .unwrap_or_default();
        Self {
            paths,
            db: Mutex::new(db),
            http,
            cancels: Mutex::new(HashMap::new()),
            permissions: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            allowed: Mutex::new(HashSet::new()),
            terminal: Mutex::new(HashMap::new()),
            active_turns: Mutex::new(HashSet::new()),
            init_error: Mutex::new(init_error),
        }
    }

    pub fn lock_db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Called by bootstrap. If startup could not open the database, retry now
    /// (so the Retry button can recover after the user frees space, fixes
    /// permissions or replaces the file) and surface the actionable error.
    pub fn ensure_db_ready(&self) -> AppResult<()> {
        let stored = self
            .init_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(previous) = stored else {
            return Ok(());
        };
        match crate::db::open(&self.paths.db_path) {
            Ok(conn) => {
                {
                    let mut guard = self.lock_db();
                    *guard = conn;
                }
                let _ = crate::db::mark_stale_sessions(&self.lock_db());
                let mut slot = self
                    .init_error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *slot = None;
                Ok(())
            }
            Err(err) => {
                let mut slot = self
                    .init_error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *slot = Some(err.clone());
                // Prefer the freshly opened error because it includes the
                // current backup path and cause; fall back to the startup one.
                if err.code.starts_with("db-") {
                    Err(err)
                } else {
                    Err(previous)
                }
            }
        }
    }

    pub fn is_allowed(&self, key: &str) -> bool {
        self.allowed
            .lock()
            .map(|set| set.contains(key))
            .unwrap_or(false)
    }

    pub fn allow(&self, key: String) {
        if let Ok(mut set) = self.allowed.lock() {
            set.insert(key);
        }
    }

    pub fn terminal_append(&self, session_id: &str, chunk: &str) {
        const MAX_CHARS: usize = 200_000;
        if let Ok(mut map) = self.terminal.lock() {
            if let Some(runtime) = map.get_mut(session_id) {
                runtime.output.push_str(chunk);
                let count = runtime.output.chars().count();
                if count > MAX_CHARS {
                    let skip = count - MAX_CHARS;
                    runtime.output = runtime.output.chars().skip(skip).collect();
                }
            }
        }
    }

    pub fn terminal_status(&self, session_id: &str, status: &str) {
        if let Ok(mut map) = self.terminal.lock() {
            if let Some(runtime) = map.get_mut(session_id) {
                runtime.status = status.to_string();
            }
        }
    }
}
