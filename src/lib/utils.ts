export function cn(...values: Array<string | false | null | undefined>) {
  return values.filter(Boolean).join(" ");
}

export function basename(path: string) {
  const clean = path.replace(/[\\/]+$/, "");
  const index = Math.max(clean.lastIndexOf("/"), clean.lastIndexOf("\\"));
  return index === -1 ? clean : clean.slice(index + 1);
}

export function dirname(path: string) {
  const clean = path.replace(/[\\/]+$/, "");
  const index = Math.max(clean.lastIndexOf("/"), clean.lastIndexOf("\\"));
  return index <= 0 ? clean : clean.slice(0, index);
}

export function relativePath(root: string, path: string) {
  if (!path) return "";
  const normalizedRoot = root.replace(/\\/g, "/").replace(/\/+$/, "");
  const normalizedPath = path.replace(/\\/g, "/");
  if (
    normalizedPath.toLowerCase().startsWith(normalizedRoot.toLowerCase() + "/")
  ) {
    return normalizedPath.slice(normalizedRoot.length + 1);
  }
  return path;
}

export function formatBytes(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  const exponent = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    units.length - 1,
  );
  const value = bytes / 1024 ** exponent;
  return `${value >= 10 || exponent === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[exponent]}`;
}

export function formatDuration(ms: number) {
  if (!Number.isFinite(ms) || ms < 0) return "0s";
  if (ms < 1000) return "<1s";
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  if (minutes < 60) return rest ? `${minutes}m ${rest}s` : `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  return `${hours}h ${minutes % 60}m`;
}

export function formatTime(timestamp: number) {
  return new Date(timestamp).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
}

export function formatDate(timestamp: number) {
  return new Date(timestamp).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
}

export function dayKey(timestamp: number) {
  const date = new Date(timestamp);
  return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;
}

export function groupLabel(
  timestamp: number,
  labels: { today: string; yesterday: string; week: string; older: string },
) {
  const now = new Date();
  const date = new Date(timestamp);
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const target = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  const diff = Math.round((start.getTime() - target.getTime()) / 86_400_000);
  if (diff <= 0) return labels.today;
  if (diff === 1) return labels.yesterday;
  if (diff <= 7) return labels.week;
  return labels.older;
}

export function formatTokens(tokens: number) {
  if (tokens >= 1_000_000) {
    const value = tokens / 1_000_000;
    return `${value >= 10 ? value.toFixed(0) : value.toFixed(1)}M`;
  }
  if (tokens >= 1000) {
    const value = tokens / 1000;
    return `${value >= 10 ? value.toFixed(0) : value.toFixed(1)}k`;
  }
  return `${Math.max(0, Math.round(tokens))}`;
}

export function clamp(value: number, min: number, max: number) {
  return Math.min(max, Math.max(min, value));
}

export function isMac() {
  return navigator.platform.toLowerCase().includes("mac");
}

export function modKey() {
  return isMac() ? "⌘" : "Ctrl";
}

export function uid() {
  return crypto.randomUUID();
}

export function sleep(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function escapeRegExp(value: string) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function fuzzyMatch(text: string, query: string) {
  const haystack = text.toLowerCase();
  const needle = query.toLowerCase();
  if (!needle) return true;
  let index = 0;
  for (const char of needle) {
    index = haystack.indexOf(char, index);
    if (index === -1) return false;
    index += 1;
  }
  return true;
}

export function prettyJson(value: unknown) {
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function lastFolders(
  folders: string[],
  current?: string | null,
  max = 5,
) {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const folder of [current ?? "", ...folders]) {
    const key = folder.toLowerCase();
    if (!folder || seen.has(key)) continue;
    seen.add(key);
    out.push(folder);
    if (out.length >= max) break;
  }
  return out;
}

export function truncate(value: string, max: number) {
  if (value.length <= max) return value;
  return `${value.slice(0, max - 1)}…`;
}
