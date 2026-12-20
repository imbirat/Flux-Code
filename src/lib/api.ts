import { invoke, Channel } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import type {
  AgentEvent,
  AppSettings,
  AskAnswer,
  Bootstrap,
  BrowserBounds,
  ChangeDiff,
  ChatDetail,
  ChatExport,
  ChatSummary,
  CompactionResult,
  ConnectResult,
  FileItem,
  FluxMdInfo,
  ModelInfo,
  PermissionDecision,
  ProviderInfo,
  RestoreResult,
  SendMessageRequest,
  TerminalSessionInfo,
} from "./types";

export class CommandError extends Error {
  code: string;
  detail?: string;
  constructor(code: string, message: string, detail?: string) {
    super(message);
    this.name = "CommandError";
    this.code = code;
    this.detail = detail;
  }
}

export function toCommandError(error: unknown): CommandError {
  if (error instanceof CommandError) return error;
  if (error && typeof error === "object") {
    const value = error as Record<string, unknown>;
    if (typeof value.message === "string") {
      return new CommandError(
        typeof value.code === "string" ? value.code : "error",
        value.message,
        typeof value.detail === "string" ? value.detail : undefined,
      );
    }
  }
  if (typeof error === "string") return new CommandError("error", error);
  return new CommandError("error", "Something went wrong.");
}

async function call<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch (error) {
    throw toCommandError(error);
  }
}

export const api = {
  bootstrap: () => call<Bootstrap>("bootstrap"),
  hasActiveWork: () => call<boolean>("has_active_work"),
  saveSettings: (settings: AppSettings) =>
    call<AppSettings>("save_settings", { settings }),
  getSettings: () => call<AppSettings>("get_settings"),
  listChats: () => call<ChatSummary[]>("list_chats"),
  createChat: (folder?: string | null) =>
    call<ChatSummary>("create_chat", { folder: folder ?? null }),
  getChat: (chatId: string) => call<ChatDetail>("get_chat", { chatId }),
  renameChat: (chatId: string, title: string) =>
    call<void>("rename_chat", { chatId, title }),
  deleteChat: (chatId: string) => call<void>("delete_chat", { chatId }),
  deleteAllChats: () => call<void>("delete_all_chats"),
  setChatFolder: (chatId: string, folder?: string | null) =>
    call<ChatDetail>("set_chat_folder", { chatId, folder: folder ?? null }),
  setChatOptions: (
    chatId: string,
    options: {
      provider?: string | null;
      model?: string | null;
      effort?: string | null;
      planMode?: boolean | null;
    },
  ) =>
    call<ChatSummary>("set_chat_options", {
      chatId,
      provider: options.provider ?? null,
      model: options.model ?? null,
      effort: options.effort ?? null,
      planMode: options.planMode ?? null,
    }),
  stopTurn: (chatId: string) => call<void>("stop_turn", { chatId }),
  permissionReply: (
    requestId: string,
    decision: PermissionDecision,
    reason?: string,
  ) =>
    call<void>("permission_reply", {
      requestId,
      decision,
      reason: reason ?? null,
    }),
  askReply: (requestId: string, answers: AskAnswer[]) =>
    call<void>("ask_reply", { requestId, answers }),
  approvePlan: (chatId: string, plan: string) =>
    call<import("./types").TodoItem[]>("approve_plan", { chatId, plan }),
  compactChat: (chatId: string, provider: string, model: string) =>
    call<CompactionResult>("compact_chat", { chatId, provider, model }),
  getChangeDiff: (changeId: string) =>
    call<ChangeDiff>("get_change_diff", { changeId }),
  acceptChange: (changeId: string) =>
    call<void>("accept_change", { changeId }),
  rejectChange: (changeId: string) =>
    call<RestoreResult>("reject_change", { changeId }),
  restoreTurn: (chatId: string, turnId: string) =>
    call<RestoreResult>("restore_turn", { chatId, turnId }),
  terminalStart: (chatId: string, command: string, cwd?: string | null) =>
    call<TerminalSessionInfo>("terminal_start", {
      chatId,
      command,
      cwd: cwd ?? null,
    }),
  terminalList: (chatId: string) =>
    call<TerminalSessionInfo[]>("terminal_list", { chatId }),
  terminalOutput: (sessionId: string) =>
    call<string>("terminal_output", { sessionId }),
  terminalStop: (sessionId: string) =>
    call<void>("terminal_stop", { sessionId }),
  terminalClear: (sessionId: string) =>
    call<void>("terminal_clear", { sessionId }),
  listProviders: () => call<ProviderInfo[]>("list_providers"),
  allModels: () => call<ModelInfo[]>("all_models"),
  connectProvider: (providerId: string, apiKey: string) =>
    call<ConnectResult>("connect_provider", { providerId, apiKey }),
  refreshProviderModels: (providerId: string) =>
    call<ModelInfo[]>("refresh_provider_models", { providerId }),
  disconnectProvider: (providerId: string) =>
    call<ProviderInfo[]>("disconnect_provider", { providerId }),
  getSearchProviders: () =>
    call<import("./types").SearchProviderInfo[]>("get_search_providers"),
  connectSearchProvider: (providerId: string, apiKey: string) =>
    call<import("./types").SearchProviderInfo[]>("connect_search_provider", {
      providerId,
      apiKey,
    }),
  disconnectSearchProvider: (providerId: string) =>
    call<import("./types").SearchProviderInfo[]>("disconnect_search_provider", {
      providerId,
    }),
  addCustomProvider: (
    name: string,
    baseUrl: string,
    apiKey?: string | null,
  ) =>
    call<ConnectResult>("add_custom_provider", {
      name,
      baseUrl,
      apiKey: apiKey ?? null,
    }),
  updateCustomProvider: (
    providerId: string,
    name: string,
    baseUrl: string,
    apiKey?: string | null,
  ) =>
    call<ConnectResult>("update_custom_provider", {
      providerId,
      name,
      baseUrl,
      apiKey: apiKey ?? null,
    }),
  removeCustomProvider: (providerId: string) =>
    call<ProviderInfo[]>("remove_custom_provider", { providerId }),
  setEnabledModels: (providerId: string, modelIds: string[]) =>
    call<AppSettings>("set_enabled_models", { providerId, modelIds }),
  addManualModel: (
    providerId: string,
    modelId: string,
    name: string,
  ) =>
    call<ModelInfo[]>("add_manual_model", {
      providerId,
      modelId,
      name,
    }),
  setEffortOverride: (
    providerId: string,
    modelId: string,
    enabled: boolean,
  ) =>
    call<ModelInfo[]>("set_effort_override", {
      providerId,
      modelId,
      enabled,
    }),
  searchFiles: (chatId: string, query: string) =>
    call<FileItem[]>("search_files", { chatId, query }),
  readFluxMd: (chatId: string) =>
    call<FluxMdInfo>("read_flux_md", { chatId }),
  writeFluxMd: (chatId: string, content: string) =>
    call<FluxMdInfo>("write_flux_md", { chatId, content }),
  exportChat: (chatId: string, path?: string | null) =>
    call<ChatExport>("export_chat", { chatId, path: path ?? null }),
  openPath: (path: string) => call<void>("open_path", { path }),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
  browserShow: (url: string | null, bounds: BrowserBounds) =>
    call<string>("browser_show", { url, bounds }),
  browserSetBounds: (bounds: BrowserBounds) =>
    call<void>("browser_set_bounds", { bounds }),
  browserHide: () => call<void>("browser_hide"),
  browserNavigate: (url: string) =>
    call<string>("browser_navigate", { url }),
  browserReload: () => call<void>("browser_reload"),
  browserHistory: (direction: "back" | "forward") =>
    call<void>("browser_history", { direction }),
  browserState: () => call<string | null>("browser_state"),
  defaultFolder: () => call<string>("default_folder"),
  pathExists: (path: string) => call<boolean>("path_exists", { path }),
  saveTextFile: (path: string, content: string) =>
    call<void>("save_text_file", { request: { path, content } }),
};

export function sendMessage(
  request: SendMessageRequest,
  onEvent: (event: AgentEvent) => void,
  signal?: { cancelled: boolean },
) {
  const channel = new Channel<AgentEvent>();
  channel.onmessage = (event) => {
    if (signal?.cancelled) return;
    onEvent(event);
  };
  return call<void>("send_message", { request, channel });
}

export function pickFolder(title: string): Promise<string | null> {
  return openDialog({
    directory: true,
    multiple: false,
    title,
  }).then((value) => (typeof value === "string" ? value : null));
}

export function pickSavePath(
  title: string,
  defaultPath?: string,
): Promise<string | null> {
  return saveDialog({
    defaultPath,
    title,
    filters: [{ name: "Markdown", extensions: ["md"] }],
  }).then((value) => (typeof value === "string" ? value : null));
}

export function pickFiles(title: string): Promise<string[]> {
  return openDialog({
    directory: false,
    multiple: true,
    title,
  }).then((value) => {
    if (Array.isArray(value)) return value.filter((item): item is string => typeof item === "string");
    return typeof value === "string" ? [value] : [];
  });
}

export async function openExternal(url: string) {
  try {
    await openUrl(url);
  } catch {
    window.open(url, "_blank");
  }
}

export function onAppEvent<T>(
  name: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  return listen<T>(name, (event) => handler(event.payload));
}
