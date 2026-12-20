import { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  CircleStop,
  Copy,
  FileCode2,
  FilePenLine,
  FilePlus2,
  FolderPlus,
  FolderTree,
  Globe2,
  ListTodo,
  MessageCircleQuestion,
  MoveRight,
  PencilLine,
  Search,
  ShieldAlert,
  Terminal,
  Trash2,
  X,
  ArrowUpRight,
  CheckCircle2,
  Loader2,
} from "lucide-react";
import { api } from "../lib/api";
import { useI18n } from "../lib/i18n";
import type {
  AskAnswer,
  AskQuestion,
  AskRequest,
  Block,
  PermissionDecision,
  PermissionRequest,
  TodoItem,
} from "../lib/types";
import { basename, cn, formatDuration, prettyJson, truncate } from "../lib/utils";
import { Button, IconButton } from "./ui";
import { Markdown } from "./Markdown";
import { DiffView } from "./DiffView";

export { DiffView };

const toolMeta: Record<
  string,
  { icon: typeof FileCode2; label: string; labels: Record<string, string> }
> = {
  read_file: { icon: FileCode2, label: "Read", labels: {} },
  list_dir: { icon: FolderTree, label: "List folder", labels: {} },
  search: { icon: Search, label: "Search", labels: {} },
  write_file: { icon: FilePlus2, label: "Write file", labels: {} },
  edit_file: { icon: FilePenLine, label: "Edit file", labels: {} },
  create_dir: { icon: FolderPlus, label: "Create folder", labels: {} },
  move_path: { icon: MoveRight, label: "Move", labels: {} },
  delete_path: { icon: Trash2, label: "Delete", labels: {} },
  run_command: { icon: Terminal, label: "Run command", labels: {} },
  todo_write: { icon: ListTodo, label: "Update to-do", labels: {} },
  ask_user: { icon: MessageCircleQuestion, label: "Ask", labels: {} },
  browser_open: { icon: Globe2, label: "Open browser", labels: {} },
  web_fetch: { icon: Globe2, label: "Fetch page", labels: {} },
};

function argString(args: unknown, key: string) {
  if (!args || typeof args !== "object") return "";
  const value = (args as Record<string, unknown>)[key];
  return typeof value === "string" ? value : "";
}

function toolPath(args: unknown) {
  return argString(args, "path") || argString(args, "file_path");
}

function toolDetail(name: string, args: unknown) {
  const path = toolPath(args) || argString(args, "source");
  const command = argString(args, "command");
  const query = argString(args, "query") || argString(args, "pattern");
  const url = argString(args, "url");
  if (command) return truncate(command.replace(/\s+/g, " "), 78);
  if (path) return truncate(path, 78);
  if (query) return truncate(query, 78);
  if (url) return truncate(url, 78);
  if (name === "todo_write") return "";
  return "";
}

function ToolIcon({ name }: { name: string }) {
  const meta = toolMeta[name];
  const Icon = meta?.icon ?? FileCode2;
  return <Icon size={14} />;
}

export function ToolCard({
  block,
  running,
}: {
  block: Extract<Block, { type: "tool" }>;
  running?: boolean;
}) {
  const { t } = useI18n();
  const meta = toolMeta[block.name];
  const detail = toolDetail(block.name, block.args);
  const label =
    t(`tools.${block.name}`, {}) === `tools.${block.name}`
      ? meta?.label ?? block.name
      : t(`tools.${block.name}`);
  const status = block.status;
  const isRunning = !!(running || status === "running");
  const result = block.result ?? "";
  const showResult = result.length > 0 || !!block.error;
  const path = toolPath(block.args);
  const isFileChange =
    (block.name === "write_file" || block.name === "edit_file") &&
    (!!block.diff || (block.additions ?? 0) > 0 || (block.deletions ?? 0) > 0);
  const shouldAutoOpen =
    isFileChange &&
    !isRunning &&
    !!(block.diff || block.additions || block.deletions);
  const [open, setOpen] = useState(shouldAutoOpen);
  const [copied, setCopied] = useState(false);
  const touchedRef = useRef(false);
  const autoOpenedRef = useRef(shouldAutoOpen);
  const copyText = block.diff || block.error || result;

  useEffect(() => {
    if (!isFileChange || touchedRef.current || autoOpenedRef.current) return;
    if (!isRunning && (block.diff || block.additions || block.deletions)) {
      autoOpenedRef.current = true;
      setOpen(true);
    }
  }, [block.additions, block.deletions, block.diff, isFileChange, isRunning]);

  const toggle = () => {
    touchedRef.current = true;
    setOpen((value) => !value);
  };

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(copyText);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      setCopied(false);
    }
  };

  const statusNode = isRunning ? (
    <span className="tool-status">
      <span className="shimmer-text">{t("chat.toolRunning")}</span>
    </span>
  ) : status === "cancelled" ? (
    <span className="tool-status error">
      <CircleStop size={12} /> {t("chat.toolCancelled")}
    </span>
  ) : status === "error" ? (
    <span className="tool-status error">
      <CircleAlert size={12} /> {t("chat.toolError")}
    </span>
  ) : null;

  const chevron = (
    <span className="tool-chevron">
      {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
    </span>
  );

  if (isFileChange) {
    const fileLabel =
      block.name === "edit_file"
        ? t("tools.editedFile")
        : t("tools.createdFile");
    const fileName = path ? basename(path) : fileLabel;
    return (
      <div className={cn("tool-card is-file", open && "is-open")}>
        <button
          type="button"
          className="tool-head"
          onClick={toggle}
          aria-expanded={open}
        >
          <span className="tool-icon">
            {isRunning ? (
              <Loader2 size={13} className="spin" />
            ) : (
              <PencilLine size={13} />
            )}
          </span>
          <span className="tool-label">{fileLabel}</span>
          {statusNode}
          {chevron}
        </button>
        {open ? (
          <div className="file-change">
            <div className="file-change-head">
              <span className="file-change-name" title={path || fileName}>
                {fileName}
              </span>
              <span className="file-change-add">
                +{block.additions ?? 0}
              </span>
              <span className="file-change-del">
                -{block.deletions ?? 0}
              </span>
              {copyText ? (
                <button
                  type="button"
                  className="file-change-copy"
                  onClick={() => void copy()}
                  aria-label={t("common.copy")}
                  title={t("common.copy")}
                >
                  {copied ? <Check size={13} /> : <Copy size={13} />}
                </button>
              ) : null}
            </div>
            {block.diff ? (
              <DiffView diff={block.diff} path={path} />
            ) : block.error ? (
              <pre className="file-change-error">{block.error}</pre>
            ) : result ? (
              <pre className="file-change-output">
                {truncate(result, 4000)}
              </pre>
            ) : null}
          </div>
        ) : null}
      </div>
    );
  }

  return (
    <div className={cn("tool-card", open && "is-open")}>
      <button
        type="button"
        className="tool-head"
        onClick={toggle}
        aria-expanded={open}
      >
        <span className="tool-icon">
          {isRunning ? (
            <Loader2 size={13} className="spin" />
          ) : (
            <ToolIcon name={block.name} />
          )}
        </span>
        <span className="tool-label">{label}</span>
        {detail ? <span className="tool-detail">{detail}</span> : null}
        {block.additions || block.deletions ? (
          <span className="tool-counts">
            {block.additions ? <span className="add">+{block.additions}</span> : null}
            {block.deletions ? <span className="del">-{block.deletions}</span> : null}
          </span>
        ) : null}
        {statusNode}
        {chevron}
      </button>
      {open ? (
        <div className="tool-body">
          {block.args && Object.keys(block.args as object).length > 0 ? (
            <div className="args-block">
              <div className="section-label">{t("chat.arguments")}</div>
              <pre>{prettyJson(block.args)}</pre>
            </div>
          ) : null}
          {block.diff ? <DiffView diff={block.diff} path={path} /> : null}
          {showResult ? (
            <>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  margin: "8px 0 5px",
                }}
              >
                <span className="section-label" style={{ padding: 0 }}>
                  {block.error ? t("chat.toolError") : t("chat.output")}
                </span>
                {result ? (
                  <button
                    type="button"
                    className="mini-icon-btn"
                    onClick={() => void copy()}
                    aria-label={t("common.copy")}
                  >
                    {copied ? <Check size={12} /> : <Copy size={12} />}
                  </button>
                ) : null}
              </div>
              <pre style={{ color: block.error ? "var(--danger)" : undefined }}>
                {truncate(block.error ?? result, 24_000)}
              </pre>
            </>
          ) : null}
          {block.durationMs ? (
            <div className="tool-status" style={{ marginTop: 8, justifyContent: "flex-end" }}>
              {formatDuration(block.durationMs)}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

export function PlanCard({
  text,
  chatId,
  onApproved,
  onRevise,
  readOnly,
}: {
  text: string;
  chatId: string;
  onApproved: (todos: TodoItem[]) => void;
  onRevise: () => void;
  readOnly?: boolean;
}) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const approve = async () => {
    setBusy(true);
    setError(null);
    try {
      const todos = await api.approvePlan(chatId, text);
      setDone(true);
      onApproved(todos);
    } catch (err) {
      setError(err instanceof Error ? err.message : t("errors.generic"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="plan-card">
      <div className="plan-card-head">
        <ListTodo size={13} />
        {t("chat.planTitle")}
      </div>
      <Markdown>{text}</Markdown>
      {readOnly || done ? (
        <div className="plan-actions">
          <span className="tool-status ok">
            <Check size={12} /> {t("chat.planApproved")}
          </span>
        </div>
      ) : (
        <div className="plan-actions">
          <Button size="sm" variant="primary" loading={busy} onClick={approve}>
            {t("chat.planApprove")}
          </Button>
          <Button size="sm" variant="ghost" onClick={onRevise}>
            {t("chat.planRevise")}
          </Button>
          {error ? <span className="field-error">{error}</span> : null}
        </div>
      )}
    </div>
  );
}

export function ErrorCard({
  message,
  detail,
}: {
  message: string;
  detail?: string | null;
}) {
  const { t } = useI18n();
  return (
    <div className="error-card">
      <div style={{ display: "flex", alignItems: "flex-start", gap: 7 }}>
        <CircleAlert size={14} style={{ marginTop: 1, flexShrink: 0 }} />
        <div>{message}</div>
      </div>
      {detail ? (
        <details>
          <summary>{t("common.details")}</summary>
          <pre>{detail}</pre>
        </details>
      ) : null}
    </div>
  );
}

export function StoppedNote() {
  const { t } = useI18n();
  return (
    <div className="stopped-note">
      <CircleStop size={12} /> {t("chat.stopped")}
    </div>
  );
}

export function StatusLine({
  status,
  startedAt,
}: {
  status: { kind: string; tool: string | null; detail: string | null };
  startedAt: number;
}) {
  const { t } = useI18n();
  const tool = status.tool ?? "";
  const meta = toolMeta[tool];
  const label = useMemo(() => {
    if (status.kind === "thinking") return t("chat.thinking");
    if (status.kind === "tool" && meta) {
      const detail = status.detail?.trim();
      const label = t(`tools.${tool}`, {}) === `tools.${tool}` ? meta.label : t(`tools.${tool}`);
      return detail ? `${label} ${truncate(detail, 60)}` : label;
    }
    if (status.kind === "waiting") return t("chat.waiting");
    return status.detail || t("chat.working");
  }, [meta, status, t]);

  if (!label) return null;
  const elapsed = Math.max(0, Date.now() - startedAt);
  return (
    <div className="status-line">
      <span className="status-icon">
        {status.kind === "tool" ? (
          <ToolIcon name={tool} />
        ) : (
          <Loader2 size={13} className="spin" />
        )}
      </span>
      <span className="shimmer-text">{label}</span>
      {elapsed > 4000 ? (
        <span style={{ color: "var(--text-faint)", fontSize: 11 }}>
          {formatDuration(elapsed)}
        </span>
      ) : null}
    </div>
  );
}

export function PermissionCard({
  request,
  onReply,
}: {
  request: PermissionRequest;
  onReply: (decision: PermissionDecision, reason?: string) => Promise<void>;
}) {
  const { t } = useI18n();
  const [denyOpen, setDenyOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState<PermissionDecision | null>(null);
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reply = async (decision: PermissionDecision) => {
    setBusy(decision);
    setError(null);
    try {
      await onReply(decision, decision === "deny" ? reason.trim() || undefined : undefined);
      setSent(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : t("errors.generic"));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="permission-card">
      <div className="permission-head">
        <ShieldAlert size={14} />
        {request.catastrophic ? t("permission.title") : t("permission.waiting")}
      </div>
      <div className="permission-body">
        <div className="permission-summary">{request.summary}</div>
        {request.detail ? (
          <div className="permission-detail">{request.detail}</div>
        ) : null}
        {request.command ? (
          <div>
            <div className="section-label" style={{ padding: "0 0 4px" }}>
              {t("permission.command")}
            </div>
            <div className="permission-command">{request.command}</div>
          </div>
        ) : null}
        {request.path ? (
          <div>
            <div className="section-label" style={{ padding: "0 0 4px" }}>
              {t("permission.path")}
            </div>
            <div className="permission-command">{request.path}</div>
          </div>
        ) : null}
        {request.diff ? (
          <div>
            <div className="section-label" style={{ padding: "0 0 4px" }}>
              {t("permission.diff")}
            </div>
            <DiffView diff={request.diff} />
          </div>
        ) : null}
        {request.catastrophic ? (
          <div className="permission-catastrophic">
            {t("permission.catastrophic")}
          </div>
        ) : null}
        {sent ? (
          <div className="tool-status ok">
            <Check size={13} /> {t("chat.working")}
          </div>
        ) : (
          <>
            {denyOpen ? (
              <div className="deny-box">
                <input
                  className="input"
                  autoFocus
                  placeholder={t("permission.denyReasonPlaceholder")}
                  value={reason}
                  onChange={(event) => setReason(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      void reply("deny");
                    }
                  }}
                />
                <Button
                  size="sm"
                  variant="danger"
                  loading={busy === "deny"}
                  onClick={() => void reply("deny")}
                >
                  {t("permission.denyAndSend")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setDenyOpen(false)}
                >
                  {t("common.cancel")}
                </Button>
              </div>
            ) : (
              <div className="permission-actions">
                <Button
                  size="sm"
                  variant="primary"
                  loading={busy === "allowOnce"}
                  onClick={() => void reply("allowOnce")}
                >
                  {t("permission.allowOnce")}
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  loading={busy === "allowChat"}
                  onClick={() => void reply("allowChat")}
                >
                  {t("permission.allowChat")}
                </Button>
                <span className="grow" />
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setDenyOpen(true)}
                >
                  {t("permission.deny")}
                </Button>
              </div>
            )}
            {error ? <div className="field-error">{error}</div> : null}
          </>
        )}
      </div>
    </div>
  );
}

function QuestionInput({
  question,
  value,
  other,
  onChange,
}: {
  question: AskQuestion;
  value: string[];
  other: string;
  onChange: (values: string[], other: string) => void;
}) {
  const { t } = useI18n();
  const toggle = (label: string) => {
    if (question.multiple) {
      const next = value.includes(label)
        ? value.filter((item) => item !== label)
        : [...value, label];
      onChange(next, other);
    } else {
      onChange([label], other);
    }
  };
  return (
    <div className="ask-question">
      <div className="ask-question-head">
        {question.header}
        <span style={{ marginLeft: 6, opacity: 0.6 }}>
          · {question.multiple ? t("ask.selectMultiple") : t("ask.selectOne")}
        </span>
      </div>
      <div className="ask-question-text">{question.question}</div>
      <div className="ask-options">
        {question.options.map((option) => {
          const selected = value.includes(option.label);
          return (
            <button
              key={option.label}
              type="button"
              className={cn("ask-option", selected && "is-selected")}
              onClick={() => toggle(option.label)}
            >
              <span className={cn("ask-option-mark", !question.multiple && "round")}>
                {selected ? <Check size={10} strokeWidth={3} /> : null}
              </span>
              <span>
                {option.label}
                {option.description ? (
                  <span className="ask-option-desc">{option.description}</span>
                ) : null}
              </span>
            </button>
          );
        })}
      </div>
      <input
        className="input ask-other"
        placeholder={`${t("ask.other")} · ${t("common.optional")}`}
        value={other}
        onChange={(event) => onChange(value, event.target.value)}
      />
    </div>
  );
}

export function AskCard({
  request,
  onReply,
}: {
  request: AskRequest;
  onReply: (answers: AskAnswer[]) => Promise<void>;
}) {
  const { t } = useI18n();
  const [answers, setAnswers] = useState<Record<string, { values: string[]; other: string }>>(
    {},
  );
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    const result: AskAnswer[] = request.questions.map((question) => {
      const answer = answers[question.id] ?? { values: [], other: "" };
      return {
        questionId: question.id,
        values: answer.values,
        other: answer.other.trim() || null,
      };
    });
    if (
      result.some(
        (answer) =>
          answer.values.length === 0 && (!answer.other || !answer.other.trim()),
      )
    ) {
      setError(t("ask.required"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onReply(result);
      setSent(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : t("errors.generic"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="ask-card">
      <div className="ask-head">
        <MessageCircleQuestion size={14} />
        {sent ? t("ask.answered") : t("ask.title")}
      </div>
      <div className="ask-body">
        {request.questions.map((question) => (
          <QuestionInput
            key={question.id}
            question={question}
            value={answers[question.id]?.values ?? []}
            other={answers[question.id]?.other ?? ""}
            onChange={(values, other) =>
              setAnswers((current) => ({
                ...current,
                [question.id]: { values, other },
              }))
            }
          />
        ))}
        {sent ? (
          <div className="tool-status ok">
            <Check size={13} /> {t("chat.working")}
          </div>
        ) : (
          <div className="ask-footer">
            {error ? <span className="field-error">{error}</span> : null}
            <Button
              size="sm"
              variant="primary"
              loading={busy}
              onClick={() => void submit()}
            >
              {request.questions.length > 1 ? t("ask.submitAll") : t("ask.submit")}
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

export function AttachmentBlock({
  name,
  path,
  kind,
  size,
}: {
  name: string;
  path: string;
  kind: string;
  size: number;
}) {
  return (
    <div className="attachment-chip" title={path}>
      {kind === "image" ? <FileCode2 size={12} /> : <FileCode2 size={12} />}
      <span>{name}</span>
      <span style={{ color: "var(--text-faint)", fontSize: 10.5 }}>
        {size > 0 ? `${Math.max(1, Math.round(size / 1024))} KB` : ""}
      </span>
    </div>
  );
}

export function CompactionNote({
  summary,
  messagesRemoved,
}: {
  summary: string;
  messagesRemoved: number;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  return (
    <div className={cn("tool-card", open && "is-open")}>
      <button
        type="button"
        className="tool-head"
        onClick={() => setOpen((value) => !value)}
        aria-expanded={open}
      >
        <span className="tool-icon">
          <ListTodo size={14} />
        </span>
        <span className="tool-label">{t("chat.compacted")}</span>
        <span className="tool-detail">
          {t("chat.compactedDetail", { count: messagesRemoved })}
        </span>
        <span className="tool-chevron">
          {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        </span>
      </button>
      {open ? (
        <div className="tool-body">
          <Markdown>{summary}</Markdown>
        </div>
      ) : null}
    </div>
  );
}

export function BrowserOpenNote({ url }: { url: string }) {
  return (
    <div className="tool-card">
      <div className="tool-head" style={{ cursor: "default" }}>
        <span className="tool-icon">
          <Globe2 size={14} />
        </span>
        <span className="tool-label">Browser</span>
        <span className="tool-detail">{url}</span>
        <button
          type="button"
          className="mini-icon-btn"
          onClick={() => void api.openPath(url)}
          aria-label="Open"
        >
          <ArrowUpRight size={12} />
        </button>
      </div>
    </div>
  );
}

export function TodoMiniList({ items }: { items: TodoItem[] }) {
  return (
    <div className="todo-list">
      {items.map((item) => (
        <div key={item.id} className={cn("todo-item", item.status)}>
          <span className={cn("todo-check", item.status === "done" && "done", item.status === "in_progress" && "progress")}>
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
  );
}

export function DismissButton({ onClick }: { onClick: () => void }) {
  return (
    <IconButton label="Dismiss" onClick={onClick}>
      <X size={13} />
    </IconButton>
  );
}

export function SuccessNote({ children }: { children: React.ReactNode }) {
  return (
    <div className="tool-status ok">
      <CheckCircle2 size={13} /> {children}
    </div>
  );
}
