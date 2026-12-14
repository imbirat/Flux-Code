import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
} from "react";
import {
  Archive,
  ArrowUp,
  Check,
  Cpu,
  Download,
  Eraser,
  FileText,
  FolderOpen,
  Gauge,
  Image as ImageIcon,
  ListTodo,
  Paperclip,
  Plus,
  Search,
  Settings,
  Shield,
  ShieldAlert,
  Square,
  X,
} from "lucide-react";
import { api, pickFiles, pickFolder } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { useToast } from "../lib/toast";
import type {
  AttachmentMeta,
  FileItem,
  InlineImage,
  ModelChoice,
  ModelInfo,
  PermissionMode,
  Usage,
} from "../lib/types";
import {
  basename,
  cn,
  formatTokens,
  fuzzyMatch,
  relativePath,
} from "../lib/utils";
import { MenuItem, Popover, SectionLabel } from "./ui";

export type ComposerHandle = {
  focus: () => void;
  insert: (text: string) => void;
  openModels: () => void;
};

type CommandName =
  | "new"
  | "model"
  | "clear"
  | "compact"
  | "plan"
  | "init"
  | "settings"
  | "attach"
  | "export";

const COMMANDS: { name: CommandName; icon: typeof Plus }[] = [
  { name: "new", icon: Plus },
  { name: "model", icon: Cpu },
  { name: "clear", icon: Eraser },
  { name: "compact", icon: Archive },
  { name: "plan", icon: ListTodo },
  { name: "init", icon: FileText },
  { name: "settings", icon: Settings },
  { name: "attach", icon: Paperclip },
  { name: "export", icon: Download },
];

const IMAGE_EXTENSIONS = new Set([
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "bmp",
  "svg",
]);

function attachmentFromPath(path: string): AttachmentMeta {
  const name = basename(path);
  const extension = name.includes(".") ? name.split(".").pop()!.toLowerCase() : "";
  return {
    path,
    name,
    kind: IMAGE_EXTENSIONS.has(extension) ? "image" : "text",
    size: 0,
  };
}

function readImage(file: File): Promise<InlineImage | null> {
  return new Promise((resolve) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const comma = result.indexOf(",");
      if (comma === -1) {
        resolve(null);
        return;
      }
      const header = result.slice(0, comma);
      const mime =
        file.type ||
        header.replace(/^data:/, "").replace(/;base64$/, "") ||
        "image/png";
      resolve({
        name: file.name || "pasted-image.png",
        mime,
        data: result.slice(comma + 1),
      });
    };
    reader.onerror = () => resolve(null);
    reader.readAsDataURL(file);
  });
}

function mentionAt(value: string, caret: number) {
  const before = value.slice(0, caret);
  const match = /(?:^|\s)@([^\s@]*)$/.exec(before);
  if (!match) return null;
  return {
    start: before.length - match[1].length - 1,
    query: match[1],
    end: caret,
  };
}

function slashAt(value: string) {
  if (!value.startsWith("/") || /\s/.test(value)) return null;
  return value.slice(1);
}

export const Composer = forwardRef<
  ComposerHandle,
  {
    chatId: string;
    resetToken: number;
    folder: string;
    folderLabel: string;
    recentFolders: string[];
    defaultFolder: string;
    defaultFolderLabel: string;
    models: ModelInfo[];
    choice: ModelChoice | null;
    usage: Usage | null;
    planMode: boolean;
    permissionMode: PermissionMode;
    sending: boolean;
    onSend: (
      text: string,
      attachments: AttachmentMeta[],
      images: InlineImage[],
    ) => Promise<void>;
    onStop: () => void;
    onSelectModel: (model: ModelInfo) => void;
    onSetEffort: (effort: string) => void;
    onTogglePlan: () => void;
    onSetPermission: (mode: PermissionMode) => void;
    onPickFolder: (path: string | null) => void;
    onOpenSettings: () => void;
    onCommand: (name: CommandName) => void;
  }
>(function Composer(
  {
    chatId,
    resetToken,
    folder,
    folderLabel,
    recentFolders,
    defaultFolder,
    defaultFolderLabel,
    models,
    choice,
    usage,
    planMode,
    permissionMode,
    sending,
    onSend,
    onStop,
    onSelectModel,
    onSetEffort,
    onTogglePlan,
    onSetPermission,
    onPickFolder,
    onOpenSettings,
    onCommand,
  },
  ref,
) {
  const { t } = useI18n();
  const { notify } = useToast();
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [value, setValue] = useState("");
  const [caret, setCaret] = useState(0);
  const [attachments, setAttachments] = useState<AttachmentMeta[]>([]);
  const [images, setImages] = useState<InlineImage[]>([]);
  const [modelOpen, setModelOpen] = useState(false);
  const [modelSearch, setModelSearch] = useState("");
  const [effortOpen, setEffortOpen] = useState(false);
  const [permissionOpen, setPermissionOpen] = useState(false);
  const [folderOpen, setFolderOpen] = useState(false);
  const [fileResults, setFileResults] = useState<FileItem[]>([]);
  const [fileLoading, setFileLoading] = useState(false);
  const [fileIndex, setFileIndex] = useState(0);
  const [slashIndex, setSlashIndex] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);

  const selected = useMemo(() => {
    if (!choice) return null;
    return (
      models.find(
        (model) =>
          model.providerId === choice.providerId && model.id === choice.modelId,
      ) ?? null
    );
  }, [choice, models]);

  const currentEffort =
    choice?.effort ||
    (selected?.effortLevels.includes("medium")
      ? "medium"
      : selected?.effortLevels[0]) ||
    "medium";

  const mention = useMemo(() => mentionAt(value, caret), [value, caret]);
  const slashQuery = useMemo(() => slashAt(value), [value]);
  const slashOpen = slashQuery !== null && !dismissed;

  const commands = useMemo(() => {
    const query = (slashQuery ?? "").trim().toLowerCase();
    return COMMANDS.filter((command) => {
      if (!query) return true;
      const label = t(`commands.${command.name}`);
      return (
        command.name.includes(query) || fuzzyMatch(label, query)
      );
    });
  }, [slashQuery, t]);

  useEffect(() => {
    setSlashIndex(0);
  }, [slashQuery]);

  useEffect(() => {
    if (mention === null) {
      setFileResults([]);
      setFileLoading(false);
      return;
    }
    let alive = true;
    setFileLoading(true);
    const timer = window.setTimeout(() => {
      api
        .searchFiles(chatId, mention.query)
        .then((items) => {
          if (!alive) return;
          setFileResults(items.slice(0, 24));
          setFileIndex(0);
        })
        .catch(() => {
          if (alive) setFileResults([]);
        })
        .finally(() => {
          if (alive) setFileLoading(false);
        });
    }, 110);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [chatId, mention?.query]);

  useEffect(() => {
    setValue("");
    setAttachments([]);
    setImages([]);
    setDismissed(false);
    setModelOpen(false);
    setEffortOpen(false);
    setPermissionOpen(false);
    setFolderOpen(false);
  }, [resetToken]);

  useEffect(() => {
    const element = textareaRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, 240)}px`;
  }, [value]);

  useImperativeHandle(ref, () => ({
    focus: () => textareaRef.current?.focus(),
    insert: (text: string) => {
      setValue((current) => (current ? `${current}${text}` : text));
      requestAnimationFrame(() => {
        const element = textareaRef.current;
        if (!element) return;
        element.focus();
        const length = element.value.length;
        element.setSelectionRange(length, length);
        setCaret(length);
      });
    },
    openModels: () => {
      setModelOpen(true);
      setModelSearch("");
    },
  }));

  const insertMention = (file: FileItem) => {
    if (!mention) return;
    const token = `@${file.name} `;
    const next =
      value.slice(0, mention.start) + token + value.slice(mention.end);
    const position = mention.start + token.length;
    setValue(next);
    setCaret(position);
    setDismissed(true);
    setAttachments((current) =>
      current.some((item) => item.path === file.path)
        ? current
        : [...current, attachmentFromPath(file.path)],
    );
    requestAnimationFrame(() => {
      const element = textareaRef.current;
      if (!element) return;
      element.focus();
      element.setSelectionRange(position, position);
    });
  };

  const runCommand = (name: CommandName) => {
    setValue("");
    setCaret(0);
    setDismissed(true);
    if (name === "model") {
      setModelOpen(true);
      setModelSearch("");
      return;
    }
    if (name === "attach") {
      void addAttachments();
      return;
    }
    onCommand(name);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Tab" && event.shiftKey) {
      event.preventDefault();
      onTogglePlan();
      return;
    }
    if (slashOpen && commands.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSlashIndex((index) => (index + 1) % commands.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSlashIndex(
          (index) => (index - 1 + commands.length) % commands.length,
        );
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        runCommand(commands[slashIndex]?.name ?? "new");
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setDismissed(true);
        return;
      }
    }
    if (mention && fileResults.length > 0 && !dismissed) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setFileIndex((index) => (index + 1) % fileResults.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setFileIndex(
          (index) => (index - 1 + fileResults.length) % fileResults.length,
        );
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        insertMention(fileResults[fileIndex] ?? fileResults[0]);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setDismissed(true);
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void submit();
    }
  };

  const addImagesFromFiles = async (files: File[]) => {
    const next: InlineImage[] = [];
    for (const file of files) {
      if (!file.type.startsWith("image/")) {
        notify(t("errors.imageOnly"), "error");
        continue;
      }
      if (file.size > 8 * 1024 * 1024) {
        notify(t("errors.imageTooLarge"), "error");
        continue;
      }
      const image = await readImage(file);
      if (image) next.push(image);
    }
    if (next.length) {
      setImages((current) => [...current, ...next]);
      notify(t("toasts.imageAdded"), "success");
    }
  };

  const handleDrop = async (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    const files = Array.from(event.dataTransfer.files);
    if (files.length) await addImagesFromFiles(files);
  };

  const handlePaste = async (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = Array.from(event.clipboardData.files);
    if (files.length) {
      event.preventDefault();
      await addImagesFromFiles(files);
    }
  };

  const addAttachments = async () => {
    try {
      const paths = await pickFiles(t("chat.attachFiles"));
      if (!paths.length) return;
      const next = paths.map(attachmentFromPath);
      setAttachments((current) => {
        const known = new Set(current.map((item) => item.path));
        return [...current, ...next.filter((item) => !known.has(item.path))];
      });
      notify(t("toasts.attachmentAdded"), "success");
    } catch (error) {
      notify(error instanceof Error ? error.message : t("errors.generic"), "error");
    }
  };

  const submit = async () => {
    if (sending || busy) return;
    if (!selected) {
      notify(t("errors.noModel"), "error");
      return;
    }
    if (images.length > 0 && !selected.supportsVision) {
      notify(t("chat.visionUnsupported"), "error");
      return;
    }
    if (!value.trim() && attachments.length === 0 && images.length === 0) return;
    setBusy(true);
    try {
      await onSend(
        value.trim(),
        attachments,
        images,
      );
      setValue("");
      setCaret(0);
      setAttachments([]);
      setImages([]);
      setDismissed(false);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("errors.generic"), "error");
    } finally {
      setBusy(false);
    }
  };

  const used = usage?.inputTokens ?? 0;
  const contextWindow = usage?.contextWindow ?? null;
  const percent =
    contextWindow && contextWindow > 0
      ? Math.min(100, Math.round((used / contextWindow) * 100))
      : null;
  const radius = 5;
  const circumference = 2 * Math.PI * radius;
  const filteredModels = useMemo(() => {
    const query = modelSearch.trim().toLowerCase();
    const list = query
      ? models.filter(
          (model) =>
            model.name.toLowerCase().includes(query) ||
            model.id.toLowerCase().includes(query),
        )
      : models;
    const groups = new Map<string, ModelInfo[]>();
    for (const model of list) {
      const group = groups.get(model.providerName) ?? [];
      group.push(model);
      groups.set(model.providerName, group);
    }
    return [...groups.entries()];
  }, [modelSearch, models]);

  const effortLabel = (level: string) => {
    const key = `chat.${level}`;
    const label = t(key);
    return label === key ? level : label;
  };

  const isDefaultFolder = folder === defaultFolder;

  const pickAndSet = async () => {
    const picked = await pickFolder(t("chat.folderPickerTitle"));
    if (picked) onPickFolder(picked);
  };

  const showNotice = planMode || permissionMode === "full";

  return (
    <div className="composer-area">
      <div className="composer-inner">
        {slashOpen && commands.length > 0 ? (
          <div
            className="popover popover-side-top popover-start composer-suggest"
            role="listbox"
            aria-label={t("chat.slashTitle")}
          >
            {commands.map((command, index) => {
              const Icon = command.icon;
              return (
                <button
                  key={command.name}
                  type="button"
                  className={cn("slash-item", index === slashIndex && "is-active")}
                  onMouseEnter={() => setSlashIndex(index)}
                  onClick={() => runCommand(command.name)}
                >
                  <span className="menu-icon">
                    <Icon size={13} />
                  </span>
                  <span className="slash-command">/{command.name}</span>
                  <span className="slash-desc">
                    {t(`commands.${command.name}`)}
                  </span>
                </button>
              );
            })}
            <div className="mention-footer">{t("chat.slashHint")}</div>
          </div>
        ) : null}

        {!slashOpen && mention && !dismissed ? (
          <div
            className="popover popover-side-top popover-start composer-suggest"
            role="listbox"
            aria-label={t("chat.mentionsTitle")}
          >
            {fileLoading && fileResults.length === 0 ? (
              <div className="mention-footer">{t("common.loading")}</div>
            ) : fileResults.length === 0 ? (
              <div className="mention-footer">{t("chat.noFiles")}</div>
            ) : (
              fileResults.map((file, index) => (
                <button
                  key={file.path}
                  type="button"
                  className={cn(
                    "mention-item",
                    index === fileIndex && "is-active",
                  )}
                  onMouseEnter={() => setFileIndex(index)}
                  onClick={() => insertMention(file)}
                >
                  <FileText size={13} />
                  <span className="file-name">{file.name}</span>
                  <span className="file-path">
                    {relativePath(folder, file.path)}
                  </span>
                </button>
              ))
            )}
            <div className="mention-footer">{t("chat.mentionsHint")}</div>
          </div>
        ) : null}

        {showNotice ? (
          <div className="composer-notice">
            {planMode ? <ListTodo size={13} /> : <ShieldAlert size={13} />}
            <span>
              {planMode ? t("chat.planNotice") : t("chat.fullAccessNotice")}
            </span>
          </div>
        ) : null}

        {models.length === 0 ? (
          <div className="setup-hint" style={{ marginBottom: 8 }}>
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

        <div
          className={cn("composer", dragging && "is-dragging")}
          onDragEnter={(event) => {
            event.preventDefault();
            setDragging(true);
          }}
          onDragOver={(event) => {
            event.preventDefault();
            event.dataTransfer.dropEffect = "copy";
            setDragging(true);
          }}
          onDragLeave={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node)) {
              setDragging(false);
            }
          }}
          onDrop={(event) => void handleDrop(event)}
        >
          {attachments.length || images.length ? (
            <div className="composer-attachments">
              {attachments.map((attachment) => (
                <span className="attachment-chip" key={attachment.path}>
                  {attachment.kind === "image" ? (
                    <ImageIcon size={12} />
                  ) : (
                    <Paperclip size={12} />
                  )}
                  <span>{attachment.name}</span>
                  <button
                    type="button"
                    aria-label={t("common.remove")}
                    onClick={() =>
                      setAttachments((current) =>
                        current.filter((item) => item.path !== attachment.path),
                      )
                    }
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
              {images.map((image, index) => (
                <span className="attachment-chip" key={`${image.name}-${index}`}>
                  <ImageIcon size={12} />
                  <span>{image.name}</span>
                  <button
                    type="button"
                    aria-label={t("common.remove")}
                    onClick={() =>
                      setImages((current) =>
                        current.filter((_, itemIndex) => itemIndex !== index),
                      )
                    }
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
            </div>
          ) : null}

          <textarea
            ref={textareaRef}
            className="composer-textarea"
            value={value}
            rows={1}
            placeholder={t("chat.composerPlaceholder")}
            aria-label={t("chat.composerPlaceholder")}
            onChange={(event) => {
              setValue(event.target.value);
              setCaret(event.target.selectionStart ?? event.target.value.length);
              setDismissed(false);
            }}
            onSelect={(event) =>
              setCaret(event.currentTarget.selectionStart ?? 0)
            }
            onKeyDown={handleKeyDown}
            onPaste={(event) => void handlePaste(event)}
          />

          <div className="composer-controls">
            <button
              type="button"
              className="icon-btn"
              aria-label={t("chat.attachFiles")}
              title={t("chat.attachFiles")}
              onClick={() => void addAttachments()}
            >
              <Paperclip size={15} />
            </button>

            <Popover
              open={folderOpen}
              onClose={() => setFolderOpen(false)}
              side="top"
              align="start"
              width={300}
              trigger={
                <button
                  type="button"
                  className={cn("chip", folderOpen && "is-active")}
                  onClick={() => setFolderOpen((open) => !open)}
                  title={t("chat.folderMenu")}
                >
                  <FolderOpen size={13} />
                  <span className="chip-label" title={folderLabel}>
                    {folderLabel}
                  </span>
                </button>
              }
            >
              <div className="folder-menu" style={{ minWidth: 260 }}>
                <button
                  type="button"
                  className={cn("folder-item", !recentFolders.includes(folder) && folder !== defaultFolder && "is-selected")}
                  onClick={() => {
                    setFolderOpen(false);
                    void pickAndSet();
                  }}
                >
                  <strong>{t("chat.openFolder")}</strong>
                  <span className="folder-item-path">{t("chat.folderPickerTitle")}</span>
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
                  <strong>{t("chat.defaultProject")}</strong>
                  <span className="folder-item-path">{defaultFolderLabel}</span>
                </button>
                {recentFolders.length > 0 ? (
                  <>
                    <div className="menu-separator" />
                    <SectionLabel>{t("chat.recentFolders")}</SectionLabel>
                    {recentFolders.slice(0, 5).map((recent) => (
                      <button
                        key={recent}
                        type="button"
                        className={cn("folder-item", recent === folder && "is-selected")}
                        onClick={() => {
                          setFolderOpen(false);
                          onPickFolder(recent);
                        }}
                      >
                        <span className="folder-item-path" title={recent}>
                          {recent}
                        </span>
                      </button>
                    ))}
                  </>
                ) : null}
              </div>
            </Popover>

            <Popover
              open={modelOpen}
              onClose={() => setModelOpen(false)}
              side="top"
              align="start"
              width={340}
              trigger={
                <button
                  type="button"
                  className={cn("chip", modelOpen && "is-active")}
                  onClick={() => {
                    setModelOpen((open) => !open);
                    setModelSearch("");
                  }}
                  title={t("chat.modelMenu")}
                >
                  <Cpu size={13} />
                  <span className="chip-label">
                    {selected
                      ? selected.name
                      : models.length
                        ? t("chat.selectModel")
                        : t("chat.noModels")}
                  </span>
                </button>
              }
            >
              <div style={{ padding: "2px 4px 6px" }}>
                <div className="search-box" style={{ margin: 0 }}>
                  <Search size={13} />
                  <input
                    value={modelSearch}
                    onChange={(event) => setModelSearch(event.target.value)}
                    placeholder={t("chat.searchModels")}
                    aria-label={t("chat.searchModels")}
                    autoFocus
                  />
                </div>
              </div>
              <div className="model-menu">
                {filteredModels.length === 0 ? (
                  <div className="mention-footer">
                    {models.length === 0
                      ? t("chat.noModelsHint")
                      : t("common.noResults")}
                  </div>
                ) : (
                  filteredModels.map(([provider, items]) => (
                    <div key={provider}>
                      <div className="model-provider-label">{provider}</div>
                      {items.map((model) => (
                        <button
                          key={`${model.providerId}:${model.id}`}
                          type="button"
                          className="model-item"
                          title={model.id}
                          onClick={() => {
                            onSelectModel(model);
                            setModelOpen(false);
                            setModelSearch("");
                          }}
                        >
                          <span className="model-item-name">{model.name}</span>
                          {model.contextWindow ? (
                            <span
                              style={{
                                color: "var(--text-faint)",
                                fontSize: 10,
                                fontVariantNumeric: "tabular-nums",
                              }}
                            >
                              {formatTokens(model.contextWindow)}
                            </span>
                          ) : null}
                          {selected?.id === model.id &&
                          selected?.providerId === model.providerId ? (
                            <Check size={13} className="check" />
                          ) : null}
                        </button>
                      ))}
                    </div>
                  ))
                )}
              </div>
            </Popover>

            {selected?.supportsEffort ? (
              <Popover
                open={effortOpen}
                onClose={() => setEffortOpen(false)}
                side="top"
                align="start"
                width={180}
                trigger={
                  <button
                    type="button"
                    className={cn("chip", effortOpen && "is-active")}
                    onClick={() => setEffortOpen((open) => !open)}
                    title={t("chat.effort")}
                  >
                    <Gauge size={13} />
                    <span>{effortLabel(currentEffort)}</span>
                  </button>
                }
              >
                <SectionLabel>{t("chat.effort")}</SectionLabel>
                {(selected.effortLevels.length
                  ? selected.effortLevels
                  : ["low", "medium", "high"]
                ).map((level) => (
                  <MenuItem
                    key={level}
                    selected={level === currentEffort}
                    onClick={() => {
                      onSetEffort(level);
                      setEffortOpen(false);
                    }}
                  >
                    {effortLabel(level)}
                  </MenuItem>
                ))}
              </Popover>
            ) : (
              <span className="chip" title={t("chat.effort")}>
                <Gauge size={13} />
                <span>{t("chat.fixedLow")}</span>
              </span>
            )}

            <button
              type="button"
              className={cn("chip", planMode && "plan")}
              onClick={onTogglePlan}
              title={t("chat.planHint")}
              aria-pressed={planMode}
            >
              <ListTodo size={13} />
              <span>{t("chat.planMode")}</span>
            </button>

            <Popover
              open={permissionOpen}
              onClose={() => setPermissionOpen(false)}
              side="top"
              align="start"
              width={250}
              trigger={
                <button
                  type="button"
                  className={cn(
                    "chip",
                    permissionOpen && "is-active",
                    permissionMode === "full" && "warn",
                  )}
                  onClick={() => setPermissionOpen((open) => !open)}
                  title={t("permission.title")}
                >
                  {permissionMode === "full" ? (
                    <ShieldAlert size={13} />
                  ) : (
                    <Shield size={13} />
                  )}
                  <span>
                    {permissionMode === "full"
                      ? t("chat.fullBadge")
                      : t("chat.askBadge")}
                  </span>
                </button>
              }
            >
              <MenuItem
                icon={<Shield size={14} />}
                selected={permissionMode === "ask"}
                onClick={() => {
                  onSetPermission("ask");
                  setPermissionOpen(false);
                }}
              >
                {t("chat.permissionAsk")}
              </MenuItem>
              <MenuItem
                icon={<ShieldAlert size={14} />}
                selected={permissionMode === "full"}
                onClick={() => {
                  onSetPermission("full");
                  setPermissionOpen(false);
                }}
              >
                {t("chat.permissionFull")}
              </MenuItem>
            </Popover>

            <div className="composer-right">
              {usage && contextWindow ? (
                <span
                  className="context-meter"
                  title={`${t("chat.contextUsage", {
                    used: formatTokens(used),
                    total: formatTokens(contextWindow),
                  })} · ${t("chat.contextPercent", {
                    percent: Math.round((used / contextWindow) * 100),
                  })}`}
                >
                  <svg
                    className="context-ring"
                    viewBox="0 0 14 14"
                    aria-hidden
                  >
                    <circle
                      cx="7"
                      cy="7"
                      r={radius}
                      stroke="var(--panel-3)"
                      strokeWidth="2.4"
                    />
                    <circle
                      cx="7"
                      cy="7"
                      r={radius}
                      stroke="var(--accent-solid)"
                      strokeLinecap="round"
                      strokeDasharray={circumference}
                      strokeDashoffset={
                        circumference -
                        (Math.max(0, Math.min(100, percent ?? 0)) / 100) *
                          circumference
                      }
                    />
                  </svg>
                  {formatTokens(used)}
                </span>
              ) : null}
              {sending ? (
                <button
                  type="button"
                  className="send-btn stop"
                  onClick={onStop}
                  aria-label={t("chat.stopHint")}
                  title={t("chat.stopHint")}
                >
                  <Square size={12} fill="currentColor" />
                </button>
              ) : (
                <button
                  type="button"
                  className="send-btn"
                  onClick={() => void submit()}
                  disabled={
                    busy ||
                    !selected ||
                    (!value.trim() && attachments.length === 0 && images.length === 0)
                  }
                  aria-label={t("chat.sendHint")}
                  title={t("chat.sendHint")}
                >
                  <ArrowUp size={16} strokeWidth={2.2} />
                </button>
              )}
            </div>
          </div>
        </div>
        <div className="composer-hint">
          {dragging ? <span>{t("chat.dropImages")}</span> : t("chat.sendHint")}
        </div>
      </div>
    </div>
  );
});

