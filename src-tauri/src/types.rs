use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

fn default_theme() -> String {
    "system".into()
}
fn default_accent() -> String {
    "blue".into()
}
fn default_language() -> String {
    "default".into()
}
fn default_permission() -> String {
    "ask".into()
}
fn default_panel_tab() -> String {
    "todo".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_language")]
    pub language: String,
    pub sidebar_collapsed: bool,
    pub right_panel_open: bool,
    #[serde(default = "default_panel_tab")]
    pub right_panel_tab: String,
    #[serde(default = "default_permission")]
    pub permission_mode: String,
    pub plan_mode: bool,
    pub auto_update: bool,
    pub effort_by_model: HashMap<String, String>,
    pub enabled_models: HashMap<String, Vec<String>>,
    pub model_effort_overrides: HashMap<String, bool>,
    pub recent_folders: Vec<String>,
    pub last_browser_url: Option<String>,
    pub last_chat_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            accent: default_accent(),
            language: default_language(),
            sidebar_collapsed: false,
            right_panel_open: false,
            right_panel_tab: default_panel_tab(),
            permission_mode: default_permission(),
            plan_mode: false,
            auto_update: default_true(),
            effort_by_model: HashMap::new(),
            enabled_models: HashMap::new(),
            model_effort_overrides: HashMap::new(),
            recent_folders: Vec::new(),
            last_browser_url: None,
            last_chat_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: Option<String>,
    pub key_url: Option<String>,
    pub connected: bool,
    pub model_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProviderInfo {
    pub id: String,
    pub name: String,
    pub key_url: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub provider_id: String,
    pub provider_name: String,
    pub context_window: Option<u64>,
    pub supports_effort: bool,
    pub effort_levels: Vec<String>,
    pub supports_vision: bool,
    pub supports_tools: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub context_window: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub plan_mode: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub id: String,
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeEntry {
    pub id: String,
    pub path: String,
    pub relative_path: String,
    pub additions: u64,
    pub deletions: u64,
    pub status: String,
    pub turn_id: String,
    pub created_at: i64,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub id: String,
    pub role: String,
    pub blocks: Value,
    pub created_at: i64,
    pub turn_id: Option<String>,
    pub meta: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDetail {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub plan_mode: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub messages: Vec<StoredMessage>,
    pub todos: Vec<TodoItem>,
    pub changes: Vec<ChangeEntry>,
    pub last_usage: Option<Usage>,
    pub flux_md_loaded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSessionInfo {
    pub id: String,
    pub title: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    pub created_at: i64,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub commit: String,
    pub build_date: String,
    pub os: String,
    pub webview: String,
    pub source_url: String,
    pub updates_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub settings: AppSettings,
    pub chats: Vec<ChatSummary>,
    pub providers: Vec<ProviderInfo>,
    pub models: Vec<ModelInfo>,
    pub app: AppInfo,
    pub default_folder: String,
    pub documents_project: String,
    pub documents_project_created: bool,
    pub app_data: String,
    pub prompt_path: String,
    pub flux_md_loaded: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    pub id: String,
    pub name: String,
    pub args: Value,
    pub diff: Option<String>,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    pub request_id: String,
    pub tool: String,
    pub summary: String,
    pub detail: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub diff: Option<String>,
    pub catastrophic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskQuestion {
    pub id: String,
    pub question: String,
    pub header: String,
    pub options: Vec<AskOption>,
    pub multiple: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskRequest {
    pub request_id: String,
    pub questions: Vec<AskQuestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskAnswer {
    pub question_id: String,
    pub values: Vec<String>,
    pub other: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentMeta {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PermissionDecision {
    AllowOnce,
    AllowChat,
    Deny,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AgentEvent {
    TurnStart {
        turn_id: String,
    },
    Status {
        kind: String,
        tool: Option<String>,
        detail: Option<String>,
    },
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ReasoningDone {
        duration_ms: u64,
    },
    ToolStart {
        tool: ToolView,
    },
    ToolEnd {
        id: String,
        ok: bool,
        result: Option<String>,
        error: Option<String>,
        diff: Option<String>,
        additions: Option<u64>,
        deletions: Option<u64>,
        duration_ms: u64,
    },
    Permission {
        request: PermissionRequest,
    },
    Ask {
        request: AskRequest,
    },
    Plan {
        text: String,
    },
    Todo {
        items: Vec<TodoItem>,
    },
    Change {
        change: ChangeEntry,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        context_window: Option<u64>,
    },
    Compacted {
        summary: String,
        messages_removed: usize,
    },
    Error {
        code: String,
        message: String,
        detail: Option<String>,
    },
    Done {
        turn_id: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandOutputEvent {
    pub session_id: String,
    pub chat_id: String,
    pub stream: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandExitEvent {
    pub session_id: String,
    pub chat_id: String,
    pub code: Option<i32>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAutoOpen {
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesChangedEvent {
    pub chat_id: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUpdateEvent {
    pub provider_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub chat_id: String,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub permission_mode: String,
    #[serde(default)]
    pub plan_mode: bool,
    #[serde(default)]
    pub images: Vec<InlineImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineImage {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatExport {
    pub markdown: String,
    pub suggested_name: String,
}
