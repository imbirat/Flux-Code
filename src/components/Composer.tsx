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
  ChevronRight,
  Cpu,
  Download,
  Eraser,
  FileText,
  FolderOpen,
  Image as ImageIcon,
  ListTodo,
  Monitor,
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
import { ConfirmDialog, MenuItem, Popover, SectionLabel } from "./ui";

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

function EffortSlider({
  levels,
  value,
  labelFor,
  onChange,
}: {
  levels: string[];
  value: string;
  labelFor: (level: string) => string;
  onChange: (level: string) => void;
}) {
  const trackRef = useRef<HTMLDivElement>(null);
  const count = levels.length;
  const last = Math.max(1, count - 1);
  const index = Math.max(0, levels.indexOf(value));
  const activeIndex = count <= 1 ? 0 : index;
  const ratio = count <= 1 ? 1 : activeIndex / last;
  const percent = (ratio * 100).toFixed(2);
  const offset = (ratio * 26).toFixed(2);
  const stopPosition = (position: number) => {
    const value = count <= 1 ? 1 : position / last;
    return {
      left: `calc(13px + ${(value * 100).toFixed(2)}% - ${(value * 26).toFixed(2)}px)`,
    };
  };

  const pick = (clientX: number) => {
    const rect = trackRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || count <= 1) return;
    const usable = Math.max(1, rect.width - 26);
    const raw = (clientX - rect.left - 13) / usable;
    const next = Math.max(0, Math.min(last, Math.round(raw * last)));
    if (levels[next] && levels[next] !== value) onChange(levels[next]);
  };

  return (
    <div
      ref={trackRef}
      className="effort-slider"
      role="slider"
      tabIndex={0}
      aria-label={labelFor(value)}
      aria-valuemin={0}
      aria-valuemax={last}
      aria-valuenow={activeIndex}
      aria-valuetext={labelFor(value)}
      onPointerDown={(event) => {
        event.currentTarget.focus();
        event.currentTarget.setPointerCapture(event.pointerId);
        pick(event.clientX);
      }}
      onPointerMove={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
          pick(event.clientX);
        }
      }}
      onPointerUp={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
          event.currentTarget.releasePointerCapture(event.pointerId);
        }
      }}
      onKeyDown={(event) => {
        let next = activeIndex;
        if (event.key === "ArrowLeft" || event.key === "ArrowDown") {
          next = Math.max(0, activeIndex - 1);
        } else if (event.key === "ArrowRight" || event.key === "ArrowUp") {
          next = Math.min(last, activeIndex + 1);
        } else if (event.key === "Home") {
          next = 0;
        } else if (event.key === "End") {
          next = last;
        } else {
          return;
        }
        event.preventDefault();
        if (levels[next] && levels[next] !== value) onChange(levels[next]);
      }}
    >
      <div className="effort-slider-track">
        <div
          className="effort-slider-fill"
          style={{ width: `calc(13px + ${percent}% - ${offset}px)` }}
        />
        {levels.map((level, position) => (
          <span
            key={level}
            className={cn(
              "effort-slider-dot",
              position <= activeIndex && "is-filled",
            )}
            style={stopPosition(position)}
          />
        ))}
        <span
          className="effort-slider-thumb"
          style={{
            left: `calc(13px + ${percent}% - ${offset}px)`,
          }}
        />
      </div>
    </div>
  );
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
  const [confirmFullAccess, setConfirmFullAccess] = useState(false);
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
      setEffortOpen(false);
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
      setEffortOpen(false);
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
    if (!selected) {
      notify(t("errors.noModel"), "error");
      return;
    }
    if (!selected.supportsVision) {
      notify(t("chat.visionUnsupported"), "error");
      return;
    }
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
    if (!selected) {
      notify(t("errors.noModel"), "error");
      return;
    }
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
          className={cn("composer-stack", dragging && "is-dragging")}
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
          <div className="composer-context">
            <span className="composer-env" title={t("chat.thisComputerHint")}>
              <Monitor size={15} />
              <span>{t("chat.thisComputer")}</span>
            </span>
            <Popover
              open={folderOpen}
              onClose={() => setFolderOpen(false)}
              side="top"
              align="start"
              width={300}
              trigger={
                <button
                  type="button"
                  className={cn("composer-project-btn", folderOpen && "is-active")}
                  onClick={() => setFolderOpen((open) => !open)}
                  title={t("chat.folderMenu")}
                >
                  <FolderOpen size={15} />
                  <span>{t("chat.chooseProject")}</span>
                </button>
              }
            >
              <div className="folder-menu" style={{ minWidth: 260 }}>
                <button
                  type="button"
                  className={cn(
                    "folder-item",
                    !recentFolders.includes(folder) &&
                      folder !== defaultFolder &&
                      "is-selected",
                  )}
                  onClick={() => {
                    setFolderOpen(false);
                    void pickAndSet();
                  }}
                >
                  <strong>{t("chat.openFolder")}</strong>
                  <span className="folder-item-path">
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
                        className={cn(
                          "folder-item",
                          recent === folder && "is-selected",
                        )}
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
            <span className="composer-folder" title={folder}>
              {folderLabel}
            </span>
          </div>

          <div className={cn("composer", dragging && "is-dragging")}>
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
              className="composer-attach"
              aria-label={t("chat.attachFiles")}
              title={t("chat.attachFiles")}
              disabled={!selected}
              onClick={() => void addAttachments()}
            >
              <Plus size={19} strokeWidth={1.9} />
            </button>

            <Popover
              open={permissionOpen}
              onClose={() => setPermissionOpen(false)}
              side="top"
              align="start"
              width={320}
              trigger={
                <button
                  type="button"
                  className={cn(
                    "composer-text-btn",
                    permissionOpen && "is-active",
                    permissionMode === "full" && "is-warn",
                  )}
                  onClick={() => setPermissionOpen((open) => !open)}
                  title={t("permission.title")}
                >
                  {permissionMode === "full" ? (
                    <ShieldAlert size={14} />
                  ) : null}
                  <span>
                    {permissionMode === "full"
                      ? t("chat.fullBadge")
                      : permissionMode === "approve"
                        ? t("chat.approveBadge")
                        : t("chat.askBadge")}
                  </span>
                </button>
              }
            >
              <MenuItem
                icon={<Shield size={14} />}
                description={t("chat.permissionAskDesc")}
                selected={permissionMode === "ask"}
                onClick={() => {
                  onSetPermission("ask");
                  setPermissionOpen(false);
                }}
              >
                {t("chat.permissionAsk")}
              </MenuItem>
              <MenuItem
                icon={<Shield size={14} />}
                description={t("chat.permissionApproveDesc")}
                selected={permissionMode === "approve"}
                onClick={() => {
                  onSetPermission("approve");
                  setPermissionOpen(false);
                }}
              >
                {t("chat.permissionApprove")}
              </MenuItem>
              <MenuItem
                icon={<ShieldAlert size={14} />}
                description={t("chat.permissionFullDesc")}
                selected={permissionMode === "full"}
                onClick={() => {
                  setPermissionOpen(false);
                  if (permissionMode !== "full") setConfirmFullAccess(true);
                }}
              >
                {t("chat.permissionFull")}
              </MenuItem>
            </Popover>

            <button
              type="button"
              className={cn(
                "composer-text-btn composer-plan-btn",
                planMode && "is-plan",
              )}
              onClick={onTogglePlan}
              title={t("chat.planHint")}
              aria-pressed={planMode}
            >
              <ListTodo size={14} />
              <span>{t("chat.planMode")}</span>
            </button>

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

              <Popover
                open={modelOpen || effortOpen}
                onClose={() => {
                  setModelOpen(false);
                  setEffortOpen(false);
                }}
                side="top"
                align="end"
                width={254}
                className={cn(
                  "composer-popover",
                  effortOpen ? "effort-pop" : "model-pop",
                )}
                trigger={
                  <div
                    className={cn(
                      "model-effort-pill",
                      (modelOpen || effortOpen) && "is-active",
                    )}
                  >
                    <button
                      type="button"
                      className="model-pill-name"
                      title={t("chat.modelMenu")}
                      onClick={() => {
                        setEffortOpen(false);
                        setModelOpen((open) => !open);
                        if (!modelOpen) setModelSearch("");
                      }}
                    >
                      {selected
                        ? selected.name
                        : models.length
                          ? t("chat.selectModel")
                          : t("chat.noModels")}
                    </button>
                    {selected?.supportsEffort &&
                    selected.effortLevels.length > 0 ? (
                      <button
                        type="button"
                        className="model-pill-effort"
                        title={t("chat.effort")}
                        onClick={() => {
                          setModelOpen(false);
                          setEffortOpen((open) => !open);
                        }}
                      >
                        {effortLabel(currentEffort)}
                      </button>
                    ) : selected ? (
                      <span
                        className="model-pill-effort is-disabled"
                        title={t("chat.effortUnsupported")}
                        aria-disabled="true"
                      >
                        {t("chat.fixedLow")}
                      </span>
                    ) : null}
                  </div>
                }
              >
                {effortOpen &&
                selected?.supportsEffort &&
                selected.effortLevels.length > 0 ? (
                  <div className="effort-popover">
                    <div className="effort-popover-value">
                      {effortLabel(currentEffort)}
                    </div>
                    <button
                      type="button"
                      className="effort-popover-model"
                      onClick={() => {
                        setEffortOpen(false);
                        setModelOpen(true);
                        setModelSearch("");
                      }}
                    >
                      <span>{selected.name}</span>
                      <ChevronRight size={12} />
                    </button>
                    <EffortSlider
                      levels={selected.effortLevels}
                      value={currentEffort}
                      labelFor={effortLabel}
                      onChange={onSetEffort}
                    />
                  </div>
                ) : (
                  <div className="model-picker">
                    <div className="model-picker-title">
                      {t("chat.selectModel")}
                    </div>
                    <div className="model-picker-search">
                      <Search size={13} />
                      <input
                        value={modelSearch}
                        onChange={(event) => setModelSearch(event.target.value)}
                        placeholder={t("chat.searchModels")}
                        aria-label={t("chat.searchModels")}
                        autoFocus
                      />
                    </div>
                    <div className="model-menu">
                      {filteredModels.length === 0 ? (
                        <div className="model-picker-empty">
                          {models.length === 0
                            ? t("chat.noModelsHint")
                            : t("common.noResults")}
                        </div>
                      ) : (
                        filteredModels.map(([provider, items]) => (
                          <div key={provider} role="group" aria-label={provider}>
                            <div className="model-provider-label">{provider}</div>
                            {items.map((model) => {
                              const isSelected =
                                selected?.id === model.id &&
                                selected?.providerId === model.providerId;
                              return (
                                <button
                                  key={`${model.providerId}:${model.id}`}
                                  type="button"
                                  className={cn(
                                    "model-item",
                                    isSelected && "is-selected",
                                  )}
                                  title={model.id}
                                  aria-pressed={isSelected}
                                  onClick={() => {
                                    onSelectModel(model);
                                    setModelOpen(false);
                                    setEffortOpen(false);
                                    setModelSearch("");
                                  }}
                                >
                                  <span className="model-item-name">
                                    {model.name}
                                  </span>
                                  {isSelected ? (
                                    <Check size={16} className="check" />
                                  ) : null}
                                </button>
                              );
                            })}
                          </div>
                        ))
                      )}
                    </div>
                    <div className="model-picker-footer">
                      <button
                        type="button"
                        className="model-picker-connect"
                        onClick={() => {
                          setModelOpen(false);
                          setEffortOpen(false);
                          setModelSearch("");
                          onOpenSettings();
                        }}
                      >
                        <Settings size={14} />
                        <span>{t("chat.connectProvider")}</span>
                      </button>
                    </div>
                  </div>
                )}
              </Popover>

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
                  <ArrowUp size={16} strokeWidth={2.3} />
                </button>
              )}
            </div>
          </div>
          </div>
        </div>
        {dragging ? (
          <div className="composer-hint">{t("chat.dropImages")}</div>
        ) : null}
      </div>
      <ConfirmDialog
        open={confirmFullAccess}
        title={t("permission.fullConfirmTitle")}
        body={t("permission.fullConfirmBody")}
        confirmLabel={t("permission.fullConfirmEnable")}
        cancelLabel={t("common.cancel")}
        danger
        onConfirm={() => onSetPermission("full")}
        onClose={() => setConfirmFullAccess(false)}
      />
    </div>
  );
});

