import { useEffect, useSyncExternalStore } from "react";

let count = 0;
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) listener();
}

export function holdOverlay() {
  count += 1;
  emit();
  let released = false;
  return () => {
    if (released) return;
    released = true;
    count = Math.max(0, count - 1);
    emit();
  };
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function snapshot() {
  return count > 0;
}

export function useOverlayOpen() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

export function useOverlayHold(active: boolean) {
  useEffect(() => {
    if (!active) return;
    return holdOverlay();
  }, [active]);
}
