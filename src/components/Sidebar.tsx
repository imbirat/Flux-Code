import { useMemo, useState } from "react";
import {
  Download,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Plus,
  Search,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import type { ChatSummary } from "../lib/types";
import { useI18n } from "../lib/i18n";
import { groupLabel } from "../lib/utils";
import { BrandMark } from "./Brand";
import { ConfirmDialog, IconButton, Modal } from "./ui";

export function Sidebar({
  chats,
  currentChatId,
  collapsed,
  onToggle,
  onNewChat,
  onSelectChat,
  onRenameChat,
  onDeleteChat,
  onExportChat,
  onOpenSettings,
  updateAvailable,
}: {
  chats: ChatSummary[];
  currentChatId: string | null;
  collapsed: boolean;
  onToggle: () => void;
  onNewChat: () => void;
  onSelectChat: (chatId: string) => void;
  onRenameChat: (chatId: string, title: string) => Promise<void>;
  onDeleteChat: (chatId: string) => Promise<void>;
  onExportChat: (chatId: string) => void;
  onOpenSettings: () => void;
  updateAvailable: boolean;
}) {
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  const [renaming, setRenaming] = useState<ChatSummary | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [deleting, setDeleting] = useState<ChatSummary | null>(null);
  const [busy, setBusy] = useState(false);

  const groups = useMemo(() => {
    const query = search.trim().toLowerCase();
    const filtered = chats
      .filter((chat) => !query || chat.title.toLowerCase().includes(query))
      .sort((a, b) => b.updatedAt - a.updatedAt);
    const labels = {
      today: t("sidebar.today"),
      yesterday: t("sidebar.yesterday"),
      week: t("sidebar.previous7"),
      older: t("sidebar.older"),
    };
    const map = new Map<string, ChatSummary[]>();
    for (const chat of filtered) {
      const label = groupLabel(chat.updatedAt, labels);
      const list = map.get(label) ?? [];
      list.push(chat);
      map.set(label, list);
    }
    return [...map.entries()];
  }, [chats, search, t]);

  const submitRename = async () => {
    if (!renaming) return;
    const value = renameValue.trim();
    if (!value) return;
    setBusy(true);
    try {
      await onRenameChat(renaming.id, value);
      setRenaming(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <aside className={`sidebar ${collapsed ? "is-collapsed" : ""}`}>
      <div className="sidebar-head">
        <button
          type="button"
          className="brand"
          onClick={() => {
            if (collapsed) onToggle();
          }}
          title={collapsed ? t("app.expandSidebar") : t("app.name")}
          aria-label={t("app.logoLabel")}
        >
          <span className="brand-mark">
            <BrandMark size={22} />
          </span>
          {!collapsed ? <span className="brand-name">{t("app.shortName")}</span> : null}
        </button>
        {!collapsed ? (
          <IconButton label={t("app.collapseSidebar")} onClick={onToggle}>
            <PanelLeftClose size={15} />
          </IconButton>
        ) : null}
      </div>

      <div className="sidebar-scroll">
        <button
          type="button"
          className="new-chat-btn"
          onClick={onNewChat}
          title={t("sidebar.newChat")}
        >
          <Plus size={15} />
          {!collapsed ? <span>{t("sidebar.newChat")}</span> : null}
        </button>

        {!collapsed ? (
          <>
            {chats.length > 4 ? (
              <div className="search-box" style={{ margin: "12px 0 2px" }}>
                <Search size={13} />
                <input
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                  placeholder={t("sidebar.searchPlaceholder")}
                  aria-label={t("sidebar.searchChats")}
                />
              </div>
            ) : null}

            {groups.length === 0 ? (
              <div className="sidebar-empty">
                {chats.length === 0 ? (
                  <>
                    <div style={{ color: "var(--text-soft)", marginBottom: 3 }}>
                      {t("sidebar.noChats")}
                    </div>
                    {t("sidebar.noChatsHint")}
                  </>
                ) : (
                  t("common.noResults")
                )}
              </div>
            ) : (
              groups.map(([label, items]) => (
                <div className="chat-group" key={label}>
                  <div className="chat-group-title">{label}</div>
                  {items.map((chat) => (
                    <div
                      key={chat.id}
                      className={`chat-item ${chat.id === currentChatId ? "is-active" : ""}`}
                      onClick={() => onSelectChat(chat.id)}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          onSelectChat(chat.id);
                        }
                      }}
                      title={chat.title}
                    >
                      <span className="chat-item-title">{chat.title}</span>
                      <span className="chat-item-actions">
                        <button
                          type="button"
                          className="mini-icon-btn"
                          aria-label={t("sidebar.exportChat")}
                          title={t("sidebar.exportChat")}
                          onClick={(event) => {
                            event.stopPropagation();
                            onExportChat(chat.id);
                          }}
                        >
                          <Download size={12} />
                        </button>
                        <button
                          type="button"
                          className="mini-icon-btn"
                          aria-label={t("common.rename")}
                          title={t("common.rename")}
                          onClick={(event) => {
                            event.stopPropagation();
                            setRenaming(chat);
                            setRenameValue(chat.title);
                          }}
                        >
                          <Pencil size={12} />
                        </button>
                        <button
                          type="button"
                          className="mini-icon-btn"
                          aria-label={t("common.delete")}
                          title={t("common.delete")}
                          onClick={(event) => {
                            event.stopPropagation();
                            setDeleting(chat);
                          }}
                        >
                          <Trash2 size={12} />
                        </button>
                      </span>
                    </div>
                  ))}
                </div>
              ))
            )}
          </>
        ) : null}
      </div>

      <div className="sidebar-foot">
        <button
          type="button"
          className="sidebar-foot-btn"
          onClick={onOpenSettings}
          title={t("app.settings")}
        >
          <Settings size={15} />
          {!collapsed ? <span>{t("app.settings")}</span> : null}
          {updateAvailable ? <span className="update-dot" /> : null}
        </button>
        {collapsed ? (
          <button
            type="button"
            className="sidebar-foot-btn"
            onClick={onToggle}
            title={t("app.expandSidebar")}
          >
            <PanelLeftOpen size={15} />
          </button>
        ) : null}
      </div>

      <Modal
        open={!!renaming}
        onClose={() => setRenaming(null)}
        width={400}
        labelledBy="rename-title"
      >
        <div className="modal-head">
          <h2 className="modal-title" id="rename-title">
            {t("sidebar.renameTitle")}
          </h2>
          <IconButton label={t("common.close")} onClick={() => setRenaming(null)}>
            <X size={15} />
          </IconButton>
        </div>
        <input
          className="input"
          autoFocus
          value={renameValue}
          placeholder={t("sidebar.renamePlaceholder")}
          onChange={(event) => setRenameValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              void submitRename();
            }
          }}
        />
        <div className="modal-actions">
          <button
            type="button"
            className="btn btn-ghost btn-md"
            onClick={() => setRenaming(null)}
          >
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn btn-primary btn-md"
            disabled={busy || !renameValue.trim()}
            onClick={() => void submitRename()}
          >
            {t("common.save")}
          </button>
        </div>
      </Modal>

      <ConfirmDialog
        open={!!deleting}
        title={t("sidebar.deleteTitle")}
        body={t("sidebar.deleteBody")}
        confirmLabel={t("common.delete")}
        cancelLabel={t("common.cancel")}
        danger
        onClose={() => setDeleting(null)}
        onConfirm={() => {
          if (deleting) void onDeleteChat(deleting.id);
        }}
      />
    </aside>
  );
}
