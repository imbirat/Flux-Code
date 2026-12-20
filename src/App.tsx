import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { api, onAppEvent, pickFolder, pickSavePath, toCommandError } from "./lib/api";
import { I18nProvider, useHtmlLang, useI18n } from "./lib/i18n";
import { useOverlayOpen } from "./lib/overlay";
import { useToast } from "./lib/toast";
import { useChatTurns } from "./lib/turns";
import { useUpdater } from "./lib/updater";
import type {
  AppSettings,
  AskAnswer,
  AttachmentMeta,
  Bootstrap,
  ChatDetail,
  ChatSummary,
  ChatTurnSession,
  FilesChangedEvent,
  InlineImage,
  ModelChoice,
  ModelInfo,
  PanelTab,
  PermissionDecision,
  TodoItem,
} from "./lib/types";
import { X } from "lucide-react";
import { basename } from "./lib/utils";
import { BrandMark } from "./components/Brand";
import { ChatView } from "./components/ChatView";
import { CommandPalette, type PaletteAction } from "./components/CommandPalette";
import { Composer, type ComposerHandle } from "./components/Composer";
import { RightPanel } from "./components/RightPanel";
import { Settings, type SettingsSection } from "./components/Settings";
import { Sidebar } from "./components/Sidebar";
import { Button, Spinner } from "./components/ui";

type BootState =
  | { status: "loading" }
  | { status: "error"; message: string; detail: string | null }
  | { status: "ready"; boot: Bootstrap };

type StartTurnOptions = {
  choice?: ModelChoice | null;
  attachments?: AttachmentMeta[];
  images?: InlineImage[];
  planMode?: boolean;
};

type PendingBuild = {
  chatId: string;
  text: string;
  choice: ModelChoice | null;
};

function modelKey(providerId: string, modelId: string) {
  return `${providerId}:${modelId}`;
}

function modelEnabled(model: ModelInfo, settings: AppSettings) {
  const enabled = settings.enabledModels[model.providerId];
  return !enabled || enabled.includes(model.id);
}

function effortFor(model: ModelInfo, settings: AppSettings) {
  const saved = settings.effortByModel[modelKey(model.providerId, model.id)];
  if (saved && model.effortLevels.includes(saved)) return saved;
  if (model.effortLevels.includes("medium")) return "medium";
  return model.effortLevels[0] ?? "medium";
}

function choiceForModel(model: ModelInfo, settings: AppSettings): ModelChoice {
  return {
    providerId: model.providerId,
    modelId: model.id,
    effort: effortFor(model, settings),
  };
}

function firstEnabledChoice(
  models: ModelInfo[],
  settings: AppSettings,
): ModelChoice | null {
  const model = models.find((item) => modelEnabled(item, settings));
  return model ? choiceForModel(model, settings) : null;
}

function sameModel(choice: ModelChoice, model: ModelInfo) {
  return choice.providerId === model.providerId && choice.modelId === model.id;
}

export function App() {
  const [state, setState] = useState<BootState>({ status: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let alive = true;
    setState({ status: "loading" });
    api
      .bootstrap()
      .then((boot) => {
        if (alive) setState({ status: "ready", boot });
      })
      .catch((error: unknown) => {
        if (!alive) return;
        const parsed = toCommandError(error);
        setState({
          status: "error",
          message: parsed.message,
          detail: parsed.detail ?? null,
        });
      });
    return () => {
      alive = false;
    };
  }, [attempt]);

  return (
    <I18nProvider language="default">
      {state.status === "ready" ? (
        <Workspace bootstrap={state.boot} />
      ) : state.status === "error" ? (
        <FatalScreen
          message={state.message}
          detail={state.detail}
          onRetry={() => setAttempt((value) => value + 1)}
        />
      ) : (
        <BootScreen />
      )}
    </I18nProvider>
  );
}

function BootScreen() {
  const { t } = useI18n();
  return (
    <div className="fatal-screen">
      <div className="fatal-inner">
        <BrandMark size={42} />
        <h1>{t("app.name")}</h1>
        <p>{t("common.loading")}</p>
        <div className="boot-spin">
          <Spinner size={17} />
        </div>
      </div>
    </div>
  );
}

function FatalScreen({
  message,
  detail,
  onRetry,
}: {
  message: string;
  detail: string | null;
  onRetry: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="fatal-screen">
      <div className="fatal-inner">
        <BrandMark size={42} />
        <h1>{t("errors.startFailed")}</h1>
        <p>{message}</p>
        {detail ? <p className="fatal-detail">{detail}</p> : null}
        <div className="fatal-actions">
          <Button variant="secondary" onClick={onRetry}>
            {t("common.retry")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function Workspace({ bootstrap }: { bootstrap: Bootstrap }) {
  const [settings, setSettings] = useState(bootstrap.settings);
  useHtmlLang(settings.language);

  return (
    <I18nProvider language={settings.language}>
      <WorkspaceApp
        bootstrap={bootstrap}
        settings={settings}
        setSettings={setSettings}
      />
    </I18nProvider>
  );
}

function WorkspaceApp({
  bootstrap,
  settings,
  setSettings,
}: {
  bootstrap: Bootstrap;
  settings: AppSettings;
  setSettings: Dispatch<SetStateAction<AppSettings>>;
}) {
  const { t } = useI18n();
  const { notify } = useToast();

  const initialId = useMemo(() => {
    const id = bootstrap.settings.lastChatId;
    return id && bootstrap.chats.some((chat) => chat.id === id) ? id : null;
  }, [bootstrap]);

  const initialChoice = useMemo(
    () => firstEnabledChoice(bootstrap.models, bootstrap.settings),
    [bootstrap],
  );

  const [chats, setChats] = useState<ChatSummary[]>(bootstrap.chats);
  const [providers, setProviders] = useState(bootstrap.providers);
  const [models, setModels] = useState<ModelInfo[]>(bootstrap.models);
  const [activeId, setActiveId] = useState<string | null>(initialId);
  const [detail, setDetail] = useState<ChatDetail | null>(null);
  const [draftFolder, setDraftFolder] = useState<string | null>(null);
  const [draftPlanMode, setDraftPlanMode] = useState(settings.planMode);
  const [choice, setChoice] = useState<ModelChoice | null>(initialChoice);
  const [composerReset, setComposerReset] = useState(0);
  const [firstRunNotice, setFirstRunNotice] = useState(
    bootstrap.documentsProjectCreated,
  );
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsSection, setSettingsSection] =
    useState<SettingsSection>("general");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [fluxRequest, setFluxRequest] = useState(0);
  const [browserNavigation, setBrowserNavigation] = useState<{
    url: string;
    token: number;
  } | null>(null);
  const [browserReloadToken, setBrowserReloadToken] = useState(0);
  const [pendingBuild, setPendingBuild] = useState<PendingBuild | null>(null);

  const composerRef = useRef<ComposerHandle>(null);
  const settingsRef = useRef(settings);
  const modelsRef = useRef(models);
  const activeIdRef = useRef<string | null>(activeId);
  const detailRef = useRef<ChatDetail | null>(detail);
  const choiceRef = useRef<ModelChoice | null>(choice);
  const draftFolderRef = useRef<string | null>(draftFolder);
  const draftPlanModeRef = useRef(draftPlanMode);
  const sessionsRef = useRef<Record<string, ChatTurnSession>>({});
  const clearTurnRef = useRef<((chatId: string) => void) | null>(null);
  const detailCacheRef = useRef(new Map<string, ChatDetail>());
  const ensurePromiseRef = useRef<Promise<string> | null>(null);
  const todoAutoOpenedRef = useRef(new Set<string>());
  const browserTokenRef = useRef(0);
  const reloadTimerRef = useRef<number | null>(null);
  const saveTimerRef = useRef<number | null>(null);
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());
  const didInitRef = useRef(false);

  settingsRef.current = settings;
  modelsRef.current = models;
  activeIdRef.current = activeId;
  detailRef.current = detail;
  choiceRef.current = choice;
  draftFolderRef.current = draftFolder;
  draftPlanModeRef.current = draftPlanMode;

  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      const theme =
        settings.theme === "light"
          ? "light"
          : settings.theme === "dark"
            ? "dark"
            : media.matches
              ? "light"
              : "dark";
      document.documentElement.dataset.theme = theme;
    };
    apply();
    if (settings.theme !== "system") return;
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [settings.theme]);

  useEffect(() => {
    document.documentElement.dataset.accent = settings.accent;
  }, [settings.accent]);

  const applySettings = useCallback(
    (patch: Partial<AppSettings>) => {
      const next = { ...settingsRef.current, ...patch };
      settingsRef.current = next;
      setSettings(next);
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
      }
      saveTimerRef.current = window.setTimeout(() => {
        saveTimerRef.current = null;
        saveChainRef.current = saveChainRef.current
          .catch(() => undefined)
          .then(() => api.saveSettings(next))
          .then(() => undefined)
          .catch((error: unknown) => {
            notify(toCommandError(error).message, "error");
          });
      }, 240);
    },
    [notify, setSettings],
  );

  const syncBackendSettings = useCallback(async () => {
    try {
      const fresh = await api.getSettings();
      const current = settingsRef.current;
      const next: AppSettings = {
        ...current,
        recentFolders: fresh.recentFolders,
        enabledModels: fresh.enabledModels,
        modelEffortOverrides: fresh.modelEffortOverrides,
        lastBrowserUrl: fresh.lastBrowserUrl,
      };
      settingsRef.current = next;
      setSettings(next);
    } catch {
      // Backend-managed fields stay as they are.
    }
  }, [setSettings]);

  const syncChoice = useCallback((chat: ChatDetail) => {
    const available = modelsRef.current;
    if (chat.provider && chat.model) {
      const model =
        available.find(
          (item) =>
            item.providerId === chat.provider && item.id === chat.model,
        ) ?? null;
      const effort =
        chat.effort && (!model || model.effortLevels.includes(chat.effort))
          ? chat.effort
          : model
            ? effortFor(model, settingsRef.current)
            : "medium";
      const next = {
        providerId: chat.provider,
        modelId: chat.model,
        effort,
      };
      choiceRef.current = next;
      setChoice(next);
      return;
    }
    const current = choiceRef.current;
    if (current && available.some((item) => sameModel(current, item))) {
      setChoice(current);
      return;
    }
    const fallback = firstEnabledChoice(available, settingsRef.current);
    choiceRef.current = fallback;
    setChoice(fallback);
  }, []);

  const patchChat = useCallback(
    (chatId: string, update: (chat: ChatDetail) => ChatDetail) => {
      const cached = detailCacheRef.current.get(chatId);
      if (cached) detailCacheRef.current.set(chatId, update(cached));
      if (activeIdRef.current === chatId) {
        setDetail((current) => (current ? update(current) : current));
      }
    },
    [],
  );

  const reloadChatDetail = useCallback(
    async (chatId: string) => {
      const next = await api.getChat(chatId);
      detailCacheRef.current.set(chatId, next);
      if (activeIdRef.current === chatId) {
        setDetail(next);
        syncChoice(next);
      }
      return next;
    },
    [syncChoice],
  );

  const refreshChats = useCallback(async () => {
    try {
      setChats(await api.listChats());
    } catch {
      // Keep the list we already have.
    }
  }, []);

  const newChat = useCallback(
    (keepFolder = false) => {
      const previousId = activeIdRef.current;
      if (previousId && detailRef.current) {
        detailCacheRef.current.set(previousId, detailRef.current);
      }
      const folder = keepFolder ? (detailRef.current?.folder ?? null) : null;
      activeIdRef.current = null;
      setActiveId(null);
      setDetail(null);
      draftFolderRef.current = folder;
      setDraftFolder(folder);
      const plan = settingsRef.current.planMode;
      draftPlanModeRef.current = plan;
      setDraftPlanMode(plan);
      setComposerReset((value) => value + 1);
      if (settingsRef.current.lastChatId !== null) {
        applySettings({ lastChatId: null });
      }
    },
    [applySettings],
  );

  const loadChat = useCallback(
    async (chatId: string) => {
      const cached = detailCacheRef.current.get(chatId) ?? null;
      if (cached) {
        if (activeIdRef.current === chatId) {
          setDetail(cached);
          syncChoice(cached);
        }
      }
      if (cached && sessionsRef.current[chatId]?.sending) return;
      try {
        const next = await api.getChat(chatId);
        detailCacheRef.current.set(chatId, next);
        if (activeIdRef.current === chatId) {
          setDetail(next);
          syncChoice(next);
        }
      } catch (error) {
        if (activeIdRef.current !== chatId) return;
        notify(toCommandError(error).message, "error");
        if (!cached) {
          setChats((current) => current.filter((chat) => chat.id !== chatId));
          newChat();
        }
      }
    },
    [newChat, notify, syncChoice],
  );

  const choiceForChat = useCallback((chatId: string) => {
    const chat = detailCacheRef.current.get(chatId);
    const available = modelsRef.current;
    if (chat?.provider && chat.model) {
      const model =
        available.find(
          (item) =>
            item.providerId === chat.provider && item.id === chat.model,
        ) ?? null;
      if (model) {
        const effort =
          chat.effort && model.effortLevels.includes(chat.effort)
            ? chat.effort
            : effortFor(model, settingsRef.current);
        return {
          providerId: chat.provider,
          modelId: chat.model,
          effort,
        };
      }
    }
    const current = choiceRef.current;
    if (current && available.some((item) => sameModel(current, item))) {
      return current;
    }
    return firstEnabledChoice(available, settingsRef.current);
  }, []);

  const { sessions, start: startTurn, stop: stopTurn, replyPermission, replyAsk, clear: clearTurn } =
    useChatTurns({
      onEvent: (chatId, event) => {
        if (event.type === "todo") {
          patchChat(chatId, (chat) => ({ ...chat, todos: event.items }));
          if (
            activeIdRef.current === chatId &&
            !todoAutoOpenedRef.current.has(chatId)
          ) {
            todoAutoOpenedRef.current.add(chatId);
            applySettings({ rightPanelOpen: true, rightPanelTab: "todo" });
          }
        } else if (event.type === "change") {
          patchChat(chatId, (chat) => {
            const exists = chat.changes.some(
              (item) => item.id === event.change.id,
            );
            return {
              ...chat,
              changes: exists
                ? chat.changes.map((item) =>
                    item.id === event.change.id ? event.change : item,
                  )
                : [...chat.changes, event.change],
            };
          });
        }
      },
      onDone: (chatId) => {
        void (async () => {
          try {
            await reloadChatDetail(chatId);
          } catch (error) {
            if (activeIdRef.current === chatId) {
              notify(toCommandError(error).message, "error");
            }
          } finally {
            clearTurnRef.current?.(chatId);
            void refreshChats();
          }
        })();
      },
      onFailed: (chatId, message) => {
        if (activeIdRef.current === chatId) notify(message, "error");
      },
    });

  sessionsRef.current = sessions;
  clearTurnRef.current = clearTurn;

  const startTurnForChat = useCallback(
    (chatId: string, text: string, options?: StartTurnOptions) => {
      const selected = options?.choice ?? choiceForChat(chatId);
      if (!selected) {
        notify(t("errors.noModel"), "error");
        return false;
      }
      const cached = detailCacheRef.current.get(chatId);
      const planMode =
        options?.planMode ??
        cached?.planMode ??
        settingsRef.current.planMode;
      patchChat(chatId, (chat) => ({
        ...chat,
        provider: selected.providerId,
        model: selected.modelId,
        effort: selected.effort,
        planMode,
      }));
      startTurn({
        chatId,
        text,
        attachments: options?.attachments ?? [],
        images: options?.images ?? [],
        provider: selected.providerId,
        model: selected.modelId,
        effort: selected.effort,
        permissionMode: settingsRef.current.permissionMode,
        planMode,
      });
      return true;
    },
    [choiceForChat, notify, patchChat, startTurn, t],
  );

  const ensureChat = useCallback(async () => {
    const existing = activeIdRef.current;
    if (existing) return existing;
    if (ensurePromiseRef.current) return ensurePromiseRef.current;
    const promise = (async () => {
      const summary = await api.createChat(draftFolderRef.current);
      let created: ChatDetail;
      try {
        created = await api.getChat(summary.id);
      } catch {
        created = {
          ...summary,
          messages: [],
          todos: [],
          changes: [],
          lastUsage: null,
          fluxMdLoaded: false,
        };
      }
      const selected = choiceRef.current;
      const plan = draftPlanModeRef.current;
      const chat: ChatDetail = {
        ...created,
        planMode: plan,
        provider: selected?.providerId ?? created.provider,
        model: selected?.modelId ?? created.model,
        effort: selected?.effort ?? created.effort,
      };
      const entry: ChatSummary = {
        id: chat.id,
        title: chat.title,
        folder: chat.folder,
        provider: chat.provider,
        model: chat.model,
        effort: chat.effort,
        planMode: chat.planMode,
        createdAt: chat.createdAt,
        updatedAt: chat.updatedAt,
      };
      detailCacheRef.current.set(chat.id, chat);
      setChats((current) => [
        entry,
        ...current.filter((item) => item.id !== chat.id),
      ]);
      activeIdRef.current = chat.id;
      setActiveId(chat.id);
      setDetail(chat);
      draftFolderRef.current = null;
      setDraftFolder(null);
      applySettings({ lastChatId: chat.id });
      void api
        .setChatOptions(chat.id, { planMode: plan })
        .catch(() => undefined);
      void syncBackendSettings();
      return chat.id;
    })();
    ensurePromiseRef.current = promise;
    try {
      return await promise;
    } finally {
      if (ensurePromiseRef.current === promise) ensurePromiseRef.current = null;
    }
  }, [applySettings, syncBackendSettings]);

  const handleSend = useCallback(
    async (
      text: string,
      attachments: AttachmentMeta[],
      images: InlineImage[],
    ) => {
      const selected = choiceRef.current;
      if (!selected) throw new Error(t("errors.noModel"));
      let chatId = activeIdRef.current;
      if (!chatId) chatId = await ensureChat();
      startTurnForChat(chatId, text, { choice: selected, attachments, images });
    },
    [ensureChat, startTurnForChat, t],
  );

  const selectChat = useCallback(
    (chatId: string) => {
      if (!chatId || chatId === activeIdRef.current) return;
      const previousId = activeIdRef.current;
      if (previousId && detailRef.current) {
        detailCacheRef.current.set(previousId, detailRef.current);
      }
      activeIdRef.current = chatId;
      setActiveId(chatId);
      const cached = detailCacheRef.current.get(chatId) ?? null;
      setDetail(cached);
      if (cached) syncChoice(cached);
      setComposerReset((value) => value + 1);
      applySettings({ lastChatId: chatId });
      void loadChat(chatId);
    },
    [applySettings, loadChat, syncChoice],
  );

  const refreshChatMeta = useCallback(async (chatId: string) => {
    try {
      const next = await api.getChat(chatId);
      if (sessionsRef.current[chatId]) {
        const base =
          detailCacheRef.current.get(chatId) ??
          (activeIdRef.current === chatId ? detailRef.current : null);
        if (base) {
          detailCacheRef.current.set(chatId, {
            ...base,
            changes: next.changes,
            todos: next.todos,
          });
        }
        if (activeIdRef.current === chatId) {
          setDetail((current) =>
            current
              ? { ...current, changes: next.changes, todos: next.todos }
              : next,
          );
        }
        return;
      }
      detailCacheRef.current.set(chatId, next);
      if (activeIdRef.current === chatId) setDetail(next);
    } catch {
      // The chat may have been deleted.
    }
  }, []);

  const refreshData = useCallback(async () => {
    try {
      const [nextProviders, nextModels] = await Promise.all([
        api.listProviders(),
        api.allModels(),
      ]);
      setProviders(nextProviders);
      setModels(nextModels);
      await syncBackendSettings();
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  }, [notify, syncBackendSettings]);

  const toggleSidebar = useCallback(() => {
    applySettings({
      sidebarCollapsed: !settingsRef.current.sidebarCollapsed,
    });
  }, [applySettings]);

  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);

  const openSettingsSection = useCallback((section: SettingsSection) => {
    setSettingsSection(section);
    setSettingsOpen(true);
  }, []);

  const closeSettings = useCallback(() => {
    setSettingsOpen(false);
  }, []);

  const openPanelTab = useCallback(
    async (tab: PanelTab) => {
      if (!activeIdRef.current) {
        try {
          await ensureChat();
        } catch (error) {
          notify(toCommandError(error).message, "error");
          return;
        }
      }
      applySettings({ rightPanelOpen: true, rightPanelTab: tab });
    },
    [applySettings, ensureChat, notify],
  );

  const togglePanel = useCallback(async () => {
    const visible =
      settingsRef.current.rightPanelOpen && !!activeIdRef.current;
    if (!visible) {
      if (!activeIdRef.current) {
        try {
          await ensureChat();
        } catch (error) {
          notify(toCommandError(error).message, "error");
          return;
        }
      }
      applySettings({ rightPanelOpen: true });
    } else {
      applySettings({ rightPanelOpen: false });
    }
  }, [applySettings, ensureChat, notify]);

  const closePanel = useCallback(() => {
    applySettings({ rightPanelOpen: false });
  }, [applySettings]);

  const chooseModel = useCallback(
    async (model: ModelInfo) => {
      const next = choiceForModel(model, settingsRef.current);
      choiceRef.current = next;
      setChoice(next);
      const chatId = activeIdRef.current;
      if (!chatId) return;
      patchChat(chatId, (chat) => ({
        ...chat,
        provider: model.providerId,
        model: model.id,
        effort: next.effort,
      }));
      try {
        await api.setChatOptions(chatId, {
          provider: model.providerId,
          model: model.id,
          effort: next.effort,
        });
      } catch (error) {
        notify(toCommandError(error).message, "error");
        void reloadChatDetail(chatId).catch(() => undefined);
      }
    },
    [notify, patchChat, reloadChatDetail],
  );

  const setEffort = useCallback(
    async (effort: string) => {
      const current = choiceRef.current;
      if (!current) return;
      const next = { ...current, effort };
      choiceRef.current = next;
      setChoice(next);
      applySettings({
        effortByModel: {
          ...settingsRef.current.effortByModel,
          [modelKey(current.providerId, current.modelId)]: effort,
        },
      });
      const chatId = activeIdRef.current;
      if (!chatId) return;
      patchChat(chatId, (chat) => ({ ...chat, effort }));
      try {
        await api.setChatOptions(chatId, {
          provider: current.providerId,
          model: current.modelId,
          effort,
        });
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [applySettings, notify, patchChat],
  );

  const togglePlan = useCallback(() => {
    const chatId = activeIdRef.current;
    if (!chatId) {
      setDraftPlanMode((current) => {
        const next = !current;
        draftPlanModeRef.current = next;
        return next;
      });
      return;
    }
    const chat = detailCacheRef.current.get(chatId);
    const next = !(chat?.planMode ?? false);
    patchChat(chatId, (value) => ({ ...value, planMode: next }));
    void api.setChatOptions(chatId, { planMode: next }).catch((error) => {
      notify(toCommandError(error).message, "error");
      void reloadChatDetail(chatId).catch(() => undefined);
    });
  }, [notify, patchChat, reloadChatDetail]);

  const rememberLocalFolder = useCallback(
    (path: string) => {
      const recent = settingsRef.current.recentFolders.filter(
        (item) => item !== path,
      );
      applySettings({ recentFolders: [path, ...recent].slice(0, 8) });
    },
    [applySettings],
  );

  const chooseFolder = useCallback(
    async (path: string | null) => {
      const chatId = activeIdRef.current;
      if (!chatId) {
        draftFolderRef.current = path;
        setDraftFolder(path);
        if (path) rememberLocalFolder(path);
        notify(t("toasts.folderChanged"), "success");
        return;
      }
      try {
        const next = await api.setChatFolder(chatId, path);
        detailCacheRef.current.set(chatId, next);
        if (activeIdRef.current === chatId) setDetail(next);
        notify(t("toasts.folderChanged"), "success");
        void syncBackendSettings();
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [notify, rememberLocalFolder, syncBackendSettings, t],
  );

  const pickWorkingFolder = useCallback(async () => {
    try {
      const path = await pickFolder(t("chat.folderPickerTitle"));
      if (path) await chooseFolder(path);
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  }, [chooseFolder, notify, t]);

  const exportChat = useCallback(
    async (chatId?: string) => {
      const id = chatId ?? activeIdRef.current;
      if (!id) {
        notify(t("errors.noChat"), "error");
        return;
      }
      try {
        const exported = await api.exportChat(id);
        const path = await pickSavePath(t("chat.export"), exported.suggestedName);
        if (!path) return;
        await api.exportChat(id, path);
        notify(t("toasts.exportReady"), "success");
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [notify, t],
  );

  const renameChat = useCallback(
    async (chatId: string, title: string) => {
      try {
        await api.renameChat(chatId, title);
        setChats((current) =>
          current.map((chat) =>
            chat.id === chatId ? { ...chat, title } : chat,
          ),
        );
        patchChat(chatId, (chat) => ({ ...chat, title }));
        notify(t("toasts.chatRenamed"), "success");
        void refreshChats();
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [notify, patchChat, refreshChats, t],
  );

  const deleteChat = useCallback(
    async (chatId: string) => {
      try {
        await api.deleteChat(chatId);
        setChats((current) => current.filter((chat) => chat.id !== chatId));
        detailCacheRef.current.delete(chatId);
        todoAutoOpenedRef.current.delete(chatId);
        clearTurnRef.current?.(chatId);
        if (activeIdRef.current === chatId) {
          detailRef.current = null;
          setDetail(null);
          newChat();
        } else if (settingsRef.current.lastChatId === chatId) {
          applySettings({ lastChatId: null });
        }
        notify(t("toasts.chatDeleted"), "success");
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [applySettings, newChat, notify, t],
  );

  const deleteAllChats = useCallback(async () => {
    try {
      await api.deleteAllChats();
      for (const chatId of Object.keys(sessionsRef.current)) {
        clearTurnRef.current?.(chatId);
      }
      setChats([]);
      detailCacheRef.current.clear();
      todoAutoOpenedRef.current.clear();
      setPendingBuild(null);
      detailRef.current = null;
      setDetail(null);
      newChat();
      notify(t("toasts.allChatsDeleted"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  }, [newChat, notify, t]);

  const stopCurrent = useCallback(async () => {
    const chatId = activeIdRef.current;
    if (!chatId) return;
    if (pendingBuild?.chatId === chatId) setPendingBuild(null);
    try {
      await stopTurn(chatId);
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  }, [notify, pendingBuild, stopTurn]);

  const compactCurrent = useCallback(async () => {
    const chatId = activeIdRef.current;
    if (!chatId) {
      notify(t("errors.noChat"), "error");
      return;
    }
    if (sessionsRef.current[chatId]?.sending) {
      notify(t("errors.turnRunning"), "error");
      return;
    }
    const selected = choiceRef.current;
    if (!selected) {
      notify(t("errors.noModel"), "error");
      return;
    }
    notify(t("chat.compacting"));
    try {
      await api.compactChat(chatId, selected.providerId, selected.modelId);
      notify(t("toasts.compacted"), "success");
      await reloadChatDetail(chatId);
      void refreshChats();
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  }, [notify, refreshChats, reloadChatDetail, t]);

  const restoreTurn = useCallback(
    async (turnId: string) => {
      const chatId = activeIdRef.current;
      if (!chatId) return;
      if (sessionsRef.current[chatId]?.sending) {
        notify(t("errors.turnRunning"), "error");
        return;
      }
      try {
        const result = await api.restoreTurn(chatId, turnId);
        if (result.restored > 0) {
          notify(
            t("chat.restoreComplete", { count: result.restored }),
            "success",
          );
        }
        if (result.skipped.length > 0) {
          notify(
            t("chat.restoreSkipped", { count: result.skipped.length }),
            "error",
          );
        }
        await reloadChatDetail(chatId);
      } catch (error) {
        notify(toCommandError(error).message, "error");
      }
    },
    [notify, reloadChatDetail, t],
  );

  const handlePlanApproved = useCallback(
    (todos: TodoItem[]) => {
      const chatId = activeIdRef.current;
      if (!chatId) return;
      patchChat(chatId, (chat) => ({ ...chat, planMode: false, todos }));
      applySettings({ rightPanelOpen: true, rightPanelTab: "todo" });
      notify(t("toasts.planApproved"), "success");
      const text = t("chat.planGo");
      const buildChoice = choiceForChat(chatId);
      if (sessionsRef.current[chatId]?.sending) {
        setPendingBuild({ chatId, text, choice: buildChoice });
      } else {
        startTurnForChat(chatId, text, {
          choice: buildChoice,
          planMode: false,
        });
      }
    },
    [choiceForChat, notify, patchChat, startTurnForChat, t, applySettings],
  );

  useEffect(() => {
    if (!pendingBuild) return;
    if (sessions[pendingBuild.chatId]?.sending) return;
    const timer = window.setTimeout(() => {
      setPendingBuild((current) =>
        current === pendingBuild ? null : current,
      );
      startTurnForChat(pendingBuild.chatId, pendingBuild.text, {
        choice: pendingBuild.choice,
        planMode: false,
      });
    }, 500);
    return () => window.clearTimeout(timer);
  }, [pendingBuild, sessions, startTurnForChat]);

  const replyPermissionCurrent = useCallback(
    async (decision: PermissionDecision, reason?: string) => {
      const chatId = activeIdRef.current;
      const request = chatId
        ? sessionsRef.current[chatId]?.draft.permission
        : null;
      if (!chatId || !request) {
        throw new Error(t("permission.expired"));
      }
      await replyPermission(chatId, request.requestId, decision, reason);
    },
    [replyPermission, t],
  );

  const replyAskCurrent = useCallback(
    async (answers: AskAnswer[]) => {
      const chatId = activeIdRef.current;
      const request = chatId
        ? sessionsRef.current[chatId]?.draft.ask
        : null;
      if (!chatId || !request) {
        throw new Error(t("ask.expired"));
      }
      await replyAsk(chatId, request.requestId, answers);
    },
    [replyAsk, t],
  );

  const handleCommand = useCallback(
    (name: string) => {
      if (name === "new") newChat();
      else if (name === "clear") newChat(true);
      else if (name === "compact") void compactCurrent();
      else if (name === "plan") togglePlan();
      else if (name === "init") setFluxRequest((value) => value + 1);
      else if (name === "settings") openSettings();
      else if (name === "export") void exportChat();
    },
    [compactCurrent, exportChat, newChat, openSettings, togglePlan],
  );

  const handlePaletteAction = useCallback(
    (action: PaletteAction) => {
      if (typeof action === "object") {
        if ("openChat" in action) {
          selectChat(action.openChat);
        } else if ("selectModel" in action) {
          const [providerId, modelId] = action.selectModel.split("\n");
          const model =
            modelsRef.current.find(
              (item) =>
                item.providerId === providerId && item.id === modelId,
            ) ?? null;
          if (model) void chooseModel(model);
          else notify(t("errors.noModel"), "error");
        }
        return;
      }
      switch (action) {
        case "newChat":
          newChat();
          break;
        case "toggleSidebar":
          toggleSidebar();
          break;
        case "togglePanel":
          void togglePanel();
          break;
        case "focusComposer":
          composerRef.current?.focus();
          break;
        case "openSettings":
          openSettings();
          break;
        case "exportChat":
          void exportChat();
          break;
        case "planMode":
          togglePlan();
          break;
        case "permissions":
          // Full access always requires the explicit confirmation dialog in
          // the composer, so the palette only cycles safe profiles.
          applySettings({
            permissionMode:
              settingsRef.current.permissionMode === "ask" ? "approve" : "ask",
          });
          break;
        case "compact":
          void compactCurrent();
          break;
        case "fluxMd":
          setFluxRequest((value) => value + 1);
          break;
        case "browser":
          void openPanelTab("browser");
          break;
        case "terminal":
          void openPanelTab("terminal");
          break;
        case "theme": {
          const resolved =
            settingsRef.current.theme === "light"
              ? "light"
              : settingsRef.current.theme === "dark"
                ? "dark"
                : window.matchMedia("(prefers-color-scheme: light)").matches
                  ? "light"
                  : "dark";
          applySettings({ theme: resolved === "dark" ? "light" : "dark" });
          break;
        }
      }
    },
    [
      applySettings,
      chooseModel,
      compactCurrent,
      exportChat,
      newChat,
      notify,
      openPanelTab,
      openSettingsSection,
      selectChat,
      t,
      togglePanel,
      togglePlan,
      toggleSidebar,
    ],
  );

  const overlayOpen = useOverlayOpen();
  const isBusy = useCallback(async () => {
    if (
      Object.values(sessionsRef.current).some((session) => session.sending)
    ) {
      return true;
    }
    try {
      return await api.hasActiveWork();
    } catch {
      return true;
    }
  }, []);
  const updater = useUpdater({
    app: bootstrap.app,
    autoUpdate: settings.autoUpdate,
    isBusy,
  });
  const updateAvailable =
    updater.configured &&
    ["available", "downloading", "ready", "installing"].includes(
      updater.state.phase,
    );

  const installUpdate = useCallback(async () => {
    const busy = Object.values(sessionsRef.current).some(
      (session) => session.sending,
    );
    if (busy) {
      notify(t("errors.turnRunning"), "error");
      return;
    }
    await updater.install();
  }, [notify, t, updater.install]);

  useEffect(() => {
    if (didInitRef.current) return;
    didInitRef.current = true;
    const id = activeIdRef.current;
    if (id) {
      void loadChat(id);
    } else if (settingsRef.current.lastChatId !== null) {
      applySettings({ lastChatId: null });
    }
  }, [applySettings, loadChat]);

  useEffect(() => {
    const unlisteners: Promise<() => void>[] = [
      onAppEvent<FilesChangedEvent>("changes-updated", (payload) => {
        if (payload.chatId === activeIdRef.current) {
          void refreshChatMeta(payload.chatId);
        }
      }),
      onAppEvent<FilesChangedEvent>("file-changed", (payload) => {
        if (payload.chatId !== activeIdRef.current) return;
        if (reloadTimerRef.current !== null) {
          window.clearTimeout(reloadTimerRef.current);
        }
        reloadTimerRef.current = window.setTimeout(() => {
          reloadTimerRef.current = null;
          setBrowserReloadToken((value) => value + 1);
        }, 450);
      }),
      onAppEvent<{ url: string }>("browser-auto-open", (payload) => {
        browserTokenRef.current += 1;
        setBrowserNavigation({
          url: payload.url,
          token: browserTokenRef.current,
        });
        applySettings({ rightPanelOpen: true, rightPanelTab: "browser" });
      }),
      onAppEvent<{ providerId: string }>("provider-models-updated", () => {
        void refreshData();
      }),
    ];
    let alive = true;
    const cleanup: (() => void)[] = [];
    for (const pending of unlisteners) {
      void pending.then((unlisten) => {
        if (alive) cleanup.push(unlisten);
        else unlisten();
      });
    }
    return () => {
      alive = false;
      for (const unlisten of cleanup) unlisten();
      if (reloadTimerRef.current !== null) {
        window.clearTimeout(reloadTimerRef.current);
        reloadTimerRef.current = null;
      }
    };
  }, [applySettings, refreshChatMeta, refreshData]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      if (modifier && key === "k") {
        event.preventDefault();
        if (settingsOpen) return;
        setPaletteOpen((value) => !value);
        return;
      }
      if (settingsOpen) {
        if (event.key === "Escape" && !overlayOpen) {
          event.preventDefault();
          closeSettings();
        }
        return;
      }
      if (modifier && key === ",") {
        event.preventDefault();
        openSettings();
        return;
      }
      if (modifier && event.shiftKey && key === "m") {
        event.preventDefault();
        composerRef.current?.openModels();
        return;
      }
      if (modifier && event.shiftKey && key === "b") {
        event.preventDefault();
        void togglePanel();
        return;
      }
      if (modifier && !event.shiftKey && key === "b") {
        event.preventDefault();
        toggleSidebar();
        return;
      }
      if (modifier && !event.shiftKey && key === "n") {
        event.preventDefault();
        newChat();
        return;
      }
      if (modifier && key === "j") {
        event.preventDefault();
        composerRef.current?.focus();
        return;
      }
      if (event.key === "Escape" && paletteOpen) {
        event.preventDefault();
        setPaletteOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    closeSettings,
    newChat,
    openSettings,
    overlayOpen,
    paletteOpen,
    settingsOpen,
    togglePanel,
    toggleSidebar,
  ]);

  useEffect(() => {
    return () => {
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
      }
    };
  }, []);

  const enabledModels = useMemo(
    () => models.filter((model) => modelEnabled(model, settings)),
    [models, settings],
  );

  const composerModels = useMemo(() => {
    if (!choice) return enabledModels;
    const selected = models.find((model) => sameModel(choice, model));
    if (!selected) return enabledModels;
    return enabledModels.some((model) => sameModel(choice, model))
      ? enabledModels
      : [...enabledModels, selected];
  }, [choice, enabledModels, models]);

  useEffect(() => {
    if (choice) {
      const exists = models.some((model) => sameModel(choice, model));
      if (!exists) {
        const fallback = composerModels[0] ?? null;
        const next = fallback
          ? choiceForModel(fallback, settingsRef.current)
          : null;
        choiceRef.current = next;
        setChoice(next);
      }
      return;
    }
    const fallback = composerModels[0] ?? null;
    if (!fallback) return;
    const next = choiceForModel(fallback, settingsRef.current);
    choiceRef.current = next;
    setChoice(next);
  }, [choice, composerModels, models]);

  const draftChat = useMemo<ChatDetail>(
    () => ({
      id: "",
      title: t("chat.newChat"),
      folder: draftFolder,
      provider: choice?.providerId ?? null,
      model: choice?.modelId ?? null,
      effort: choice?.effort ?? null,
      planMode: draftPlanMode,
      createdAt: 0,
      updatedAt: 0,
      messages: [],
      todos: [],
      changes: [],
      lastUsage: null,
      fluxMdLoaded: false,
    }),
    [choice, draftFolder, draftPlanMode, t],
  );

  const currentChat = activeId ? detail : draftChat;
  const currentFolder = currentChat?.folder ?? bootstrap.defaultFolder;
  const currentFolderLabel = currentChat?.folder
    ? basename(currentChat.folder)
    : t("chat.defaultFolder");
  const activeSession = activeId ? sessions[activeId] : undefined;
  const panelVisible =
    settings.rightPanelOpen && !!activeId && !!currentChat;
  const browserSuspended = settingsOpen || paletteOpen || overlayOpen;

  return (
    <>
      <div className="app-shell">
        <Sidebar
          chats={chats}
          currentChatId={activeId}
          collapsed={settings.sidebarCollapsed}
          onToggle={toggleSidebar}
          onNewChat={() => newChat()}
          onSelectChat={selectChat}
          onRenameChat={renameChat}
          onDeleteChat={deleteChat}
          onExportChat={(chatId) => void exportChat(chatId)}
          onOpenSettings={openSettings}
          updateAvailable={updateAvailable}
        />

        <div className="main">
          {firstRunNotice && bootstrap.documentsProjectCreated ? (
            <div className="first-run-notice" role="status">
              <span>
                {t("chat.firstRunFolderCreated", {
                  path: bootstrap.documentsProject,
                })}
              </span>
              <button
                type="button"
                className="first-run-dismiss"
                aria-label={t("common.dismiss")}
                title={t("common.dismiss")}
                onClick={() => setFirstRunNotice(false)}
              >
                <X size={13} />
              </button>
            </div>
          ) : null}
          {activeId && !currentChat ? (
            <div className="chat-loading">
              <Spinner size={18} />
            </div>
          ) : currentChat ? (
            <>
              <ChatView
                chat={currentChat}
                session={activeSession}
                changes={currentChat.changes}
                permissionMode={settings.permissionMode}
                onPermissionReply={replyPermissionCurrent}
                onAskReply={replyAskCurrent}
                onRestoreTurn={restoreTurn}
                onPickFolder={() => void pickWorkingFolder()}
                onTogglePanel={() => void togglePanel()}
                panelOpen={panelVisible}
                onExport={() => void exportChat()}
                onSuggestion={(text) => composerRef.current?.insert(text)}
                hasModels={composerModels.length > 0}
                onOpenSettings={() => openSettingsSection("providers")}
                onPlanApproved={handlePlanApproved}
                onRevisePlan={() => composerRef.current?.focus()}
                onEnsureChat={ensureChat}
                fluxRequest={fluxRequest}
              />
              <Composer
                ref={composerRef}
                chatId={currentChat.id}
                resetToken={composerReset}
                folder={currentFolder}
                folderLabel={currentFolderLabel}
                recentFolders={settings.recentFolders}
                defaultFolder={bootstrap.defaultFolder}
                defaultFolderLabel={t("chat.defaultFolder")}
                models={composerModels}
                choice={choice}
                usage={activeSession?.draft.usage ?? currentChat.lastUsage}
                planMode={currentChat.planMode}
                permissionMode={settings.permissionMode}
                sending={!!activeSession?.sending}
                onSend={handleSend}
                onStop={() => void stopCurrent()}
                onSelectModel={(model) => void chooseModel(model)}
                onSetEffort={(effort) => void setEffort(effort)}
                onTogglePlan={togglePlan}
                onSetPermission={(mode) =>
                  applySettings({ permissionMode: mode })
                }
                onPickFolder={(path) => void chooseFolder(path)}
                onOpenSettings={() => openSettingsSection("providers")}
                onCommand={handleCommand}
              />
            </>
          ) : null}
        </div>

        {panelVisible && activeId && currentChat ? (
          <RightPanel
            chatId={activeId}
            folder={currentFolder}
            tab={settings.rightPanelTab}
            onTabChange={(tab) => applySettings({ rightPanelTab: tab })}
            todos={currentChat.todos}
            changes={currentChat.changes}
            browserNavigation={browserNavigation}
            browserReloadToken={browserReloadToken}
            initialBrowserUrl={settings.lastBrowserUrl}
            suspended={browserSuspended}
            onClose={closePanel}
            onChangeMutation={() => {
              if (activeIdRef.current) {
                void refreshChatMeta(activeIdRef.current);
              }
            }}
            onBrowserNavigationConsumed={(token) =>
              setBrowserNavigation((current) =>
                current && current.token === token ? null : current,
              )
            }
          />
        ) : null}
      </div>

      {settingsOpen ? (
        <Settings
          section={settingsSection}
          onSection={setSettingsSection}
          onClose={closeSettings}
          settings={settings}
          onSettings={applySettings}
          providers={providers}
          models={models}
          onDataChanged={refreshData}
          appInfo={bootstrap.app}
          appData={bootstrap.appData}
          defaultFolder={bootstrap.defaultFolder}
          updater={{
            configured: updater.configured,
            state: updater.state,
            checkNow: updater.checkNow,
            install: installUpdate,
          }}
          onDeleteAllChats={deleteAllChats}
        />
      ) : null}

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        onAction={handlePaletteAction}
        chats={chats}
        models={composerModels}
        currentChatId={activeId}
      />
    </>
  );
}
