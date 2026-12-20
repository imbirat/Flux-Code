import { useMemo, useState } from "react";
import {
  Download,
  Folder,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Search,
  Settings,
  SquarePen,
  Trash2,
  X,
} from "lucide-react";
import type { ChatSummary } from "../lib/types";
import { useI18n } from "../lib/i18n";
import { basename, cn } from "../lib/utils";
import { BrandMark } from "./Brand";
import { ConfirmDialog, IconButton, Modal } from "./ui";

function normalizeFolder(path: string) {
  return path.replace(/[\\/]+$/, "").toLowerCase();
}

export function Sidebar({
  chats,
  currentChatId,
  defaultFolder,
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
  defaultFolder: string;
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
  const [searchOpen, setSearchOpen] = useState(false);
  const [renaming, setRenaming] = useState<ChatSummary | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [deleting, setDeleting] = useState<ChatSummary | null>(null);
  const [busy, setBusy] = useState(false);

  const { projects, recents, filtered } = useMemo(() => {
    const query = search.trim().toLowerCase();
    const defaultKey = normalizeFolder(defaultFolder);
    const isProjectFolder = (folder: string | null): folder is string =>
      !!folder && normalizeFolder(folder) !== defaultKey;
    const sorted = chats
      .filter((chat) => {
        if (!query) return true;
        if (chat.title.toLowerCase().includes(query)) return true;
        if (!chat.folder) return false;
        return (
          chat.folder.toLowerCase().includes(query) ||
          basename(chat.folder).toLowerCase().includes(query)
        );
      })
      .sort((a, b) => b.updatedAt - a.updatedAt);
    const map = new Map<string, { folder: string; chats: ChatSummary[] }>();
    const recent: ChatSummary[] = [];
    for (const chat of sorted) {
      if (isProjectFolder(chat.folder)) {
        const key = normalizeFolder(chat.folder);
        const group = map.get(key) ?? { folder: chat.folder, chats: [] };
        group.chats.push(chat);
        map.set(key, group);
      } else {
        recent.push(chat);
      }
    }
    return {
      projects: [...map.values()],
      recents: recent,
      filtered: sorted.length,
    };
  }, [chats, defaultFolder, search]);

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

  const toggleSearch = () => {
    if (searchOpen || search) {
      setSearchOpen(false);
      setSearch("");
    } else {
      setSearchOpen(true);
    }
  };

  const renderChat = (chat: ChatSummary) => (
    <div
      key={chat.id}
      className={cn("chat-item", chat.id === currentChatId && "is-active")}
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
  );

  return (
    <aside className={cn("sidebar", collapsed && "is-collapsed")}>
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
          {!collapsed ? <span className="brand-name">{t("app.name")}</span> : null}
        </button>
        {!collapsed ? (
          <div className="sidebar-head-actions">
            <IconButton
              label={t("sidebar.searchChats")}
              onClick={toggleSearch}
              active={searchOpen}
            >
              <Search size={15} />
            </IconButton>
            <IconButton label={t("app.collapseSidebar")} onClick={onToggle}>
              <PanelLeftClose size={15} />
            </IconButton>
          </div>
        ) : null}
      </div>

      <div className="sidebar-scroll">
        <button
          type="button"
          className="new-chat-btn"
          onClick={onNewChat}
          title={t("sidebar.newChat")}
        >
          <SquarePen size={15} />
          {!collapsed ? <span>{t("sidebar.newChat")}</span> : null}
        </button>

        {!collapsed ? (
          <>
            {searchOpen || search ? (
              <div className="search-box sidebar-search">
                <Search size={13} />
                <input
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                  placeholder={t("sidebar.searchPlaceholder")}
                  aria-label={t("sidebar.searchChats")}
                  autoFocus
                />
              </div>
            ) : null}

            {chats.length === 0 ? (
              <div className="sidebar-empty">
                <div style={{ color: "var(--sidebar-title)", marginBottom: 3 }}>
                  {t("sidebar.noChats")}
                </div>
                {t("sidebar.noChatsHint")}
              </div>
            ) : filtered === 0 ? (
              <div className="sidebar-empty">{t("common.noResults")}</div>
            ) : (
              <>
                {projects.length > 0 ? (
                  <section
                    className="sidebar-section"
                    aria-label={t("sidebar.projects")}
                  >
                    <div className="sidebar-section-title">
                      {t("sidebar.projects")}
                    </div>
                    {projects.map((project) => (
                      <div className="project-group" key={project.folder}>
                        <div className="project-head" title={project.folder}>
                          <Folder size={14} />
                          <span>{basename(project.folder)}</span>
                        </div>
                        <div className="project-chats">
                          {project.chats.map(renderChat)}
                        </div>
                      </div>
                    ))}
                  </section>
                ) : null}

                {recents.length > 0 ? (
                  <section
                    className="sidebar-section"
                    aria-label={t("sidebar.recent")}
                  >
                    <div className="sidebar-section-title">
                      {t("sidebar.recent")}
                    </div>
                    <div className="recent-chats">
                      {recents.map(renderChat)}
                    </div>
                  </section>
                ) : null}
              </>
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
