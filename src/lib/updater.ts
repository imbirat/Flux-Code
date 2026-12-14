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

export type UpdateState = {
  phase: UpdatePhase;
  version: string | null;
  notes: string | null;
  date: string | null;
  progress: number | null;
  error: string | null;
  checkedAt: number | null;
};

const initial: UpdateState = {
  phase: "idle",
  version: null,
  notes: null,
  date: null,
  progress: null,
  error: null,
  checkedAt: null,
};

export function useUpdater({
  app,
  autoUpdate,
  canInstall,
}: {
  app: AppInfo;
  autoUpdate: boolean;
  canInstall: boolean;
}) {
  const configured = !!app.updatesUrl;
  const [state, setState] = useState<UpdateState>(initial);
  const updateRef = useRef<Update | null>(null);
  const busyRef = useRef(false);
  const startedRef = useRef(false);

  const download = useCallback(async (update: Update) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setState((current) => ({
      ...current,
      phase: "downloading",
      progress: 0,
      error: null,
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
      setState((current) => ({
        ...current,
        phase: "ready",
        progress: 100,
      }));
    } catch (error) {
      setState((current) => ({
        ...current,
        phase: "error",
        progress: null,
        error: error instanceof Error ? error.message : String(error),
      }));
    } finally {
      busyRef.current = false;
    }
  }, []);

  const checkNow = useCallback(async () => {
    if (!configured || busyRef.current) return;
    busyRef.current = true;
    setState((current) => ({
      ...current,
      phase: "checking",
      error: null,
    }));
    try {
      const update = await check();
      if (update) {
        updateRef.current = update;
        setState({
          phase: "available",
          version: update.version,
          notes: update.body ?? null,
          date: update.date ?? null,
          progress: null,
          error: null,
          checkedAt: Date.now(),
        });
      } else {
        setState({
          phase: "upToDate",
          version: null,
          notes: null,
          date: null,
          progress: null,
          error: null,
          checkedAt: Date.now(),
        });
      }
    } catch (error) {
      setState((current) => ({
        ...current,
        phase: "error",
        error: error instanceof Error ? error.message : String(error),
        checkedAt: Date.now(),
      }));
    } finally {
      busyRef.current = false;
    }
  }, [configured]);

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

  useEffect(() => {
    if (!configured || !autoUpdate || !canInstall) return;
    if (state.phase !== "available") return;
    if (!updateRef.current || busyRef.current) return;
    void download(updateRef.current);
  }, [autoUpdate, canInstall, configured, download, state.phase]);

  const install = useCallback(async () => {
    const update = updateRef.current;
    if (!update || busyRef.current) return;
    busyRef.current = true;
    setState((current) => ({ ...current, phase: "installing", error: null }));
    try {
      await update.install();
    } catch (error) {
      busyRef.current = false;
      setState((current) => ({
        ...current,
        phase: "error",
        error: error instanceof Error ? error.message : String(error),
      }));
    }
  }, []);

  return {
    configured,
    state,
    checkNow,
    install,
    canInstall,
  };
}
