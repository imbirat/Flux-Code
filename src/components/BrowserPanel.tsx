import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  ArrowUpRight,
  CornerDownLeft,
  Globe2,
  Loader2,
  RotateCw,
} from "lucide-react";
import {
  api,
  onAppEvent,
  openExternal,
  toCommandError,
} from "../lib/api";
import { useI18n } from "../lib/i18n";
import type { BrowserBounds, BrowserPageLoadEvent } from "../lib/types";
import { BrandMark } from "./Brand";
import { IconButton } from "./ui";

function boundsFrom(element: HTMLElement): BrowserBounds {
  const rect = element.getBoundingClientRect();
  return {
    x: Math.round(rect.left),
    y: Math.round(rect.top),
    width: Math.round(rect.width),
    height: Math.round(rect.height),
  };
}

function isLocalhost(url: string) {
  try {
    const parsed = new URL(url);
    return (
      parsed.hostname === "localhost" ||
      parsed.hostname === "127.0.0.1" ||
      parsed.hostname === "0.0.0.0"
    );
  } catch {
    return false;
  }
}

function pageIsEmpty(url: string) {
  return (
    !url ||
    url === "about:blank" ||
    url.includes("browser-empty.html")
  );
}

export type BrowserNavigation = { url: string; token: number };

export function BrowserPanel({
  active,
  suspended,
  initialUrl,
  navigation,
  reloadToken,
  onNavigationConsumed,
}: {
  active: boolean;
  suspended: boolean;
  initialUrl: string | null;
  navigation: BrowserNavigation | null;
  reloadToken: number;
  onNavigationConsumed?: (token: number) => void;
}) {
  const { t } = useI18n();
  const viewportRef = useRef<HTMLDivElement>(null);
  const createdRef = useRef(false);
  const consumedRef = useRef(0);
  const [address, setAddress] = useState(initialUrl ?? "");
  const [current, setCurrent] = useState<string | null>(
    initialUrl && !pageIsEmpty(initialUrl) ? initialUrl : null,
  );
  const [ready, setReady] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const applyUrl = useCallback((url: string | null) => {
    if (!url || pageIsEmpty(url)) {
      setAddress("");
      setCurrent(null);
      return;
    }
    setAddress(url);
    setCurrent(url);
  }, []);

  // Create the child webview the first time this tab is visible, then keep it
  // in sync with the panel bounds and the address the user asked for.
  useEffect(() => {
    if (!active || suspended) {
      if (createdRef.current) void api.browserHide();
      return;
    }
    const element = viewportRef.current;
    if (!element) return;
    let cancelled = false;
    const bounds = boundsFrom(element);
    const run = async () => {
      try {
        if (!createdRef.current) {
          const target =
            navigation && navigation.token > consumedRef.current
              ? navigation.url
              : null;
          const url = await api.browserShow(target, bounds);
          if (cancelled) return;
          createdRef.current = true;
          setReady(true);
          if (target) {
            consumedRef.current = navigation?.token ?? 0;
            applyUrl(target);
            if (navigation) onNavigationConsumed?.(navigation.token);
          } else if (url && !pageIsEmpty(url)) {
            applyUrl(url);
          } else if (initialUrl) {
            setAddress(initialUrl);
          }
        } else {
          await api.browserSetBounds(bounds);
          if (
            navigation &&
            navigation.token > consumedRef.current
          ) {
            consumedRef.current = navigation.token;
            const normalized = await api.browserNavigate(navigation.url);
            if (!cancelled) {
              applyUrl(normalized);
              setLoading(true);
              onNavigationConsumed?.(navigation.token);
            }
          }
        }
        if (!cancelled) setError(null);
      } catch (err) {
        if (!cancelled) {
          setError(toCommandError(err).message);
          setLoading(false);
        }
      }
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [active, suspended, navigation, initialUrl, applyUrl]);

  // Keep the native view over the DOM viewport as the layout changes.
  useEffect(() => {
    if (!active || suspended) return;
    const element = viewportRef.current;
    if (!element) return;
    let frame = 0;
    const update = () => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        if (createdRef.current) void api.browserSetBounds(boundsFrom(element));
      });
    };
    const observer = new ResizeObserver(update);
    observer.observe(element);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
      window.cancelAnimationFrame(frame);
    };
  }, [active, suspended]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let alive = true;
    void onAppEvent<BrowserPageLoadEvent>("browser-page-load", (payload) => {
      if (pageIsEmpty(payload.url)) {
        applyUrl(null);
        setLoading(false);
        return;
      }
      applyUrl(payload.url);
      setLoading(payload.event === "started");
    }).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [applyUrl]);

  // Hide the native view whenever an overlay needs to be above the app.
  useEffect(() => {
    if (!createdRef.current) return;
    if (suspended) {
      void api.browserHide();
    } else if (active) {
      const element = viewportRef.current;
      if (element) void api.browserSetBounds(boundsFrom(element));
    }
  }, [suspended, active]);

  useEffect(() => {
    if (!active || suspended || !createdRef.current || !current) return;
    if (!isLocalhost(current)) return;
    void api.browserReload().catch(() => undefined);
  }, [reloadToken, active, suspended, current]);

  // The child webview is native, not part of the React tree. Drop it when the
  // panel closes so it cannot float over another view.
  useEffect(() => {
    return () => {
      if (createdRef.current) void api.browserHide();
    };
  }, []);

  useEffect(() => {
    let alive = true;
    void api
      .browserState()
      .then((url) => {
        if (!alive) return;
        if (url && !pageIsEmpty(url)) {
          applyUrl(url);
        }
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [applyUrl]);

  const go = async () => {
    const value = address.trim();
    if (!value) {
      setError(t("browser.notReady"));
      return;
    }
    setError(null);
    setLoading(true);
    try {
      if (!createdRef.current) {
        const element = viewportRef.current;
        if (!element) return;
        const url = await api.browserShow(value, boundsFrom(element));
        createdRef.current = true;
        setReady(true);
        applyUrl(url || value);
      } else {
        const normalized = await api.browserNavigate(value);
        applyUrl(normalized);
      }
    } catch (err) {
      setError(toCommandError(err).message);
      setLoading(false);
    }
  };

  const history = async (direction: "back" | "forward") => {
    try {
      await api.browserHistory(direction);
      window.setTimeout(() => {
        void api
          .browserState()
          .then((url) => {
            if (url) applyUrl(url);
          })
          .catch(() => undefined);
      }, 260);
    } catch (err) {
      setError(toCommandError(err).message);
    }
  };

  const reload = async () => {
    if (!createdRef.current) {
      await go();
      return;
    }
    setLoading(true);
    try {
      await api.browserReload();
    } catch (err) {
      setLoading(false);
      setError(toCommandError(err).message);
    }
  };

  const openSystem = () => {
    const url = current || address.trim();
    if (url) void openExternal(url);
  };

  return (
    <div className="browser-panel">
      <div className="browser-toolbar">
        <IconButton
          label={t("browser.back")}
          disabled={!createdRef.current}
          onClick={() => void history("back")}
        >
          <ArrowLeft size={14} />
        </IconButton>
        <IconButton
          label={t("browser.forward")}
          disabled={!createdRef.current}
          onClick={() => void history("forward")}
        >
          <ArrowRight size={14} />
        </IconButton>
        <form
          className="browser-address"
          onSubmit={(event) => {
            event.preventDefault();
            void go();
          }}
        >
          {loading ? (
            <Loader2 size={12} className="spin" />
          ) : (
            <Globe2 size={12} />
          )}
          <input
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            placeholder={t("browser.addressPlaceholder")}
            aria-label={t("browser.addressPlaceholder")}
            spellCheck={false}
          />
          <button
            type="submit"
            className="mini-icon-btn"
            aria-label={t("browser.go")}
            title={t("browser.go")}
          >
            <CornerDownLeft size={12} />
          </button>
        </form>
        <IconButton
          label={t("browser.reload")}
          onClick={() => void reload()}
        >
          <RotateCw size={13} />
        </IconButton>
        <IconButton
          label={t("browser.openSystem")}
          disabled={!current && !address.trim()}
          onClick={openSystem}
        >
          <ArrowUpRight size={13} />
        </IconButton>
      </div>
      {loading ? (
        <div className="browser-progress" aria-hidden>
          <div className="browser-loading-bar" />
        </div>
      ) : null}
      {error ? <div className="browser-error">{error}</div> : null}
      <div className="browser-viewport" ref={viewportRef}>
        {!ready || !current ? (
          <div className="browser-placeholder">
            <span className="brand-mark" style={{ width: 32, height: 32 }}>
              <BrandMark size={26} />
            </span>
            <h4>{t("browser.emptyTitle")}</h4>
            <p>{t("browser.emptyBody")}</p>
          </div>
        ) : null}
      </div>
    </div>
  );
}
