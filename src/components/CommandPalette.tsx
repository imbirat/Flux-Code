import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  Archive,
  Command as CommandIcon,
  Cpu,
  Download,
  FileText,
  Globe2,
  ListTodo,
  MessageSquare,
  Moon,
  PanelLeft,
  PanelRight,
  Search,
  Settings,
  Shield,
  TerminalSquare,
} from "lucide-react";
import { useI18n } from "../lib/i18n";
import type { ChatSummary, ModelInfo } from "../lib/types";
import { fuzzyMatch } from "../lib/utils";

export type PaletteAction =
  | "newChat"
  | "toggleSidebar"
  | "togglePanel"
  | "focusComposer"
  | "openSettings"
  | "exportChat"
  | "planMode"
  | "permissions"
  | "compact"
  | "fluxMd"
  | "browser"
  | "terminal"
  | "theme"
  | { selectModel: string }
  | { openChat: string };

type Item = {
  key: string;
  icon: ReactNode;
  label: string;
  hint?: string;
  group: string;
  run: () => void;
};

export function CommandPalette({
  open,
  onClose,
  onAction,
  chats,
  models,
  currentChatId,
}: {
  open: boolean;
  onClose: () => void;
  onAction: (action: PaletteAction) => void;
  chats: ChatSummary[];
  models: ModelInfo[];
  currentChatId: string | null;
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setIndex(0);
      window.setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [open]);

  const items = useMemo<Item[]>(() => {
    const actions: Item[] = [
      {
        key: "newChat",
        icon: <MessageSquare size={14} />,
        label: t("palette.newChat"),
        group: t("palette.actions"),
        run: () => onAction("newChat"),
      },
      {
        key: "toggleSidebar",
        icon: <PanelLeft size={14} />,
        label: t("palette.toggleSidebar"),
        group: t("palette.actions"),
        run: () => onAction("toggleSidebar"),
      },
      {
        key: "togglePanel",
        icon: <PanelRight size={14} />,
        label: t("palette.togglePanel"),
        group: t("palette.actions"),
        run: () => onAction("togglePanel"),
      },
      {
        key: "focusComposer",
        icon: <CommandIcon size={14} />,
        label: t("palette.focusComposer"),
        group: t("palette.actions"),
        run: () => onAction("focusComposer"),
      },
      {
        key: "openSettings",
        icon: <Settings size={14} />,
        label: t("palette.openSettings"),
        group: t("palette.actions"),
        run: () => onAction("openSettings"),
      },
      {
        key: "exportChat",
        icon: <Download size={14} />,
        label: t("palette.exportChat"),
        group: t("palette.actions"),
        run: () => onAction("exportChat"),
      },
      {
        key: "planMode",
        icon: <ListTodo size={14} />,
        label: t("palette.planMode"),
        group: t("palette.actions"),
        run: () => onAction("planMode"),
      },
      {
        key: "permissions",
        icon: <Shield size={14} />,
        label: t("palette.permissions"),
        group: t("palette.actions"),
        run: () => onAction("permissions"),
      },
      {
        key: "compact",
        icon: <Archive size={14} />,
        label: t("palette.compact"),
        group: t("palette.actions"),
        run: () => onAction("compact"),
      },
      {
        key: "fluxMd",
        icon: <FileText size={14} />,
        label: t("palette.fluxMd"),
        group: t("palette.actions"),
        run: () => onAction("fluxMd"),
      },
      {
        key: "browser",
        icon: <Globe2 size={14} />,
        label: t("palette.browser"),
        group: t("palette.actions"),
        run: () => onAction("browser"),
      },
      {
        key: "terminal",
        icon: <TerminalSquare size={14} />,
        label: t("palette.terminal"),
        group: t("palette.actions"),
        run: () => onAction("terminal"),
      },
      {
        key: "theme",
        icon: <Moon size={14} />,
        label: t("palette.theme"),
        group: t("palette.actions"),
        run: () => onAction("theme"),
      },
    ];
    const chatItems: Item[] = chats.slice(0, 30).map((chat) => ({
      key: `chat:${chat.id}`,
      icon: <MessageSquare size={14} />,
      label: chat.title,
      hint: chat.id === currentChatId ? t("chat.assistant") : undefined,
      group: t("palette.chats"),
      run: () => onAction({ openChat: chat.id }),
    }));
    const modelItems: Item[] = models.slice(0, 200).map((model) => ({
      key: `model:${model.providerId}:${model.id}`,
      icon: <Cpu size={14} />,
      label: model.name,
      hint: model.providerName,
      group: t("chat.modelMenu"),
      run: () => onAction({ selectModel: `${model.providerId}\n${model.id}` }),
    }));
    return [...actions, ...chatItems, ...modelItems];
  }, [chats, currentChatId, models, onAction, t]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return items.slice(0, 40);
    return items
      .filter(
        (item) =>
          fuzzyMatch(item.label, needle) ||
          (item.hint ?? "").toLowerCase().includes(needle),
      )
      .slice(0, 40);
  }, [items, query]);

  useEffect(() => {
    setIndex(0);
  }, [query]);

  useEffect(() => {
    const active = listRef.current?.querySelector(".palette-item.is-active");
    active?.scrollIntoView({ block: "nearest" });
  }, [index, filtered.length]);

  if (!open) return null;

  const move = (delta: number) => {
    if (filtered.length === 0) return;
    setIndex((value) => (value + delta + filtered.length) % filtered.length);
  };

  const groups: { label: string; items: Item[] }[] = [];
  for (const item of filtered) {
    const last = groups[groups.length - 1];
    if (last && last.label === item.group) last.items.push(item);
    else groups.push({ label: item.group, items: [item] });
  }

  let flatIndex = -1;

  return createPortal(
    <div
      className="palette-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="palette"
        role="dialog"
        aria-modal="true"
        aria-label={t("palette.title")}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            move(1);
          } else if (event.key === "ArrowUp") {
            event.preventDefault();
            move(-1);
          } else if (event.key === "Enter") {
            event.preventDefault();
            filtered[index]?.run();
            onClose();
          } else if (event.key === "Escape") {
            event.preventDefault();
            onClose();
          }
        }}
      >
        <div className="palette-input-row">
          <Search size={15} />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("palette.placeholder")}
            aria-label={t("palette.placeholder")}
            spellCheck={false}
          />
        </div>
        <div className="palette-list" ref={listRef}>
          {filtered.length === 0 ? (
            <div className="palette-empty">{t("palette.noResults")}</div>
          ) : (
            groups.map((group) => (
              <div key={group.label}>
                <div className="menu-heading">{group.label}</div>
                {group.items.map((item) => {
                  flatIndex += 1;
                  const active = flatIndex === index;
                  return (
                    <button
                      key={item.key}
                      type="button"
                      className={`palette-item ${active ? "is-active" : ""}`}
                      onMouseEnter={() => setIndex(flatIndex)}
                      onClick={() => {
                        item.run();
                        onClose();
                      }}
                    >
                      <span className="menu-icon">{item.icon}</span>
                      <span className="menu-label">{item.label}</span>
                      {item.hint ? (
                        <span className="palette-hint">{item.hint}</span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
        <div className="palette-footer">
          <span>↑↓ {t("palette.navigateHint")}</span>
          <span>⏎ {t("palette.selectHint")}</span>
          <span>Esc {t("palette.closeHint")}</span>
        </div>
      </div>
    </div>,
    document.body,
  );
}

export function isPaletteAction(
  value: PaletteAction,
): value is Exclude<PaletteAction, object> {
  return typeof value === "string";
}
