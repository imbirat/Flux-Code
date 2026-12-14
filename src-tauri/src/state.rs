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
}

impl AppState {
    pub fn new(paths: AppPaths, db: Connection) -> Self {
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
        }
    }

    pub fn lock_db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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
        if let Ok(mut map) = self.terminal.lock() {
            if let Some(runtime) = map.get_mut(session_id) {
                if runtime.output.len() < 1_500_000 {
                    runtime.output.push_str(chunk);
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
