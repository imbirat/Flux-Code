import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  Check,
  ChevronDown,
  Copy,
  Download,
  FileText,
  FolderOpen,
  History,
  PanelRight,
  ShieldAlert,
  Sparkles,
} from "lucide-react";
import { api, toCommandError } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { useToast } from "../lib/toast";
import type {
  AskAnswer,
  Block,
  ChangeEntry,
  ChatDetail,
  ChatTurnSession,
  PermissionDecision,
  PermissionMode,
  StoredMessage,
  TodoItem,
} from "../lib/types";
import { basename, cn, formatTime } from "../lib/utils";
import {
  AskCard,
  AttachmentBlock,
  CompactionNote,
  ErrorCard,
  PermissionCard,
  PlanCard,
  StoppedNote,
  StatusLine,
  ToolCard,
} from "./Blocks";
import { Markdown } from "./Markdown";
import {
  Button,
  ConfirmDialog,
  IconButton,
  Modal,
  Popover,
  SectionLabel,
  Textarea,
} from "./ui";

const SUGGESTIONS = [
  { title: "chat.suggestionWrite", sub: "chat.suggestionWriteSub" },
  { title: "chat.suggestionFix", sub: "chat.suggestionFixSub" },
  { title: "chat.suggestionExplain", sub: "chat.suggestionExplainSub" },
  { title: "chat.suggestionRun", sub: "chat.suggestionRunSub" },
];

function messageText(blocks: Block[]): string {
  return blocks
    .filter(
      (block): block is Extract<Block, { type: "text" }> =>
        block.type === "text",
    )
    .map((block) => block.text)
    .join("\n\n");
}

function BlockView({
  block,
  interactive,
  planActive,
  chatId,
  onPlanApproved,
  onRevise,
}: {
  block: Block;
  interactive: boolean;
  planActive?: boolean;
  chatId: string;
  onPlanApproved?: (todos: TodoItem[]) => void;
  onRevise?: () => void;
}) {
  switch (block.type) {
    case "text":
      return <Markdown>{block.text}</Markdown>;
    case "plan":
      return interactive || planActive ? (
        <PlanCard
          text={block.text}
          chatId={chatId}
          onApproved={onPlanApproved ?? (() => undefined)}
          onRevise={onRevise ?? (() => undefined)}
        />
      ) : (
        <PlanCard
          text={block.text}
          chatId={chatId}
          readOnly
          onApproved={() => undefined}
          onRevise={() => undefined}
        />
      );
    case "tool":
      return <ToolCard block={block} running={block.status === "running"} />;
    case "error":
      return <ErrorCard message={block.message} detail={block.detail} />;
    case "stopped":
      return <StoppedNote />;
    case "summary":
      return (
        <CompactionNote
          summary={block.text}
          messagesRemoved={0}
        />
      );
    case "attachment":
      return (
        <AttachmentBlock
          name={block.name}
          path={block.path}
          kind={block.kind}
          size={block.size}
        />
      );
    default:
      return null;
  }
}

function messageSummaryText(message: StoredMessage): string {
  const blocks = (message.blocks ?? []) as Block[];
  return messageText(blocks);
}

function normalizeFolder(path: string) {
  return path.replace(/[\\/]+$/, "").toLowerCase();
}

export function ChatView({
  chat,
  session,
  changes,
  permissionMode,
  folder,
  defaultFolder,
  recentFolders,
  onPickFolder,
  onBrowseFolder,
  onPermissionReply,
  onAskReply,
  onRestoreTurn,
  onTogglePanel,
  panelOpen,
  onExport,
  onSuggestion,
  hasModels,
  onOpenSettings,
  onPlanApproved,
  onRevisePlan,
  onEnsureChat,
  fluxRequest,
}: {
  chat: ChatDetail;
  session: ChatTurnSession | undefined;
  changes: ChangeEntry[];
  permissionMode: PermissionMode;
  folder: string;
  defaultFolder: string;
  recentFolders: string[];
  onPickFolder: (path: string | null) => void;
  onBrowseFolder: () => void;
  onPermissionReply: (
    decision: PermissionDecision,
    reason?: string,
  ) => Promise<void>;
  onAskReply: (answers: AskAnswer[]) => Promise<void>;
  onRestoreTurn: (turnId: string) => Promise<void>;
  onTogglePanel: () => void;
  panelOpen: boolean;
  onExport: () => void;
  onSuggestion: (text: string) => void;
  hasModels: boolean;
  onOpenSettings: () => void;
  onPlanApproved: (todos: TodoItem[]) => void;
  onRevisePlan: () => void;
  onEnsureChat: () => Promise<string>;
  fluxRequest: number;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [atBottom, setAtBottom] = useState(true);
  const [restoringTurn, setRestoringTurn] = useState<string | null>(null);
  const [folderOpen, setFolderOpen] = useState(false);
  const [fluxOpen, setFluxOpen] = useState(false);
  const [fluxValue, setFluxValue] = useState("");
  const [fluxBusy, setFluxBusy] = useState(false);
  const [fluxChatId, setFluxChatId] = useState<string | null>(null);
  const lastFluxRequest = useRef(0);

  const sending = !!session?.sending;
  const draft = session?.draft;

  const turnsWithChanges = useMemo(() => {
    const set = new Set<string>();
    for (const change of changes) set.add(change.turnId);
    return set;
  }, [changes]);

  const onScroll = useCallback(() => {
    const element = scrollRef.current;
    if (!element) return;
    const distance =
      element.scrollHeight - element.scrollTop - element.clientHeight;
    setAtBottom(distance < 90);
  }, []);

  const jumpToLatest = useCallback(() => {
    const element = scrollRef.current;
    if (!element) return;
    element.scrollTo({ top: element.scrollHeight, behavior: "smooth" });
  }, []);

  useEffect(() => {
    if (!atBottom) return;
    const element = scrollRef.current;
    if (!element) return;
    element.scrollTop = element.scrollHeight;
  });

  const scrollToBottomOnTurnStart = useCallback(() => {
    const element = scrollRef.current;
    if (!element) return;
    element.scrollTop = element.scrollHeight;
    setAtBottom(true);
  }, []);

  const draftBlocks: Block[] = useMemo(
    () => (draft?.blocks ?? []) as Block[],
    [draft?.blocks],
  );

  const latestPlanMessageId = useMemo(() => {
    for (let index = chat.messages.length - 1; index >= 0; index -= 1) {
      const message = chat.messages[index];
      const blocks = (message.blocks ?? []) as Block[];
      if (blocks.some((block) => block.type === "plan")) return message.id;
    }
    return null;
  }, [chat.messages]);

  const copyMessage = async (message: StoredMessage) => {
    try {
      await navigator.clipboard.writeText(messageSummaryText(message));
      notify(t("toasts.copied"), "success");
    } catch {
      notify(t("errors.copyFailed"), "error");
    }
  };

  const openFlux = async () => {
    try {
      const id = chat.id || (await onEnsureChat());
      const info = await api.readFluxMd(id);
      setFluxChatId(id);
      setFluxValue(info.content);
      setFluxOpen(true);
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  };

  useEffect(() => {
    if (!fluxRequest || fluxRequest === lastFluxRequest.current) return;
    lastFluxRequest.current = fluxRequest;
    if (!fluxOpen) void openFlux();
    // openFlux is intentionally captured for this signal only.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fluxRequest]);

  const saveFlux = async () => {
    const id = fluxChatId ?? chat.id;
    if (!id) return;
    setFluxBusy(true);
    try {
      await api.writeFluxMd(id, fluxValue);
      setFluxOpen(false);
      notify(t("toasts.fluxSaved"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setFluxBusy(false);
    }
  };

  const folderLabel = chat.folder
    ? basename(chat.folder)
    : t("chat.defaultFolder");
  const folderKey = normalizeFolder(folder);
  const isDefaultFolder =
    folderKey === normalizeFolder(defaultFolder) ||
    folderKey === normalizeFolder(t("chat.defaultFolder"));

  return (
    <>
      <header className="chat-header">
        <Popover
          open={folderOpen}
          onClose={() => setFolderOpen(false)}
          side="bottom"
          align="start"
          width={320}
          className="folder-popover"
          trigger={
            <button
              type="button"
              className={cn("chat-title-btn", folderOpen && "is-active")}
              onClick={() => setFolderOpen((open) => !open)}
              title={t("chat.folderMenu")}
              aria-expanded={folderOpen}
            >
              <span className="chat-title">{chat.title}</span>
              <ChevronDown size={13} className="chat-title-chevron" />
            </button>
          }
        >
          <div className="folder-menu">
            <button
              type="button"
              className="folder-item"
              onClick={() => {
                setFolderOpen(false);
                onBrowseFolder();
              }}
            >
              <span className="folder-item-row">
                <FolderOpen size={14} />
                <strong>{t("chat.openFolder")}</strong>
              </span>
              <span className="folder-item-path is-indented">
                {t("chat.folderPickerTitle")}
              </span>
            </button>
            <div className="menu-separator" />
            <button
              type="button"
              className={cn("folder-item", isDefaultFolder && "is-selected")}
              onClick={() => {
                setFolderOpen(false);
                onPickFolder(null);
              }}
            >
              <span className="folder-item-row">
                <strong>{t("chat.defaultProject")}</strong>
                {isDefaultFolder ? (
                  <Check size={13} className="folder-item-check" />
                ) : null}
              </span>
              <span className="folder-item-path is-indented">
                {t("chat.defaultFolder")}
              </span>
            </button>
            {recentFolders.length > 0 ? (
              <>
                <div className="menu-separator" />
                <SectionLabel>{t("chat.recentFolders")}</SectionLabel>
                {recentFolders.slice(0, 5).map((recent) => {
                  const active =
                    !isDefaultFolder &&
                    normalizeFolder(recent) === folderKey;
                  return (
                    <button
                      key={recent}
                      type="button"
                      className={cn(
                        "folder-item",
                        active && "is-selected",
                      )}
                      onClick={() => {
                        setFolderOpen(false);
                        onPickFolder(recent);
                      }}
                    >
                      <span className="folder-item-row">
                        <strong title={recent}>{basename(recent)}</strong>
                        {active ? (
                          <Check size={13} className="folder-item-check" />
                        ) : null}
                      </span>
                      <span className="folder-item-path" title={recent}>
                        {recent}
                      </span>
                    </button>
                  );
                })}
              </>
            ) : null}
          </div>
        </Popover>
        <span className="header-spacer" />
        <div className="header-actions">
          {chat.fluxMdLoaded ? (
            <span
              className="header-badge"
              title={t("chat.loadedFluxMdHint")}
            >
              <FileText size={11} /> FLUX.md
            </span>
          ) : null}
          {permissionMode === "full" ? (
            <span className="header-badge full">
              <ShieldAlert size={11} /> {t("chat.fullBadge")}
            </span>
          ) : null}
          <IconButton
            label={t("chat.openFluxMd")}
            onClick={() => void openFlux()}
          >
            <FileText size={15} />
          </IconButton>
          <IconButton label={t("chat.export")} onClick={onExport}>
            <Download size={15} />
          </IconButton>
          <IconButton
            label={panelOpen ? t("panels.close") : t("panels.open")}
            onClick={onTogglePanel}
            active={panelOpen}
          >
            <PanelRight size={15} />
          </IconButton>
        </div>
      </header>

      <div className="chat-main">
        <div className="chat-scroll" ref={scrollRef} onScroll={onScroll}>
          {chat.messages.length === 0 && draftBlocks.length === 0 && !sending ? (
            <div className="chat-column">
              <div className="empty-chat">
                <div className="empty-kicker">
                  <span className="dot dot-green" />
                  {t("chat.emptyKicker", { folder: folderLabel })}
                </div>
                <h1 className="empty-title">{t("chat.emptyTitle")}</h1>
                <p className="empty-subtitle">{t("chat.emptySubtitle")}</p>
                <div className="suggestion-grid">
                  {SUGGESTIONS.map((suggestion) => (
                    <button
                      key={suggestion.title}
                      type="button"
                      className="suggestion"
                      onClick={() => onSuggestion(t(suggestion.title))}
                    >
                      <strong>{t(suggestion.title)}</strong>
                      <span>{t(suggestion.sub)}</span>
                    </button>
                  ))}
                </div>
                {!hasModels ? (
                  <div className="setup-hint">
                    <Sparkles size={14} style={{ flexShrink: 0 }} />
                    <span>{t("chat.setupHint")}</span>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={onOpenSettings}
                    >
                      {t("chat.connectProvider")}
                    </button>
                  </div>
                ) : null}
              </div>
            </div>
          ) : (
            <div className="chat-column">
              <div className="messages">
                {chat.messages.map((message) =>
                  message.role === "user" ? (
                    <div className="msg msg-user" key={message.id}>
                      <UserMessage message={message} />
                    </div>
                  ) : (
                    <AssistantMessage
                      key={message.id}
                      message={message}
                      chatId={chat.id}
                      turnsWithChanges={turnsWithChanges}
                      planActive={
                        chat.planMode && message.id === latestPlanMessageId
                      }
                      onPlanApproved={onPlanApproved}
                      onRevisePlan={onRevisePlan}
                      onCopy={() => void copyMessage(message)}
                      onRestore={() => setRestoringTurn(message.turnId)}
                    />
                  ),
                )}

                {session?.pending ? (
                  <div className="msg msg-user">
                    <UserMessage
                      message={{
                        id: "pending",
                        role: "user",
                        blocks: session.pending.blocks,
                        createdAt: session.pending.createdAt,
                        turnId: session.pending.turnId,
                        meta: {},
                      }}
                    />
                  </div>
                ) : null}

                {sending || draftBlocks.length > 0 || draft?.permission || draft?.ask ? (
                  <div className="msg msg-assistant">
                    <div className="assistant-blocks">
                      {draftBlocks.map((block, index) => (
                        <BlockView
                          key={`${block.type}-${index}`}
                          block={block}
                          interactive
                          chatId={chat.id}
                          onPlanApproved={(todos) => {
                            scrollToBottomOnTurnStart();
                            onPlanApproved(todos);
                          }}
                          onRevise={onRevisePlan}
                        />
                      ))}
                      {draft?.status ? (
                        <StatusLine
                          status={draft.status}
                          startedAt={draft.startedAt}
                        />
                      ) : null}
                      {draft?.permission ? (
                        <PermissionCard
                          request={draft.permission}
                          onReply={onPermissionReply}
                        />
                      ) : null}
                      {draft?.ask ? (
                        <AskCard
                          request={draft.ask}
                          onReply={onAskReply}
                        />
                      ) : null}
                    </div>
                  </div>
                ) : null}
              </div>
            </div>
          )}
        </div>
        {!atBottom ? (
          <button
            type="button"
            className="jump-latest"
            onClick={jumpToLatest}
          >
            <ArrowDown size={12} />
            {t("chat.jumpLatest")}
          </button>
        ) : null}
      </div>

      <ConfirmDialog
        open={!!restoringTurn}
        title={t("chat.restoreTitle")}
        body={t("chat.restoreBody")}
        confirmLabel={t("chat.restoreTurn")}
        cancelLabel={t("common.cancel")}
        onClose={() => setRestoringTurn(null)}
        onConfirm={() => {
          const turnId = restoringTurn;
          setRestoringTurn(null);
          if (turnId) void onRestoreTurn(turnId);
        }}
      />

      <Modal
        open={fluxOpen}
        onClose={() => setFluxOpen(false)}
        width={560}
        labelledBy="flux-md-title"
      >
        <div className="modal-head">
          <h2 className="modal-title" id="flux-md-title">
            {t("chat.fluxMdTitle")}
          </h2>
          <IconButton label={t("common.close")} onClick={() => setFluxOpen(false)}>
            <FileText size={15} />
          </IconButton>
        </div>
        <p className="modal-body-text">{t("chat.fluxMdBody")}</p>
        <Textarea
          value={fluxValue}
          onChange={(event) => setFluxValue(event.target.value)}
          placeholder={t("chat.fluxMdPlaceholder")}
          rows={10}
          spellCheck={false}
        />
        <div className="modal-actions">
          <Button variant="ghost" onClick={() => setFluxOpen(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="primary"
            loading={fluxBusy}
            onClick={() => void saveFlux()}
          >
            {t("common.save")}
          </Button>
        </div>
      </Modal>
    </>
  );
}

function UserMessage({ message }: { message: StoredMessage }) {
  const blocks = (message.blocks ?? []) as Block[];
  const attachments = blocks.filter(
    (block): block is Extract<Block, { type: "attachment" }> =>
      block.type === "attachment",
  );
  const texts = blocks.filter(
    (block): block is Extract<Block, { type: "text" }> => block.type === "text",
  );
  return (
    <>
      {attachments.length > 0 ? (
        <div className="attachment-row">
          {attachments.map((attachment, index) => (
            <AttachmentBlock
              key={attachment.path || index}
              name={attachment.name}
              path={attachment.path}
              kind={attachment.kind}
              size={attachment.size}
            />
          ))}
        </div>
      ) : null}
      {texts.map((text, index) => (
        <div className="msg-user-inner" key={index}>
          {text.text}
        </div>
      ))}
    </>
  );
}

function AssistantMessage({
  message,
  chatId,
  turnsWithChanges,
  planActive,
  onPlanApproved,
  onRevisePlan,
  onCopy,
  onRestore,
}: {
  message: StoredMessage;
  chatId: string;
  turnsWithChanges: Set<string>;
  planActive: boolean;
  onPlanApproved: (todos: TodoItem[]) => void;
  onRevisePlan: () => void;
  onCopy: () => void;
  onRestore: () => void;
}) {
  const { t } = useI18n();
  const blocks = (message.blocks ?? []) as Block[];
  const text = messageSummaryText(message);
  return (
    <>
      <div className="msg-meta-row">
        <span>{formatTime(message.createdAt)}</span>
        {text.trim() ? (
          <button type="button" onClick={onCopy} aria-label={t("chat.copyMessage")}>
            <Copy size={11} /> {t("common.copy")}
          </button>
        ) : null}
        {message.turnId && turnsWithChanges.has(message.turnId) ? (
          <button type="button" onClick={onRestore} aria-label={t("chat.restoreTurn")}>
            <History size={11} /> {t("chat.restoreTurn")}
          </button>
        ) : null}
      </div>
      <div className="assistant-blocks">
        {blocks.map((block, index) => (
          <BlockView
            key={`${block.type}-${index}`}
            block={block}
            interactive={false}
            planActive={planActive}
            chatId={chatId}
            onPlanApproved={(todos) => {
              onPlanApproved(todos);
            }}
            onRevise={onRevisePlan}
          />
        ))}
      </div>
    </>
  );
}
