export type Theme = "system" | "dark" | "light";
export type Accent = "default" | "blue" | "purple" | "red" | "white";
export type Language = "default" | "en-US" | "pt-BR" | "es-ES";
export type PermissionMode = "ask" | "approve" | "full";
export type PanelTab = "todo" | "browser" | "changes" | "terminal";

export interface AppSettings {
  theme: Theme;
  accent: Accent;
  language: Language;
  sidebarCollapsed: boolean;
  rightPanelOpen: boolean;
  rightPanelTab: PanelTab;
  permissionMode: PermissionMode;
  planMode: boolean;
  autoUpdate: boolean;
  effortByModel: Record<string, string>;
  enabledModels: Record<string, string[]>;
  modelEffortOverrides: Record<string, boolean>;
  recentFolders: string[];
  lastBrowserUrl: string | null;
  lastChatId: string | null;
}

export interface ProviderInfo {
  id: string;
  name: string;
  kind: string;
  baseUrl: string | null;
  keyUrl: string | null;
  connected: boolean;
  modelCount: number;
}

export interface SearchProviderInfo {
  id: string;
  name: string;
  keyUrl: string;
  connected: boolean;
}

export interface ModelInfo {
  id: string;
  name: string;
  providerId: string;
  providerName: string;
  contextWindow: number | null;
  supportsEffort: boolean;
  effortLevels: string[];
  supportsVision: boolean;
  supportsTools: boolean;
}

export interface Usage {
  inputTokens: number;
  outputTokens: number;
  contextWindow: number | null;
}

export interface ChatSummary {
  id: string;
  title: string;
  folder: string | null;
  provider: string | null;
  model: string | null;
  effort: string | null;
  planMode: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface TodoItem {
  id: string;
  content: string;
  status: string;
}

export interface ChangeEntry {
  id: string;
  path: string;
  relativePath: string;
  additions: number;
  deletions: number;
  status: string;
  turnId: string;
  createdAt: number;
  kind: string;
}

export type Block =
  | { type: "text"; text: string }
  | { type: "plan"; text: string }
  | {
      type: "tool";
      id: string;
      name: string;
      args: unknown;
      status: string;
      result: string | null;
      error: string | null;
      diff: string | null;
      additions: number;
      deletions: number;
      durationMs: number;
      meta?: unknown;
    }
  | { type: "error"; code?: string; message: string; detail?: string | null }
  | { type: "stopped" }
  | {
      type: "attachment";
      path: string;
      name: string;
      kind: string;
      size: number;
    }
  | { type: "summary"; text: string };

export interface StoredMessage {
  id: string;
  role: "user" | "assistant" | "system";
  blocks: Block[];
  createdAt: number;
  turnId: string | null;
  meta: Record<string, unknown>;
}

export interface ChatDetail {
  id: string;
  title: string;
  folder: string | null;
  provider: string | null;
  model: string | null;
  effort: string | null;
  planMode: boolean;
  createdAt: number;
  updatedAt: number;
  messages: StoredMessage[];
  todos: TodoItem[];
  changes: ChangeEntry[];
  lastUsage: Usage | null;
  fluxMdLoaded: boolean;
}

export interface AppInfo {
  version: string;
  commit: string;
  buildDate: string;
  os: string;
  webview: string;
  sourceUrl: string;
  updatesUrl: string | null;
}

export interface Bootstrap {
  settings: AppSettings;
  chats: ChatSummary[];
  providers: ProviderInfo[];
  models: ModelInfo[];
  app: AppInfo;
  defaultFolder: string;
  documentsProject: string;
  documentsProjectCreated: boolean;
  appData: string;
  promptPath: string;
  fluxMdLoaded: boolean;
}

export interface ToolView {
  id: string;
  name: string;
  args: unknown;
  diff: string | null;
  additions: number | null;
  deletions: number | null;
}

export interface PermissionRequest {
  requestId: string;
  tool: string;
  summary: string;
  detail: string | null;
  command: string | null;
  path: string | null;
  diff: string | null;
  catastrophic: boolean;
}

export interface AskOption {
  label: string;
  description: string | null;
}

export interface AskQuestion {
  id: string;
  question: string;
  header: string;
  options: AskOption[];
  multiple: boolean;
}

export interface AskRequest {
  requestId: string;
  questions: AskQuestion[];
}

export interface AskAnswer {
  questionId: string;
  values: string[];
  other: string | null;
}

export interface AttachmentMeta {
  path: string;
  name: string;
  kind: string;
  size: number;
}

export type PermissionDecision = "allowOnce" | "allowChat" | "deny";

export type AgentEvent =
  | { type: "turnStart"; turnId: string }
  | { type: "status"; kind: string; tool: string | null; detail: string | null }
  | { type: "textDelta"; text: string }
  | { type: "reasoningDelta"; text: string }
  | { type: "reasoningDone"; durationMs: number }
  | { type: "toolStart"; tool: ToolView }
  | {
      type: "toolEnd";
      id: string;
      ok: boolean;
      result: string | null;
      error: string | null;
      diff: string | null;
      additions: number | null;
      deletions: number | null;
      durationMs: number;
    }
  | { type: "permission"; request: PermissionRequest }
  | { type: "ask"; request: AskRequest }
  | { type: "plan"; text: string }
  | { type: "todo"; items: TodoItem[] }
  | { type: "change"; change: ChangeEntry }
  | {
      type: "usage";
      inputTokens: number;
      outputTokens: number;
      contextWindow: number | null;
    }
  | { type: "compacted"; summary: string; messagesRemoved: number }
  | { type: "error"; code: string; message: string; detail: string | null }
  | { type: "done"; turnId: string };

export interface SendMessageRequest {
  chatId: string;
  text: string;
  attachments: string[];
  provider: string;
  model: string;
  effort: string;
  permissionMode: PermissionMode;
  planMode: boolean;
  images: InlineImage[];
}

export interface InlineImage {
  name: string;
  mime: string;
  data: string;
}

export interface TerminalSessionInfo {
  id: string;
  title: string;
  command: string;
  cwd: string;
  status: string;
  createdAt: number;
  pid: number | null;
}

export interface FileItem {
  path: string;
  name: string;
  size: number;
  modified: number;
}

export interface FluxMdInfo {
  path: string;
  content: string;
  exists: boolean;
}

export interface ChangeDiff {
  diff: string;
  kind: string;
}

export interface ChatExport {
  markdown: string;
  suggestedName: string;
}

export interface ConnectResult {
  provider: ProviderInfo;
  models: ModelInfo[];
  selected: string[];
}

export interface CompactionResult {
  summary: string;
  messagesRemoved: number;
}

export interface RestoreResult {
  restored: number;
  skipped: string[];
}

export interface CommandOutputEvent {
  sessionId: string;
  chatId: string;
  stream: string;
  text: string;
}

export interface CommandExitEvent {
  sessionId: string;
  chatId: string;
  code: number | null;
  status: string;
}

export interface BrowserPageLoadEvent {
  url: string;
  event: "started" | "finished";
}

export interface FilesChangedEvent {
  chatId: string;
  path: string | null;
}

export interface BrowserBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface AppError {
  code: string;
  message: string;
  detail?: string;
}

export interface UiDraft {
  turnId: string | null;
  startedAt: number;
  blocks: Block[];
  status: { kind: string; tool: string | null; detail: string | null } | null;
  permission: PermissionRequest | null;
  ask: AskRequest | null;
  plan: string | null;
  stopped: boolean;
  usage: Usage | null;
}

export interface ChatTurnSession {
  chatId: string;
  sending: boolean;
  failed: boolean;
  pending: {
    blocks: Block[];
    createdAt: number;
    turnId: string | null;
  } | null;
  draft: UiDraft;
}

export interface ModelChoice {
  providerId: string;
  modelId: string;
  effort: string;
}
