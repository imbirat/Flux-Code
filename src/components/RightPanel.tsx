import { useCallback, useEffect, useRef, useState } from "react";
import {
  Check,
  CircleStop,
  Copy,
  FileCode2,
  FilePenLine,
  FolderPlus,
  Loader2,
  Play,
  SquareTerminal,
  Trash2,
  X,
} from "lucide-react";
import { api, onAppEvent, toCommandError } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { useToast } from "../lib/toast";
import type {
  ChangeEntry,
  PanelTab,
  TerminalSessionInfo,
  TodoItem,
} from "../lib/types";
import { cn, relativePath, truncate } from "../lib/utils";
import { BrowserPanel, type BrowserNavigation } from "./BrowserPanel";
import { DiffView } from "./Blocks";
import { Button, IconButton } from "./ui";

const changeIcon = (kind: string, path: string) => {
  if (kind === "directory") return <FolderPlus size={13} />;
  if (path.endsWith("-deleted")) return <Trash2 size={13} />;
  return <FilePenLine size={13} />;
};

export function RightPanel({
  chatId,
  folder,
  tab,
  onTabChange,
  todos,
  changes,
  browserNavigation,
  browserReloadToken,
  initialBrowserUrl,
  suspended,
  onClose,
  onChangeMutation,
  onBrowserNavigationConsumed,
}: {
  chatId: string;
  folder: string;
  tab: PanelTab;
  onTabChange: (tab: PanelTab) => void;
  todos: TodoItem[];
  changes: ChangeEntry[];
  browserNavigation: BrowserNavigation | null;
  browserReloadToken: number;
  initialBrowserUrl: string | null;
  suspended: boolean;
  onClose: () => void;
  onChangeMutation: () => void;
  onBrowserNavigationConsumed: (token: number) => void;
}) {
  const { t } = useI18n();
  const done = todos.filter((item) => item.status === "done").length;

  return (
    <aside className="right-panel">
      <div className="panel-head">
        <div className="panel-tabs" role="tablist">
          {(["todo", "browser", "changes", "terminal"] as PanelTab[]).map(
            (item) => (
              <button
                key={item}
                type="button"
                role="tab"
                aria-selected={tab === item}
                className={`panel-tab ${tab === item ? "is-active" : ""}`}
                onClick={() => onTabChange(item)}
              >
                {t(`panels.${item}`)}
                {item === "todo" && todos.length > 0 ? (
                  <span className="panel-count">
                    {done}/{todos.length}
                  </span>
                ) : null}
                {item === "changes" && changes.length > 0 ? (
                  <span className="panel-count">{changes.length}</span>
                ) : null}
              </button>
            ),
          )}
        </div>
        <IconButton label={t("panels.close")} onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <div className="panel-body">
        {tab === "todo" ? (
          <TodoTab todos={todos} />
        ) : tab === "browser" ? (
          <BrowserPanel
            active={tab === "browser"}
            suspended={suspended}
            initialUrl={initialBrowserUrl}
            navigation={browserNavigation}
            reloadToken={browserReloadToken}
            onNavigationConsumed={onBrowserNavigationConsumed}
          />
        ) : tab === "changes" ? (
          <ChangesTab
            chatId={chatId}
            changes={changes}
            folder={folder}
            onMutated={onChangeMutation}
          />
        ) : (
          <TerminalTab chatId={chatId} folder={folder} />
        )}
      </div>
    </aside>
  );
}

function TodoTab({ todos }: { todos: TodoItem[] }) {
  const { t } = useI18n();
  if (todos.length === 0) {
    return (
      <div className="panel-scroll">
        <div className="panel-empty">
          <ListTodoIcon />
          <h4>{t("todo.empty")}</h4>
          <p>{t("todo.emptyHint")}</p>
        </div>
      </div>
    );
  }
  const done = todos.filter((item) => item.status === "done").length;
  const percent = Math.round((done / todos.length) * 100);
  return (
    <div className="panel-scroll">
      <div className="panel-section-head">
        <span className="panel-section-title">{t("todo.title")}</span>
        <span className="panel-count">
          {t("todo.progress", { done, total: todos.length })}
        </span>
      </div>
      <div className="todo-progress" aria-hidden>
        <span style={{ width: `${percent}%` }} />
      </div>
      <div className="todo-list">
        {todos.map((item, index) => (
          <div
            key={item.id || index}
            className={cn(
              "todo-item",
              item.status === "done"
                ? "done"
                : item.status === "in_progress"
                  ? "progress"
                  : "",
            )}
          >
            <span className="todo-index">{String(index + 1).padStart(2, "0")}</span>
            <span
              className={cn(
                "todo-check",
                item.status === "done" && "done",
                item.status === "in_progress" && "progress",
              )}
            >
              {item.status === "done" ? (
                <Check size={10} />
              ) : item.status === "in_progress" ? (
                <Loader2 size={10} className="spin" />
              ) : null}
            </span>
            <span className="todo-text">{item.content}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function ListTodoIcon() {
  return <FileCode2 size={20} style={{ opacity: 0.5 }} />;
}

function ChangesTab({
  chatId,
  changes,
  folder,
  onMutated,
}: {
  chatId: string;
  changes: ChangeEntry[];
  folder: string;
  onMutated: () => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [diff, setDiff] = useState<string | null>(null);
  const [kind, setKind] = useState<string>("file");
  const [loading, setLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    setSelectedId(null);
    setDiff(null);
  }, [chatId]);

  const select = async (change: ChangeEntry) => {
    if (selectedId === change.id && diff !== null) {
      setSelectedId(null);
      setDiff(null);
      return;
    }
    setSelectedId(change.id);
    setLoading(true);
    try {
      const result = await api.getChangeDiff(change.id);
      setDiff(result.diff);
      setKind(result.kind);
    } catch (error) {
      setDiff(null);
      notify(toCommandError(error).message, "error");
    } finally {
      setLoading(false);
    }
  };

  const act = async (change: ChangeEntry, action: "accept" | "reject") => {
    setBusyId(change.id);
    try {
      if (action === "accept") {
        await api.acceptChange(change.id);
        notify(t("toasts.fileAccepted"), "success");
      } else {
        const result = await api.rejectChange(change.id);
        if (result.restored > 0) notify(t("toasts.fileRejected"), "success");
        if (result.skipped.length > 0) {
          notify(t("chat.restoreSkipped", { count: result.skipped.length }), "error");
        }
      }
      onMutated();
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setBusyId(null);
    }
  };

  if (changes.length === 0) {
    return (
      <div className="panel-scroll">
        <div className="panel-empty">
          <FilePenLine size={20} style={{ opacity: 0.5 }} />
          <h4>{t("changes.empty")}</h4>
          <p>{t("changes.emptyHint")}</p>
        </div>
      </div>
    );
  }

  const pending = changes.filter((change) => change.status === "pending").length;

  return (
    <div className="panel-scroll">
      <div className="panel-section-head">
        <span className="panel-section-title">
          {t("changes.changeCount", { count: changes.length })}
          {pending > 0 ? ` · ${t("changes.pending")} ${pending}` : ""}
        </span>
      </div>
        <div className="change-list">
          {changes.map((change) => (
            <div key={change.id}>
              <div
                className={cn(
                  "change-row",
                  selectedId === change.id && "is-active",
                )}
                onClick={() => void select(change)}
                role="button"
                tabIndex={0}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    void select(change);
                  }
                }}
              >
                <span className="change-icon">
                  {changeIcon(change.kind, change.relativePath)}
                </span>
                <span className="change-info">
                  <span className="change-path">
                    {relativePath(folder, change.path) || change.relativePath}
                  </span>
                  <span className="change-sub">
                    {t("changes.turn")} {truncate(change.turnId, 8)}
                  </span>
                </span>
                <span className="change-counts">
                  {change.additions > 0 ? (
                    <span className="add">+{change.additions}</span>
                  ) : null}
                  {change.deletions > 0 ? (
                    <span className="del">-{change.deletions}</span>
                  ) : null}
                </span>
                <span className={cn("change-status", change.status)}>
                  {t(`changes.status${capitalize(change.status)}`) !==
                  `changes.status${capitalize(change.status)}`
                    ? t(`changes.status${capitalize(change.status)}`)
                    : change.status}
                </span>
                {change.status === "pending" ? (
                  <span className="change-row-actions">
                    <button
                      type="button"
                      className="mini-icon-btn"
                      aria-label={t("changes.accept")}
                      title={t("changes.accept")}
                      disabled={busyId === change.id}
                      onClick={(event) => {
                        event.stopPropagation();
                        void act(change, "accept");
                      }}
                    >
                      <Check size={12} />
                    </button>
                    <button
                      type="button"
                      className="mini-icon-btn"
                      aria-label={t("changes.reject")}
                      title={t("changes.reject")}
                      disabled={busyId === change.id}
                      onClick={(event) => {
                        event.stopPropagation();
                        void act(change, "reject");
                      }}
                    >
                      <X size={12} />
                    </button>
                  </span>
                ) : null}
              </div>
              {selectedId === change.id ? (
                <div className="change-detail">
                  <div className="change-detail-head">
                    <span>{change.relativePath}</span>
                    <span className="spacer" />
                    {loading ? <Loader2 size={12} className="spin" /> : null}
                  </div>
                  <div className="change-diff">
                    {diff ? (
                      kind === "file" && diff.trim() ? (
                        <DiffView diff={diff} />
                      ) : (
                        <div className="mention-footer">
                          {t("changes.diffUnavailable")}
                        </div>
                      )
                    ) : !loading ? (
                      <div className="mention-footer">
                        {t("changes.diffUnavailable")}
                      </div>
                    ) : null}
                  </div>
                </div>
              ) : null}
            </div>
          ))}
        </div>
    </div>
  );
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function TerminalTab({ chatId, folder }: { chatId: string; folder: string }) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [sessions, setSessions] = useState<TerminalSessionInfo[]>([]);
  const [outputs, setOutputs] = useState<Record<string, string>>({});
  const [command, setCommand] = useState("");
  const [starting, setStarting] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const logRefs = useRef<Record<string, HTMLDivElement | null>>({});

  const refresh = useCallback(async () => {
    try {
      const list = await api.terminalList(chatId);
      setSessions(list);
      const next: Record<string, string> = {};
      for (const session of list) {
        next[session.id] = await api.terminalOutput(session.id);
      }
      setOutputs((current) => ({ ...current, ...next }));
    } catch {
      // The chat may be gone; the tab simply stays empty.
    }
  }, [chatId]);

  useEffect(() => {
    setSessions([]);
    setOutputs({});
    void refresh();
  }, [chatId, refresh]);

  useEffect(() => {
    const unlisteners: Promise<() => void>[] = [
      onAppEvent<{ sessionId: string; chatId: string; text: string }>(
        "command-output",
        (payload) => {
          setOutputs((current) => ({
            ...current,
            [payload.sessionId]: (current[payload.sessionId] ?? "") + payload.text,
          }));
        },
      ),
      onAppEvent<{
        sessionId: string;
        chatId: string;
        code: number | null;
        status: string;
      }>("command-exit", (payload) => {
        setSessions((current) =>
          current.map((session) =>
            session.id === payload.sessionId
              ? { ...session, status: payload.status }
              : session,
          ),
        );
      }),
      onAppEvent<string>("command-stopped", (sessionId) => {
        setSessions((current) =>
          current.map((session) =>
            session.id === sessionId
              ? { ...session, status: "stopped" }
              : session,
          ),
        );
      }),
    ];
    return () => {
      for (const promise of unlisteners) {
        void promise.then((unlisten) => unlisten());
      }
    };
  }, []);

  // Pick up sessions the agent starts mid-turn.
  useEffect(() => {
    const timer = window.setInterval(() => {
      void refresh();
    }, 4000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    for (const element of Object.values(logRefs.current)) {
      if (element) element.scrollTop = element.scrollHeight;
    }
  }, [outputs]);

  const run = async () => {
    const value = command.trim();
    if (!value || starting) return;
    setStarting(true);
    try {
      const session = await api.terminalStart(chatId, value);
      setCommand("");
      setSessions((current) => [...current, session]);
      setOutputs((current) => ({ ...current, [session.id]: "" }));
      notify(t("terminal.started"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setStarting(false);
    }
  };

  const stop = async (session: TerminalSessionInfo) => {
    try {
      await api.terminalStop(session.id);
      notify(t("terminal.killed"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  };

  const clear = async (sessionId: string) => {
    try {
      await api.terminalClear(sessionId);
      setOutputs((current) => ({ ...current, [sessionId]: "" }));
    } catch {
      // ignore
    }
  };

  const copy = async (sessionId: string) => {
    try {
      await navigator.clipboard.writeText(outputs[sessionId] ?? "");
      setCopiedId(sessionId);
      window.setTimeout(() => setCopiedId(null), 1400);
    } catch {
      // ignore
    }
  };

  const statusLabel = (status: string) => {
    const key = `terminal.${status}`;
    const label = t(key);
    return label === key ? status : label;
  };

  return (
    <div className="terminal-panel">
      <div className="panel-scroll" style={{ flex: 1, minHeight: 0 }}>
        {sessions.length === 0 ? (
          <div className="terminal-empty">
            <SquareTerminal size={18} style={{ opacity: 0.5, marginBottom: 6 }} />
            <div>{t("terminal.empty")}</div>
            <div style={{ fontSize: 11, marginTop: 3, color: "var(--text-faint)" }}>
              {t("terminal.emptyHint")}
            </div>
          </div>
        ) : (
          sessions.map((session) => (
            <div className="terminal-session" key={session.id}>
              <div className="terminal-session-head">
                <span className="terminal-session-title" title={session.command}>
                  {session.title}
                </span>
                <span
                  className={cn(
                    "terminal-status",
                    session.status === "running" && "running",
                  )}
                >
                  {statusLabel(session.status)}
                </span>
                <button
                  type="button"
                  className="mini-icon-btn"
                  aria-label={t("common.copy")}
                  title={t("common.copy")}
                  onClick={() => void copy(session.id)}
                >
                  {copiedId === session.id ? (
                    <Check size={12} />
                  ) : (
                    <Copy size={12} />
                  )}
                </button>
                <button
                  type="button"
                  className="mini-icon-btn"
                  aria-label={t("terminal.clear")}
                  title={t("terminal.clear")}
                  onClick={() => void clear(session.id)}
                >
                  <EraserIcon />
                </button>
                {session.status === "running" ? (
                  <button
                    type="button"
                    className="mini-icon-btn"
                    aria-label={t("terminal.stop")}
                    title={t("terminal.stop")}
                    onClick={() => void stop(session)}
                  >
                    <CircleStop size={13} />
                  </button>
                ) : null}
              </div>
              <div
                className="terminal-log"
                ref={(element) => {
                  logRefs.current[session.id] = element;
                }}
              >
                {outputs[session.id] || ""}
              </div>
            </div>
          ))
        )}
      </div>
      <div className="terminal-composer">
        <div className="terminal-cwd" title={folder}>
          {t("terminal.cwd")}: {folder}
        </div>
        <div className="terminal-input-row">
          <input
            className="input"
            value={command}
            placeholder={t("terminal.placeholder")}
            aria-label={t("terminal.placeholder")}
            spellCheck={false}
            onChange={(event) => setCommand(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void run();
              }
            }}
          />
          <Button
            size="sm"
            variant="secondary"
            loading={starting}
            disabled={!command.trim()}
            onClick={() => void run()}
          >
            <Play size={12} style={{ marginRight: 4 }} />
            {t("terminal.run")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function EraserIcon() {
  return <Trash2 size={12} />;
}
