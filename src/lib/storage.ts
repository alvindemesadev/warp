// Storage helpers with runtime validation — never trust localStorage.
// Corrupt JSON or old schema is cleared cleanly and returns fallback.
// Lightweight manual type guards replace zod (~60 KB smaller client bundle).

import type { Mode, Conflict, FolderMode, VerifyMode, RecentEntry, QueueJob } from "./types";

export type { Mode, Conflict, RecentEntry, QueueJob };

const STORAGE_VERSION = 1;

export type UserPrefs = {
  mode: Mode;
  conflict: Conflict;
  folderMode: FolderMode;
  verify: boolean;
  verifyMode: VerifyMode;
  workers: number;
  throttle: number;
  customSpeed: boolean;
  customSpeedValue: number;
  filter: string;
};

function isFiniteNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

function isMode(v: unknown): v is Mode {
  return v === "copy" || v === "move" || v === "sync";
}

function isConflict(v: unknown): v is Conflict {
  return v === "overwrite" || v === "skip";
}

function isFolderMode(v: unknown): v is FolderMode {
  return v === "into" || v === "merge";
}

function isVerifyMode(v: unknown): v is VerifyMode {
  return v === "structural" || v === "hash";
}

export function isValidQueueJob(v: unknown): v is QueueJob {
  if (!v || typeof v !== "object") return false;
  const o = v as Record<string, unknown>;
  return (
    typeof o["id"] === "string" &&
    typeof o["source"] === "string" &&
    o["source"].length > 0 &&
    typeof o["dest"] === "string" &&
    o["dest"].length > 0 &&
    isMode(o["mode"]) &&
    isConflict(o["conflict"]) &&
    isFolderMode(o["folderMode"]) &&
    isFiniteNumber(o["throttle"]) &&
    o["throttle"] >= 0 &&
    o["throttle"] <= 500 &&
    typeof o["verify"] === "boolean" &&
    isVerifyMode(o["verifyMode"]) &&
    (o["workers"] === undefined ||
      (isFiniteNumber(o["workers"]) &&
        Number.isInteger(o["workers"]) &&
        o["workers"] >= 0 &&
        o["workers"] <= 8)) &&
    (o["filter"] === undefined || typeof o["filter"] === "string")
  );
}

export function isValidRecentEntry(v: unknown): v is RecentEntry {
  if (!v || typeof v !== "object") return false;
  const o = v as Record<string, unknown>;
  return (
    typeof o["source"] === "string" &&
    typeof o["dest"] === "string" &&
    isMode(o["mode"]) &&
    isFiniteNumber(o["transferred"]) &&
    isFiniteNumber(o["bytes"]) &&
    isFiniteNumber(o["duration_ms"]) &&
    isFiniteNumber(o["timestamp"])
  );
}

function isVersionedArray(parsed: unknown): parsed is { v: unknown; data: unknown } {
  return !!parsed && typeof parsed === "object" && "v" in parsed && "data" in parsed;
}

function loadVersionedList<T>(key: string, validate: (v: unknown) => v is T): T[] {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);

    let items: unknown[] | null = null;
    if (Array.isArray(parsed)) {
      items = parsed;
    } else if (isVersionedArray(parsed)) {
      if (parsed.v === STORAGE_VERSION && Array.isArray(parsed.data)) {
        items = parsed.data;
      } else {
        localStorage.removeItem(key);
        return [];
      }
    } else {
      localStorage.removeItem(key);
      return [];
    }

    const valid = items.filter(validate);
    if (valid.length === 0 && items.length > 0) {
      localStorage.removeItem(key);
    }
    return valid;
  } catch {
    try {
      localStorage.removeItem(key);
    } catch {}
    return [];
  }
}

export function loadRecent(): RecentEntry[] {
  return loadVersionedList("warp-recent", isValidRecentEntry);
}

export function saveRecentEntries(entries: RecentEntry[]): void {
  try {
    localStorage.setItem("warp-recent", JSON.stringify({ v: STORAGE_VERSION, data: entries }));
  } catch {}
}

export function loadQueue(): QueueJob[] {
  return loadVersionedList("warp-queue", isValidQueueJob);
}

export function saveQueue(jobs: QueueJob[]): void {
  try {
    localStorage.setItem("warp-queue", JSON.stringify({ v: STORAGE_VERSION, data: jobs }));
  } catch {}
}

export function loadPrefs(): Partial<UserPrefs> {
  try {
    const raw = localStorage.getItem("warp-prefs");
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return {};
    const o = parsed as Record<string, unknown>;
    const out: Partial<UserPrefs> = {};
    if (isMode(o["mode"])) out.mode = o["mode"];
    if (isConflict(o["conflict"])) out.conflict = o["conflict"];
    if (isFolderMode(o["folderMode"])) out.folderMode = o["folderMode"];
    if (typeof o["verify"] === "boolean") out.verify = o["verify"];
    if (isVerifyMode(o["verifyMode"])) out.verifyMode = o["verifyMode"];
    if (isFiniteNumber(o["workers"]) && Number.isInteger(o["workers"])) {
      out.workers = Math.min(8, Math.max(0, o["workers"]));
    }
    if (isFiniteNumber(o["throttle"])) out.throttle = normalizeThrottle(o["throttle"]);
    if (typeof o["customSpeed"] === "boolean") out.customSpeed = o["customSpeed"];
    if (isFiniteNumber(o["customSpeedValue"])) {
      out.customSpeedValue = Math.min(500, Math.max(1, Math.round(o["customSpeedValue"])));
    }
    if (typeof o["filter"] === "string") out.filter = o["filter"].slice(0, 500);
    return out;
  } catch {
    try {
      localStorage.removeItem("warp-prefs");
    } catch {}
    return {};
  }
}

export function savePrefs(prefs: UserPrefs): void {
  try {
    localStorage.setItem("warp-prefs", JSON.stringify(prefs));
  } catch {}
}

export function normalizeThrottle(v: unknown): number {
  const n = typeof v === "number" ? v : parseInt(String(v), 10);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.min(500, Math.max(0, Math.round(n)));
}

export type NotifyPref = "ask" | "always" | "never";

export function getNotifyPref(): NotifyPref {
  try {
    const raw = localStorage.getItem("warp-notify-pref");
    if (raw === "always" || raw === "never" || raw === "ask") return raw;
  } catch {}
  return "ask";
}

export function setNotifyPref(pref: NotifyPref): void {
  try {
    localStorage.setItem("warp-notify-pref", pref);
  } catch {}
}
