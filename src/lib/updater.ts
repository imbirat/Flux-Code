import { useCallback, useEffect, useRef, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import type { AppInfo } from "./types";

export type UpdatePhase =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "error";

export type UpdateErrorCode = "signature" | "network" | "busy" | "other" | null;

export type UpdateState = {
  phase: UpdatePhase;
  version: string | null;
  notes: string | null;
  date: string | null;
  progress: number | null;
  error: string | null;
  errorCode: UpdateErrorCode;
  checkedAt: number | null;
};

type PendingUpdate = {
  version: string;
  notes: string | null;
  date: string | null;
};

const PENDING_KEY = "flux.pendingUpdate";
const RELEASE_NOTES_KEY = "flux.lastReleaseNotes";

const initial: UpdateState = {
  phase: "idle",
  version: null,
  notes: null,
  date: null,
  progress: null,
  error: null,
  errorCode: null,
  checkedAt: null,
};

function readJson<T>(key: string): T | null {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return null;
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

function writeJson(key: string, value: unknown) {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Storage is unavailable; update still works for this session.
  }
}

function removeKey(key: string) {
  try {
    window.localStorage.removeItem(key);
  } catch {
    // Ignore storage failures.
  }
}

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

function classifyError(error: unknown): UpdateErrorCode {
  const message = errorText(error).toLowerCase();
  if (
    message.includes("signature") ||
    message.includes("public key") ||
    message.includes("minisign") ||
    message.includes("verify")
  ) {
    return "signature";
  }
  if (
    message.includes("network") ||
    message.includes("offline") ||
    message.includes("dns") ||
    message.includes("connect") ||
    message.includes("timeout") ||
    message.includes("timed out") ||
    message.includes("request") ||
    message.includes("http") ||
    message.includes("failed to fetch") ||
    message.includes("error sending")
  ) {
    return "network";
  }
  return "other";
}

export function useUpdater({
  app,
  autoUpdate,
  isBusy,
}: {
  app: AppInfo;
  autoUpdate: boolean;
  isBusy: () => Promise<boolean>;
}) {
  const configured = !!app.updatesUrl;
  const [state, setState] = useState<UpdateState>(initial);
  const updateRef = useRef<Update | null>(null);
  const downloadedRef = useRef(false);
  const busyRef = useRef(false);
  const startedRef = useRef(false);
  const pendingAtLaunchRef = useRef<PendingUpdate | null>(readJson<PendingUpdate>(PENDING_KEY));
  const autoInstallTriedRef = useRef(false);
  const isBusyRef = useRef(isBusy);
  isBusyRef.current = isBusy;

  const performDownload = useCallback(async (update: Update): Promise<boolean> => {
    downloadedRef.current = false;
    setState((current) => ({
      ...current,
      phase: "downloading",
      progress: 0,
      error: null,
      errorCode: null,
    }));
    let total = 0;
    let received = 0;
    try {
      await update.download((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          received = 0;
          setState((current) => ({ ...current, progress: total ? 0 : null }));
        } else if (event.event === "Progress") {
          received += event.data.chunkLength;
          setState((current) => ({
            ...current,
            progress: total > 0 ? Math.min(100, Math.round((received / total) * 100)) : null,
          }));
        } else if (event.event === "Finished") {
          setState((current) => ({ ...current, progress: 100 }));
        }
      });
      downloadedRef.current = true;
      const pending: PendingUpdate = {
        version: update.version,
        notes: update.body ?? null,
        date: update.date ?? null,
      };
      writeJson(PENDING_KEY, pending);
      setState((current) => ({
        ...current,
        phase: "ready",
        progress: 100,
        error: null,
        errorCode: null,
      }));
      return true;
    } catch (error) {
      const code = classifyError(error);
      setState((current) => ({
        ...current,
        phase: "error",
        progress: null,
        error: errorText(error),
        errorCode: code,
      }));
      return false;
    }
  }, []);

  const checkNow = useCallback(async () => {
    if (!configured || busyRef.current) return;
    busyRef.current = true;
    const previous = state.phase;
    setState((current) => ({
      ...current,
      phase: "checking",
      error: null,
      errorCode: null,
    }));
    try {
      const update = await check();
      if (update) {
        updateRef.current = update;
        downloadedRef.current = false;
        if (update.body) {
          writeJson(RELEASE_NOTES_KEY, {
            version: update.version,
            notes: update.body,
            date: update.date ?? null,
          });
        }
        setState({
          phase: "available",
          version: update.version,
          notes: update.body ?? readJson<PendingUpdate>(RELEASE_NOTES_KEY)?.notes ?? null,
          date: update.date ?? null,
          progress: null,
          error: null,
          errorCode: null,
          checkedAt: Date.now(),
        });
      } else {
        const cachedNotes = readJson<PendingUpdate>(RELEASE_NOTES_KEY);
        setState({
          phase: "upToDate",
          version: null,
          notes: cachedNotes?.notes ?? null,
          date: cachedNotes?.date ?? null,
          progress: null,
          error: null,
          errorCode: null,
          checkedAt: Date.now(),
        });
      }
    } catch (error) {
      const code = classifyError(error);
      setState((current) => ({
        ...current,
        phase: "error",
        progress: null,
        error: errorText(error),
        errorCode: code,
        checkedAt: Date.now(),
      }));
      if (previous === "upToDate") {
        // Keep the status calm: offline or GitHub failures stay quiet.
      }
    } finally {
      busyRef.current = false;
    }
  }, [configured, state.phase]);

  useEffect(() => {
    if (!configured || startedRef.current) return;
    startedRef.current = true;
    void checkNow();
  }, [checkNow, configured]);

  useEffect(() => {
    if (!configured) return;
    const timer = window.setInterval(() => {
      void checkNow();
    }, 6 * 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [checkNow, configured]);

  // Background auto-download once a newer version is available.
  useEffect(() => {
    if (!configured || !autoUpdate) return;
    if (state.phase !== "available") return;
    if (!updateRef.current || busyRef.current) return;
    busyRef.current = true;
    void performDownload(updateRef.current).finally(() => {
      busyRef.current = false;
    });
  }, [autoUpdate, configured, performDownload, state.phase]);

  // If an update was downloaded during a previous session and the user chose
  // automatic installs, install it on this launch - unless a turn or command
  // is still running.
  useEffect(() => {
    if (!configured || !autoUpdate) return;
    const pending = pendingAtLaunchRef.current;
    if (!pending || autoInstallTriedRef.current) return;
    if (state.phase !== "available" || state.version !== pending.version) return;
    if (!updateRef.current || busyRef.current) return;
    autoInstallTriedRef.current = true;
    void (async () => {
      let busy = true;
      try {
        busy = await isBusyRef.current();
      } catch {
        busy = true;
      }
      if (busy) {
        autoInstallTriedRef.current = false;
        return;
      }
      busyRef.current = true;
      try {
        const ok = await performDownload(updateRef.current as Update);
        if (!ok) {
          pendingAtLaunchRef.current = null;
          return;
        }
        pendingAtLaunchRef.current = null;
        await installDownloaded();
      } finally {
        busyRef.current = false;
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoUpdate, configured, state.phase, state.version]);

  // If automatic installs are off, a pending update from a previous session
  // should not be installed behind the user's back.
  useEffect(() => {
    if (!autoUpdate && pendingAtLaunchRef.current) {
      pendingAtLaunchRef.current = null;
      removeKey(PENDING_KEY);
    }
  }, [autoUpdate]);

  const installDownloaded = useCallback(async () => {
    const update = updateRef.current;
    if (!update) return;
    setState((current) => ({
      ...current,
      phase: "installing",
      error: null,
      errorCode: null,
    }));
    try {
      // On Windows this launches the signed installer and exits the app.
      await update.install();
      removeKey(PENDING_KEY);
    } catch (error) {
      removeKey(PENDING_KEY);
      pendingAtLaunchRef.current = null;
      setState((current) => ({
        ...current,
        phase: "error",
        error: errorText(error),
        errorCode: classifyError(error),
      }));
    }
  }, []);

  const install = useCallback(async () => {
    const update = updateRef.current;
    if (!update || busyRef.current) return;
    let busy = true;
    try {
      busy = await isBusyRef.current();
    } catch {
      busy = true;
    }
    if (busy) {
      setState((current) => ({
        ...current,
        phase: "error",
        error: "An agent turn or command is still running.",
        errorCode: "busy",
      }));
      return;
    }
    busyRef.current = true;
    try {
      if (!downloadedRef.current) {
        const ok = await performDownload(update);
        if (!ok) return;
      }
      await installDownloaded();
    } finally {
      busyRef.current = false;
    }
  }, [installDownloaded, performDownload]);

  return {
    configured,
    state,
    checkNow,
    install,
  };
}
