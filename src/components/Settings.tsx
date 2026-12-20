import { useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  Check,
  CircleAlert,
  Cpu,
  Info,
  Languages,
  Loader2,
  MessageSquare,
  Plus,
  RefreshCw,
  Search,
  Settings as SettingsIcon,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { api, openExternal, toCommandError } from "../lib/api";
import { useI18n } from "../lib/i18n";
import { useToast } from "../lib/toast";
import type {
  AppInfo,
  AppSettings,
  Accent,
  Language,
  ModelInfo,
  ProviderInfo,
  SearchProviderInfo,
  Theme,
} from "../lib/types";
import { cn } from "../lib/utils";
import { BrandMark } from "./Brand";
import { Markdown } from "./Markdown";
import {
  Button,
  ConfirmDialog,
  Field,
  IconButton,
  Input,
  MenuItem,
  Modal,
  Popover,
  SectionLabel,
  Segmented,
  Switch,
} from "./ui";

export type SettingsSection =
  | "general"
  | "appearance"
  | "language"
  | "chats"
  | "providers"
  | "privacy"
  | "about";

export type UpdaterApi = {
  configured: boolean;
  state: {
    phase: string;
    version: string | null;
    notes: string | null;
    progress: number | null;
    error: string | null;
    errorCode?: "signature" | "network" | "busy" | "other" | null;
  };
  checkNow: () => Promise<void>;
  install: () => Promise<void>;
};

const KEY_SITES: Record<string, string> = {
  groq: "console.groq.com",
  google: "aistudio.google.com",
  anthropic: "console.anthropic.com",
  openai: "platform.openai.com",
  openrouter: "openrouter.ai",
  nvidia: "build.nvidia.com",
};

export function Settings({
  section,
  onSection,
  onClose,
  settings,
  onSettings,
  providers,
  models,
  onDataChanged,
  appInfo,
  appData,
  defaultFolder,
  updater,
  onDeleteAllChats,
}: {
  section: SettingsSection;
  onSection: (section: SettingsSection) => void;
  onClose: () => void;
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
  providers: ProviderInfo[];
  models: ModelInfo[];
  onDataChanged: () => Promise<void>;
  appInfo: AppInfo;
  appData: string;
  defaultFolder: string;
  updater: UpdaterApi;
  onDeleteAllChats: () => Promise<void>;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [keyModal, setKeyModal] = useState<ProviderInfo | null>(null);
  const [modelsModal, setModelsModal] = useState<ProviderInfo | null>(null);
  const [customModal, setCustomModal] = useState<
    { provider: ProviderInfo | null } | null
  >(null);
  const [removeKey, setRemoveKey] = useState<ProviderInfo | null>(null);
  const [removeCustom, setRemoveCustom] = useState<ProviderInfo | null>(null);
  const [confirmDeleteAll, setConfirmDeleteAll] = useState(false);
  const [search, setSearch] = useState("");
  const [searchProviders, setSearchProviders] = useState<SearchProviderInfo[]>(
    [],
  );
  const [searchKeyModal, setSearchKeyModal] =
    useState<SearchProviderInfo | null>(null);
  const [removeSearchKey, setRemoveSearchKey] =
    useState<SearchProviderInfo | null>(null);

  useEffect(() => {
    let alive = true;
    void api
      .getSearchProviders()
      .then((list) => {
        if (alive && Array.isArray(list)) setSearchProviders(list);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [providers, models]);

  const navItems: {
    id: SettingsSection;
    icon: typeof Info;
    label: string;
    description: string;
    group: "app" | "data";
  }[] = [
    {
      id: "general",
      icon: SlidersHorizontal,
      label: t("settings.navGeneral"),
      description: t("settings.generalSubtitle"),
      group: "app",
    },
    {
      id: "appearance",
      icon: SettingsIcon,
      label: t("settings.navAppearance"),
      description: t("settings.appearanceSubtitle"),
      group: "app",
    },
    {
      id: "language",
      icon: Languages,
      label: t("settings.navLanguage"),
      description: t("settings.languageSubtitle"),
      group: "app",
    },
    {
      id: "chats",
      icon: MessageSquare,
      label: t("settings.navChats"),
      description: t("settings.chatsSubtitle"),
      group: "app",
    },
    {
      id: "providers",
      icon: Cpu,
      label: t("settings.navProviders"),
      description: t("settings.providersSubtitle"),
      group: "app",
    },
    {
      id: "privacy",
      icon: ShieldCheck,
      label: t("settings.navPrivacy"),
      description: t("settings.privacySubtitle"),
      group: "data",
    },
    {
      id: "about",
      icon: Info,
      label: t("settings.navAbout"),
      description: t("settings.aboutSubtitle"),
      group: "data",
    },
  ];
  const query = search.trim().toLowerCase();
  const visibleItems = query
    ? navItems.filter(
        (item) =>
          item.label.toLowerCase().includes(query) ||
          item.description.toLowerCase().includes(query) ||
          item.id.includes(query),
      )
    : navItems;

  return (
    <div className="settings-view">
      <div className="settings-side">
        <button type="button" className="settings-back" onClick={onClose}>
          <ArrowLeft size={15} />
          <span>{t("settings.backToChat")}</span>
        </button>
        <div className="settings-search">
          <Search size={15} />
          <input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder={t("settings.searchPlaceholder")}
            aria-label={t("settings.searchPlaceholder")}
            spellCheck={false}
          />
        </div>
        <nav className="settings-nav" aria-label={t("settings.title")}>
          {visibleItems.length === 0 ? (
            <div className="settings-nav-empty" role="status">
              {t("settings.searchNoResults")}
            </div>
          ) : (
            (["app", "data"] as const).map((group) => {
              const items = visibleItems.filter((item) => item.group === group);
              if (items.length === 0) return null;
              return (
                <div className="settings-nav-group" key={group}>
                  <div className="settings-nav-heading">
                    {group === "app"
                      ? t("settings.navGroupApp")
                      : t("settings.navGroupData")}
                  </div>
                  {items.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className={cn(
                        "settings-nav-item",
                        section === item.id && "is-active",
                      )}
                      aria-current={section === item.id ? "page" : undefined}
                      onClick={() => onSection(item.id)}
                    >
                      <span className="menu-icon">
                        <item.icon size={16} />
                      </span>
                      {item.label}
                    </button>
                  ))}
                </div>
              );
            })
          )}
        </nav>
      </div>

      <div className="settings-main">
        <div className="settings-content">
          {section === "general" ? (
            <GeneralSection
              settings={settings}
              onSettings={onSettings}
              defaultFolder={defaultFolder}
            />
          ) : section === "appearance" ? (
            <AppearanceSection
              settings={settings}
              onSettings={onSettings}
            />
          ) : section === "language" ? (
            <LanguageSection settings={settings} onSettings={onSettings} />
          ) : section === "chats" ? (
            <ChatsSection
              appData={appData}
              onDeleteAll={() => setConfirmDeleteAll(true)}
            />
          ) : section === "providers" ? (
            <ProvidersSection
              providers={providers}
              models={models}
              searchProviders={searchProviders}
              onAddKey={setKeyModal}
              onSelectModels={setModelsModal}
              onAddCustom={() => setCustomModal({ provider: null })}
              onEditCustom={(provider) => setCustomModal({ provider })}
              onRemoveCustom={setRemoveCustom}
              onRemoveKey={setRemoveKey}
              onConnectSearch={setSearchKeyModal}
              onRemoveSearch={setRemoveSearchKey}
            />
          ) : section === "privacy" ? (
            <PrivacySection
              appData={appData}
              onDeleteAll={() => setConfirmDeleteAll(true)}
            />
          ) : (
            <AboutSection
              appInfo={appInfo}
              updater={updater}
              settings={settings}
              onSettings={onSettings}
            />
          )}
        </div>
      </div>

      {keyModal ? (
        <AddKeyModal
          provider={keyModal}
          onClose={() => setKeyModal(null)}
          onConnected={() => {
            setKeyModal(null);
            void onDataChanged();
          }}
        />
      ) : null}
      {searchKeyModal ? (
        <SearchKeyModal
          provider={searchKeyModal}
          onClose={() => setSearchKeyModal(null)}
          onConnected={() => {
            setSearchKeyModal(null);
            void onDataChanged();
          }}
        />
      ) : null}
      {modelsModal ? (
        <SelectModelsModal
          provider={modelsModal}
          models={models}
          settings={settings}
          onSettings={onSettings}
          onClose={() => setModelsModal(null)}
          onDataChanged={() => void onDataChanged()}
        />
      ) : null}
      {customModal ? (
        <CustomProviderModal
          provider={customModal.provider}
          onClose={() => setCustomModal(null)}
          onSaved={() => {
            setCustomModal(null);
            void onDataChanged();
          }}
        />
      ) : null}

      <ConfirmDialog
        open={!!removeKey}
        title={t("settings.removeKeyTitle")}
        body={t("settings.removeKeyBody")}
        confirmLabel={t("settings.removeKey")}
        cancelLabel={t("common.cancel")}
        danger
        onClose={() => setRemoveKey(null)}
        onConfirm={() => {
          if (!removeKey) return;
          void api
            .disconnectProvider(removeKey.id)
            .then(() => {
              notify(t("settings.keyRemoved"), "success");
              return onDataChanged();
            })
            .catch((error) => notify(toCommandError(error).message, "error"));
        }}
      />

      <ConfirmDialog
        open={!!removeSearchKey}
        title={t("settings.removeSearchKeyTitle")}
        body={t("settings.removeSearchKeyBody")}
        confirmLabel={t("settings.removeKey")}
        cancelLabel={t("common.cancel")}
        danger
        onClose={() => setRemoveSearchKey(null)}
        onConfirm={() => {
          if (!removeSearchKey) return;
          void api
            .disconnectSearchProvider(removeSearchKey.id)
            .then(() => {
              notify(t("settings.keyRemoved"), "success");
              return onDataChanged();
            })
            .catch((error) => notify(toCommandError(error).message, "error"));
        }}
      />

      <ConfirmDialog
        open={!!removeCustom}
        title={t("settings.removeCustomTitle")}
        body={t("settings.removeCustomBody")}
        confirmLabel={t("settings.removeCustom")}
        cancelLabel={t("common.cancel")}
        danger
        onClose={() => setRemoveCustom(null)}
        onConfirm={() => {
          if (!removeCustom) return;
          void api
            .removeCustomProvider(removeCustom.id)
            .then(() => {
              notify(t("settings.customRemoved"), "success");
              return onDataChanged();
            })
            .catch((error) => notify(toCommandError(error).message, "error"));
        }}
      />

      <ConfirmDialog
        open={confirmDeleteAll}
        title={t("settings.deleteAllTitle")}
        body={t("settings.deleteAllBody")}
        confirmLabel={t("settings.deleteAllConfirm")}
        cancelLabel={t("common.cancel")}
        danger
        onClose={() => setConfirmDeleteAll(false)}
        onConfirm={() => {
          void onDeleteAllChats();
        }}
      />
    </div>
  );
}

function GeneralSection({
  settings,
  onSettings,
  defaultFolder,
}: {
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
  defaultFolder: string;
}) {
  const { t } = useI18n();
  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.generalTitle")}</h1>
        <p className="settings-subtitle">{t("settings.generalSubtitle")}</p>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">
              {t("settings.generalDefaultFolder")}
            </div>
            <p className="setting-desc">
              {t("settings.generalDefaultFolderHint")}
            </p>
          </div>
          <div className="setting-control">
            <code
              className="change-sub"
              style={{ maxWidth: 260, display: "inline-block" }}
              title={defaultFolder}
            >
              {defaultFolder}
            </code>
          </div>
        </div>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.generalPlan")}</div>
            <p className="setting-desc">{t("settings.generalPlanHint")}</p>
          </div>
          <div className="setting-control">
            <Switch
              checked={settings.planMode}
              onChange={(planMode) => onSettings({ planMode })}
              label={t("settings.generalPlan")}
              hideLabel
            />
          </div>
        </div>
        <div className="setting-row">
          <div>
            <div className="setting-label">
              {t("settings.generalCollapsed")}
            </div>
            <p className="setting-desc">
              {t("settings.generalCollapsedHint")}
            </p>
          </div>
          <div className="setting-control">
            <Switch
              checked={settings.sidebarCollapsed}
              onChange={(sidebarCollapsed) =>
                onSettings({ sidebarCollapsed })
              }
              label={t("settings.generalCollapsed")}
              hideLabel
            />
          </div>
        </div>
      </div>
    </section>
  );
}

function PrivacySection({
  appData,
  onDeleteAll,
}: {
  appData: string;
  onDeleteAll: () => void;
}) {
  const { t } = useI18n();
  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.privacyTitle")}</h1>
        <p className="settings-subtitle">{t("settings.privacySubtitle")}</p>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.privacyStorage")}</div>
            <p className="setting-desc">{t("settings.privacyStorageHint")}</p>
          </div>
          <div className="setting-control">
            <code
              className="change-sub"
              style={{ maxWidth: 260, display: "inline-block" }}
              title={appData}
            >
              {appData}
            </code>
          </div>
        </div>
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.privacyKeys")}</div>
            <p className="setting-desc">{t("settings.privacyKeysHint")}</p>
          </div>
        </div>
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.privacyProjects")}</div>
            <p className="setting-desc">{t("settings.privacyProjectsHint")}</p>
          </div>
        </div>
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.privacyDelete")}</div>
            <p className="setting-desc">{t("settings.privacyDeleteHint")}</p>
          </div>
          <div className="setting-control">
            <Button variant="danger" onClick={onDeleteAll}>
              <Trash2 size={13} style={{ marginRight: 6 }} />
              {t("settings.deleteAll")}
            </Button>
          </div>
        </div>
      </div>
    </section>
  );
}

function AppearanceSection({
  settings,
  onSettings,
}: {
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
}) {
  const { t } = useI18n();
  const accents: { value: Accent; label: string }[] = [
    { value: "default", label: t("settings.accentDefault") },
    { value: "blue", label: t("settings.accentBlue") },
    { value: "purple", label: t("settings.accentPurple") },
    { value: "red", label: t("settings.accentRed") },
    { value: "white", label: t("settings.accentWhite") },
  ];
  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.appearanceTitle")}</h1>
        <p className="settings-subtitle">{t("settings.appearanceSubtitle")}</p>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.theme")}</div>
            <p className="setting-desc">{t("settings.themeHint")}</p>
          </div>
          <div className="setting-control">
            <Segmented<Theme>
              value={settings.theme as Theme}
              ariaLabel={t("settings.theme")}
              options={[
                { value: "system", label: t("settings.themeSystem") },
                { value: "dark", label: t("settings.themeDark") },
                { value: "light", label: t("settings.themeLight") },
              ]}
              onChange={(theme) => onSettings({ theme })}
            />
          </div>
        </div>
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.accent")}</div>
            <p className="setting-desc">{t("settings.accentHint")}</p>
          </div>
          <div className="setting-control">
            <div className="accent-row">
              {accents.map((accent) => (
                <button
                  key={accent.value}
                  type="button"
                  className={cn(
                    "accent-swatch",
                    settings.accent === accent.value && "is-active",
                  )}
                  onClick={() => onSettings({ accent: accent.value })}
                >
                  <span className={cn("accent-dot", accent.value)} />
                  <span>{accent.label}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function LanguageSection({
  settings,
  onSettings,
}: {
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const options: { value: Language; label: string }[] = [
    { value: "default", label: t("settings.languageDefault") },
    { value: "en-US", label: t("settings.english") },
    { value: "pt-BR", label: t("settings.portuguese") },
    { value: "es-ES", label: t("settings.spanish") },
  ];
  const current =
    options.find((option) => option.value === settings.language) ?? options[0];
  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.languageTitle")}</h1>
        <p className="settings-subtitle">{t("settings.languageSubtitle")}</p>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.languageLabel")}</div>
            <p className="setting-desc">
              {settings.language === "default"
                ? t("settings.languageDefaultHint")
                : t("settings.languageNote")}
            </p>
          </div>
          <div className="setting-control language-select">
            <Popover
              open={open}
              onClose={() => setOpen(false)}
              trigger={
                <button
                  type="button"
                  className="language-trigger"
                  onClick={() => setOpen((value) => !value)}
                >
                  <Languages size={14} />
                  <span>{current.label}</span>
                </button>
              }
            >
              <div className="language-menu">
                {options.map((option) => (
                  <MenuItem
                    key={option.value}
                    selected={settings.language === option.value}
                    onClick={() => {
                      onSettings({ language: option.value });
                      setOpen(false);
                    }}
                  >
                    {option.label}
                  </MenuItem>
                ))}
              </div>
            </Popover>
          </div>
        </div>
      </div>
    </section>
  );
}

function ChatsSection({
  appData,
  onDeleteAll,
}: {
  appData: string;
  onDeleteAll: () => void;
}) {
  const { t } = useI18n();
  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.chatsTitle")}</h1>
        <p className="settings-subtitle">{t("settings.chatsSubtitle")}</p>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.deleteAll")}</div>
            <p className="setting-desc">{t("settings.deleteAllHint")}</p>
          </div>
          <div className="setting-control">
            <Button variant="danger" onClick={onDeleteAll}>
              <Trash2 size={13} style={{ marginRight: 6 }} />
              {t("settings.deleteAll")}
            </Button>
          </div>
        </div>
      </div>
      <div className="setting-card">
        <div className="setting-row">
          <div>
            <div className="setting-label">{t("settings.storageTitle")}</div>
            <p className="setting-desc">{t("settings.storageHint")}</p>
          </div>
          <div className="setting-control">
            <code
              className="change-sub"
              style={{ maxWidth: 260, display: "inline-block" }}
              title={appData}
            >
              {appData}
            </code>
          </div>
        </div>
      </div>
    </section>
  );
}

function ProvidersSection({
  providers,
  models,
  searchProviders,
  onAddKey,
  onSelectModels,
  onAddCustom,
  onEditCustom,
  onRemoveCustom,
  onRemoveKey,
  onConnectSearch,
  onRemoveSearch,
}: {
  providers: ProviderInfo[];
  models: ModelInfo[];
  searchProviders: SearchProviderInfo[];
  onAddKey: (provider: ProviderInfo) => void;
  onSelectModels: (provider: ProviderInfo) => void;
  onAddCustom: () => void;
  onEditCustom: (provider: ProviderInfo) => void;
  onRemoveCustom: (provider: ProviderInfo) => void;
  onRemoveKey: (provider: ProviderInfo) => void;
  onConnectSearch: (provider: SearchProviderInfo) => void;
  onRemoveSearch: (provider: SearchProviderInfo) => void;
}) {
  const { t } = useI18n();
  const builtins = providers.filter((provider) => provider.kind === "builtin");
  const customs = providers.filter((provider) => provider.kind === "custom");

  const rowFor = (provider: ProviderInfo) => {
    const connected = provider.connected;
    return (
      <div className="provider-row" key={provider.id}>
        <span className="provider-logo">{provider.name.slice(0, 2)}</span>
        <span className="provider-info">
          <span className="provider-name">{provider.name}</span>
          <span className="provider-sub">
            {provider.baseUrl ??
              (connected
                ? t("settings.providerModels", { count: modelCount(provider.id, models) })
                : "")}
          </span>
        </span>
        <span className="provider-actions">
          {connected ? (
            <>
              <button
                type="button"
                className="connected-badge"
                title={
                  provider.kind === "custom"
                    ? t("settings.editProvider")
                    : t("settings.replaceKey")
                }
                onClick={() =>
                  provider.kind === "custom"
                    ? onEditCustom(provider)
                    : onRemoveKey(provider)
                }
              >
                <span className="dot dot-green" />
                {t("settings.connected")}
              </button>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => onSelectModels(provider)}
              >
                {t("settings.selectModels")}
              </Button>
              {provider.kind === "custom" ? (
                <IconButton
                  label={t("settings.removeCustom")}
                  onClick={() => onRemoveCustom(provider)}
                >
                  <Trash2 size={13} />
                </IconButton>
              ) : null}
            </>
          ) : (
            <Button
              size="sm"
              variant="primary"
              onClick={() => {
                if (provider.kind === "custom") onEditCustom(provider);
                else onAddKey(provider);
              }}
            >
              {provider.kind === "custom"
                ? t("settings.editCustom")
                : t("settings.addKey")}
            </Button>
          )}
        </span>
      </div>
    );
  };

  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.providersTitle")}</h1>
        <p className="settings-subtitle">{t("settings.providersSubtitle")}</p>
      </div>
      <div className="provider-list">{builtins.map(rowFor)}</div>
      {customs.length > 0 ? (
        <div className="provider-list">{customs.map(rowFor)}</div>
      ) : null}
      <div className="provider-list">
        <div className="provider-row">
          <span className="provider-logo">
            <Plus size={13} />
          </span>
          <span className="provider-info">
            <span className="provider-name">{t("settings.custom")}</span>
            <span className="provider-sub">{t("settings.customHint")}</span>
          </span>
          <span className="provider-actions">
            <Button size="sm" variant="secondary" onClick={onAddCustom}>
              <Plus size={13} style={{ marginRight: 4 }} />
              {t("settings.addCustom")}
            </Button>
          </span>
        </div>
      </div>
      {searchProviders.length > 0 ? (
        <>
          <div className="settings-subhead">
            <div className="setting-label">{t("settings.webSearch")}</div>
            <p className="setting-desc">{t("settings.webSearchHint")}</p>
          </div>
          <div className="provider-list">
            {searchProviders.map((provider) => (
              <div className="provider-row" key={`search-${provider.id}`}>
                <span className="provider-logo">
                  {provider.name.slice(0, 2)}
                </span>
                <span className="provider-info">
                  <span className="provider-name">{provider.name}</span>
                  <span className="provider-sub">
                    {provider.keyUrl.replace(/^https?:\/\//, "")}
                  </span>
                </span>
                <span className="provider-actions">
                  {provider.connected ? (
                    <button
                      type="button"
                      className="connected-badge"
                      title={t("settings.removeKey")}
                      onClick={() => onRemoveSearch(provider)}
                    >
                      <span className="dot dot-green" />
                      {t("settings.connected")}
                    </button>
                  ) : (
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => onConnectSearch(provider)}
                    >
                      {t("settings.addKey")}
                    </Button>
                  )}
                </span>
              </div>
            ))}
          </div>
        </>
      ) : null}
    </section>
  );
}

function modelCount(providerId: string, models: ModelInfo[]): number {
  return models.filter((model) => model.providerId === providerId).length;
}

function AddKeyModal({
  provider,
  onClose,
  onConnected,
}: {
  provider: ProviderInfo;
  onClose: () => void;
  onConnected: () => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const site = KEY_SITES[provider.id];

  const save = async () => {
    if (!key.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.connectProvider(provider.id, key.trim());
      notify(t("settings.connectedToast"), "success");
      onConnected();
    } catch (err) {
      const parsed = toCommandError(err);
      setError(
        parsed.code === "invalid-key"
          ? t("settings.keyError")
          : parsed.message,
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open onClose={onClose} width={460} labelledBy="add-key-title">
      <div className="modal-head">
        <h2 className="modal-title" id="add-key-title">
          {t("settings.addKeyTitle")} · {provider.name}
        </h2>
        <IconButton label={t("common.close")} onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <Field
        label={t("settings.apiKey")}
        error={error}
        hint={
          site ? (
            <>
              {t("settings.getKey", { site: "" })}
              <a
                href={`https://${site}`}
                onClick={(event) => {
                  event.preventDefault();
                  void openExternal(`https://${site}`);
                }}
              >
                {site}
              </a>
            </>
          ) : undefined
        }
      >
        <Input
          type="password"
          autoFocus
          value={key}
          placeholder={t("settings.apiKeyPlaceholder")}
          onChange={(event) => setKey(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void save();
          }}
          spellCheck={false}
        />
      </Field>
      <div className="modal-actions">
        <Button variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          variant="primary"
          loading={busy}
          disabled={!key.trim()}
          onClick={() => void save()}
        >
          {t("settings.saveKey")}
        </Button>
      </div>
    </Modal>
  );
}

function SearchKeyModal({
  provider,
  onClose,
  onConnected,
}: {
  provider: SearchProviderInfo;
  onClose: () => void;
  onConnected: () => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const site = provider.keyUrl.replace(/^https?:\/\//, "");

  const save = async () => {
    if (!key.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.connectSearchProvider(provider.id, key.trim());
      notify(t("settings.searchConnectedToast"), "success");
      onConnected();
    } catch (err) {
      const parsed = toCommandError(err);
      setError(
        parsed.code === "invalid-key"
          ? t("settings.searchKeyError")
          : parsed.message,
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open onClose={onClose} width={460} labelledBy="search-key-title">
      <div className="modal-head">
        <h2 className="modal-title" id="search-key-title">
          {t("settings.addKeyTitle")} · {provider.name}
        </h2>
        <IconButton label={t("common.close")} onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <Field
        label={t("settings.apiKey")}
        error={error}
        hint={
          <>
            {t("settings.getKey", { site: "" })}
            <a
              href={provider.keyUrl}
              onClick={(event) => {
                event.preventDefault();
                void openExternal(provider.keyUrl);
              }}
            >
              {site}
            </a>
          </>
        }
      >
        <Input
          type="password"
          autoFocus
          value={key}
          placeholder={t("settings.apiKeyPlaceholder")}
          onChange={(event) => setKey(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void save();
          }}
          spellCheck={false}
        />
      </Field>
      <div className="modal-actions">
        <Button variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          variant="primary"
          loading={busy}
          disabled={!key.trim()}
          onClick={() => void save()}
        >
          {t("settings.saveKey")}
        </Button>
      </div>
    </Modal>
  );
}

function SelectModelsModal({
  provider,
  models,
  settings,
  onSettings,
  onClose,
  onDataChanged,
}: {
  provider: ProviderInfo;
  models: ModelInfo[];
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
  onClose: () => void;
  onDataChanged: () => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const providerModels = useMemo(
    () =>
      models
        .filter((model) => model.providerId === provider.id)
        .sort((a, b) => a.name.localeCompare(b.name)),
    [models, provider.id],
  );
  const [selected, setSelected] = useState<string[]>(
    settings.enabledModels[provider.id] ?? [],
  );
  const [search, setSearch] = useState("");
  const [busy, setBusy] = useState(false);
  const [manualOpen, setManualOpen] = useState(false);
  const [manualId, setManualId] = useState("");
  const [manualName, setManualName] = useState("");

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    if (!needle) return providerModels;
    return providerModels.filter(
      (model) =>
        model.name.toLowerCase().includes(needle) ||
        model.id.toLowerCase().includes(needle),
    );
  }, [providerModels, search]);

  const toggle = (modelId: string) => {
    setSelected((current) =>
      current.includes(modelId)
        ? current.filter((id) => id !== modelId)
        : [...current, modelId],
    );
  };

  const save = async () => {
    setBusy(true);
    try {
      const next = await api.setEnabledModels(provider.id, selected);
      onSettings(next);
      onDataChanged();
      onClose();
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setBusy(false);
    }
  };

  const refresh = async () => {
    setBusy(true);
    try {
      const refreshed = await api.refreshProviderModels(provider.id);
      const ids = new Set(refreshed.map((model) => model.id));
      setSelected((current) => current.filter((id) => ids.has(id)));
      onDataChanged();
      notify(t("toasts.modelUpdated"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setBusy(false);
    }
  };

  const addManual = async () => {
    if (!manualId.trim()) return;
    setBusy(true);
    try {
      const all = await api.addManualModel(
        provider.id,
        manualId.trim(),
        manualName.trim() || manualId.trim(),
      );
      const added = all.find((model) => model.id === manualId.trim());
      if (added && !selected.includes(added.id)) {
        setSelected((current) => [...current, added.id]);
      }
      setManualId("");
      setManualName("");
      setManualOpen(false);
      onDataChanged();
      notify(t("settings.modelAdded"), "success");
    } catch (error) {
      notify(toCommandError(error).message, "error");
    } finally {
      setBusy(false);
    }
  };

  const toggleEffort = async (model: ModelInfo) => {
    try {
      await api.setEffortOverride(provider.id, model.id, !model.supportsEffort);
      onDataChanged();
    } catch (error) {
      notify(toCommandError(error).message, "error");
    }
  };

  return (
    <Modal open onClose={onClose} width={560} labelledBy="models-title">
      <div className="modal-head">
        <h2 className="modal-title" id="models-title">
          {t("settings.modelsTitle")} · {provider.name}
        </h2>
        <IconButton label={t("common.close")} onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <div
        style={{ display: "flex", alignItems: "center", gap: 8 }}
      >
        <div className="search-box" style={{ flex: 1 }}>
          <Loader2
            size={13}
            className={busy ? "spin" : undefined}
            style={{ display: busy ? undefined : "none" }}
          />
          <input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder={t("settings.searchModels")}
            aria-label={t("settings.searchModels")}
            autoFocus
          />
        </div>
        <IconButton label={t("settings.refreshModels")} onClick={() => void refresh()}>
          <RefreshCw size={14} />
        </IconButton>
      </div>
      <div className="models-modal-list">
        {filtered.length === 0 ? (
          <div className="mention-footer">{t("settings.noModels")}</div>
        ) : (
          filtered.map((model) => {
            const checked = selected.includes(model.id);
            return (
              <div
                className="model-row"
                key={model.id}
                onClick={() => toggle(model.id)}
                role="checkbox"
                aria-checked={checked}
                tabIndex={0}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    toggle(model.id);
                  }
                }}
              >
                <span className={cn("model-check", checked && "is-on")}>
                  {checked ? <Check size={10} strokeWidth={3} /> : null}
                </span>
                <span className="model-info">
                  <span className="model-id" title={model.id}>
                    {model.name}
                  </span>
                  <span className="model-meta">
                    <span>{model.id}</span>
                    {model.contextWindow ? (
                      <span>· {Math.round(model.contextWindow / 1000)}k</span>
                    ) : null}
                  </span>
                </span>
                <button
                  type="button"
                  className={cn(
                    "effort-toggle",
                    model.supportsEffort && "is-on",
                  )}
                  title={t("settings.effortOverrideHint")}
                  onClick={(event) => {
                    event.stopPropagation();
                    void toggleEffort(model);
                  }}
                >
                  {model.supportsEffort
                    ? t("settings.supportsEffort")
                    : t("settings.effortUnsupported")}
                </button>
              </div>
            );
          })
        )}
      </div>
      <div className="model-count-hint">
        {t("settings.selectedCount", { count: selected.length })}
        {" · "}
        <button
          type="button"
          style={{
            border: "none",
            background: "none",
            color: "var(--accent)",
            padding: 0,
            fontSize: 11,
          }}
          onClick={() => setManualOpen((value) => !value)}
        >
          {t("settings.addManual")}
        </button>
        <span style={{ marginLeft: 6, color: "var(--text-faint)" }}>
          {t("settings.manualModelHint")}
        </span>
      </div>
      {manualOpen ? (
        <div style={{ display: "flex", gap: 8, marginTop: 10 }}>
          <Input
            value={manualId}
            placeholder={t("settings.manualIdPlaceholder")}
            onChange={(event) => setManualId(event.target.value)}
            style={{ flex: 1 }}
            spellCheck={false}
          />
          <Input
            value={manualName}
            placeholder={t("settings.manualNamePlaceholder")}
            onChange={(event) => setManualName(event.target.value)}
            style={{ flex: 1 }}
          />
          <Button
            variant="secondary"
            loading={busy}
            disabled={!manualId.trim()}
            onClick={() => void addManual()}
          >
            {t("settings.addModelBtn")}
          </Button>
        </div>
      ) : null}
      <div className="modal-actions">
        <Button variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          variant="primary"
          loading={busy}
          onClick={() => void save()}
        >
          {t("common.done")}
        </Button>
      </div>
    </Modal>
  );
}

function CustomProviderModal({
  provider,
  onClose,
  onSaved,
}: {
  provider: ProviderInfo | null;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [name, setName] = useState(provider?.name ?? "");
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? "");
  const [apiKey, setApiKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    if (busy) return;
    setError(null);
    setBusy(true);
    try {
      if (provider) {
        await api.updateCustomProvider(
          provider.id,
          name.trim(),
          baseUrl.trim(),
          apiKey.trim() || undefined,
        );
        notify(t("settings.customSaved"), "success");
      } else {
        await api.addCustomProvider(
          name.trim(),
          baseUrl.trim(),
          apiKey.trim() || undefined,
        );
        notify(t("settings.customAdded"), "success");
      }
      onSaved();
    } catch (err) {
      setError(toCommandError(err).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open onClose={onClose} width={480} labelledBy="custom-title">
      <div className="modal-head">
        <h2 className="modal-title" id="custom-title">
          {provider ? t("settings.editCustom") : t("settings.addCustom")}
        </h2>
        <IconButton label={t("common.close")} onClick={onClose}>
          <X size={15} />
        </IconButton>
      </div>
      <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <Field label={t("settings.customName")}>
          <Input
            autoFocus
            value={name}
            placeholder={t("settings.customNamePlaceholder")}
            onChange={(event) => setName(event.target.value)}
            spellCheck={false}
          />
        </Field>
        <Field label={t("settings.customBaseUrl")} error={error}>
          <Input
            value={baseUrl}
            placeholder={t("settings.customBaseUrlPlaceholder")}
            onChange={(event) => setBaseUrl(event.target.value)}
            spellCheck={false}
          />
        </Field>
        <Field label={t("settings.customApiKey")} hint={t("settings.customApiKeyHint")}>
          <Input
            type="password"
            value={apiKey}
            placeholder={
              provider
                ? t("settings.customApiKeyPlaceholder")
                : t("settings.apiKeyPlaceholder")
            }
            onChange={(event) => setApiKey(event.target.value)}
            spellCheck={false}
          />
        </Field>
      </div>
      <div className="modal-actions">
        <Button variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          variant="primary"
          loading={busy}
          disabled={!name.trim() || !baseUrl.trim()}
          onClick={() => void save()}
        >
          {t("settings.saveCustom")}
        </Button>
      </div>
    </Modal>
  );
}

function AboutSection({
  appInfo,
  updater,
  settings,
  onSettings,
}: {
  appInfo: AppInfo;
  updater: UpdaterApi;
  settings: AppSettings;
  onSettings: (patch: Partial<AppSettings>) => void;
}) {
  const { t } = useI18n();
  const { notify } = useToast();
  const [copied, setCopied] = useState(false);

  const status = () => {
    if (!updater.configured) return t("settings.notConfigured");
    switch (updater.state.phase) {
      case "checking":
        return t("settings.checking");
      case "upToDate":
        return t("settings.upToDate");
      case "available":
        return updater.state.version
          ? t("settings.updateAvailable", { version: updater.state.version })
          : t("settings.updateAvailableShort");
      case "downloading":
        return updater.state.progress !== null
          ? t("settings.downloadProgress", { percent: updater.state.progress })
          : t("settings.downloading");
      case "ready":
        return t("settings.readyToRestart");
      case "error":
        if (updater.state.errorCode === "signature") {
          return t("settings.updateSignatureError");
        }
        if (updater.state.errorCode === "busy") {
          return t("settings.updateBusy");
        }
        return t("settings.updateError");
      default:
        return "";
    }
  };

  const copyDiagnostics = async () => {
    const text = [
      `Flux Code ${appInfo.version} (${appInfo.commit})`,
      appInfo.os,
      `WebView2 ${appInfo.webview}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      notify(t("settings.diagnosticsCopied"), "success");
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      notify(t("errors.copyFailed"), "error");
    }
  };

  return (
    <section className="setting-section">
      <div className="settings-head">
        <h1 className="settings-title">{t("settings.aboutTitle")}</h1>
        <p className="settings-subtitle">{t("settings.aboutSubtitle")}</p>
      </div>

      <div className="update-banner">
        <div className="update-info">
          <div className="update-version">
            v{appInfo.version} ({appInfo.commit.slice(0, 7)})
          </div>
          <div
            className={cn(
              "update-status",
              updater.state.phase === "error" && "text-danger",
            )}
            style={
              updater.state.phase === "error"
                ? {
                    color:
                      updater.state.errorCode === "signature" ||
                      updater.state.errorCode === "busy" ||
                      updater.state.errorCode === "other"
                        ? "var(--danger)"
                        : "var(--text-muted)",
                  }
                : undefined
            }
          >
            {status()}
          </div>
          {updater.state.phase === "downloading" &&
          updater.state.progress !== null ? (
            <div className="update-progress">
              <span style={{ width: `${updater.state.progress}%` }} />
            </div>
          ) : null}
        </div>
        <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
          {updater.state.phase === "available" ? (
            <Button
              variant="primary"
              size="sm"
              onClick={() => void updater.install()}
            >
              {t("settings.updateNow")}
            </Button>
          ) : null}
          {updater.state.phase === "ready" ? (
            <Button
              variant="primary"
              size="sm"
              onClick={() => void updater.install()}
            >
              {t("settings.restartNow")}
            </Button>
          ) : null}
          <Button
            variant="secondary"
            size="sm"
            loading={updater.state.phase === "checking"}
            disabled={!updater.configured}
            onClick={() => void updater.checkNow()}
          >
            {t("settings.checkUpdates")}
          </Button>
        </div>
      </div>
      {!updater.configured ? (
        <p className="field-hint" style={{ marginTop: 10 }}>
          <CircleAlert size={12} style={{ verticalAlign: -2, marginRight: 4 }} />
          {t("settings.updateNotConfigured")}
        </p>
      ) : null}
      <div className="setting-card setting-card-switch">
        <Switch
          checked={settings.autoUpdate}
          onChange={(checked) => onSettings({ autoUpdate: checked })}
          label={t("settings.autoUpdate")}
        />
        <p className="setting-desc" style={{ marginTop: 6 }}>
          {t("settings.autoUpdateHint")}
        </p>
      </div>

      <div className="about-card">
        <div className="about-mark">
          <BrandMark size={26} />
        </div>
        <div style={{ flex: 1, minWidth: 0 }}>
          <h2 className="about-name">{t("app.name")}</h2>
          <div className="about-meta">
            {t("settings.currentVersion", {
              version: appInfo.version,
              commit: appInfo.commit.slice(0, 7),
            })}
            <br />
            {t("settings.built", { date: appInfo.buildDate })}
            <br />
            {t("settings.os")}: {appInfo.os} · {t("settings.webview")}:{" "}
            {appInfo.webview}
          </div>
          <button
            type="button"
            className="about-source-link"
            title={appInfo.sourceUrl}
            onClick={() => void openExternal(appInfo.sourceUrl)}
          >
            {appInfo.sourceUrl.replace(/^https?:\/\//, "")}
          </button>
          <div className="about-links">
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void openExternal(appInfo.sourceUrl)}
            >
              {t("settings.openSource")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void copyDiagnostics()}
            >
              {copied ? <Check size={13} /> : null}
              {t("settings.copyDiagnostics")}
            </Button>
          </div>
        </div>
      </div>

      <div className="release-notes about-notes">
        <SectionLabel>{t("settings.releaseNotes")}</SectionLabel>
        {updater.state.notes ? (
          <Markdown>{updater.state.notes}</Markdown>
        ) : (
          <p className="setting-desc">{t("settings.noReleaseNotes")}</p>
        )}
      </div>
    </section>
  );
}
