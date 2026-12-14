import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import enUS from "../locales/en-US.json";
import ptBR from "../locales/pt-BR.json";
import esES from "../locales/es-ES.json";
import type { Language } from "./types";

const bundles: Record<string, unknown> = {
  "en-US": enUS,
  "pt-BR": ptBR,
  "es-ES": esES,
};

type I18nValue = {
  language: string;
  t: (key: string, params?: Record<string, string | number>) => string;
};

const I18nContext = createContext<I18nValue | null>(null);

function resolveLanguage(language: Language): string {
  if (language !== "default") return language;
  const locales = navigator.languages?.length
    ? navigator.languages
    : [navigator.language];
  for (const locale of locales) {
    const lower = locale.toLowerCase();
    if (lower.startsWith("pt")) return "pt-BR";
    if (lower.startsWith("es")) return "es-ES";
    if (lower.startsWith("en")) return "en-US";
  }
  return "en-US";
}

function lookup(bundle: unknown, key: string): unknown {
  let current = bundle;
  for (const part of key.split(".")) {
    if (!current || typeof current !== "object") return undefined;
    current = (current as Record<string, unknown>)[part];
  }
  return current;
}

function interpolate(text: string, params?: Record<string, string | number>) {
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined ? match : String(value);
  });
}

export function I18nProvider({
  language,
  children,
}: {
  language: Language;
  children: ReactNode;
}) {
  const active = resolveLanguage(language);
  const [, force] = useState(0);

  useEffect(() => {
    const onLanguage = () => force((value) => value + 1);
    window.addEventListener("languagechange", onLanguage);
    return () => window.removeEventListener("languagechange", onLanguage);
  }, []);

  const t = useCallback(
    (key: string, params?: Record<string, string | number>) => {
      const primary = lookup(bundles[active], key);
      const fallback = lookup(bundles["en-US"], key);
      const value = typeof primary === "string" ? primary : fallback;
      if (typeof value !== "string") return key;
      return interpolate(value, params);
    },
    [active],
  );

  const value = useMemo<I18nValue>(
    () => ({
      language: active,
      t,
    }),
    [active, t],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n() {
  const context = useContext(I18nContext);
  if (!context) throw new Error("useI18n must be used inside I18nProvider");
  return context;
}

export function useHtmlLang(language: Language) {
  useEffect(() => {
    document.documentElement.lang = resolveLanguage(language);
  }, [language]);
}
