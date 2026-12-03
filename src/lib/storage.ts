// Storage helpers with validation — never trust localStorage.
// Corrupt JSON or old schema should not crash the app; we clear the bad key and return fallback.
// Types live in ./types (single source of truth); re-exported for compat.
// Phase 2.4: zod schemas + versioned persistence `{ v: 1, data: [...] }` with backwards compat.

import { z } from "zod";
import type { Mode, Conflict, RecentEntry, QueueJob } from "./types";

export type { Mode, Conflict, RecentEntry, QueueJob };

const STORAGE_VERSION = 1;

const ModeSchema = z.enum(["copy", "move", "sync"]);

const RecentEntrySchema = z.object({
  source: z.string(),
  dest: z.string(),
  mode: ModeSchema,
  transferred: z.number().finite(),
  bytes: z.number().finite(),
  duration_ms: z.number().finite(),
  timestamp: z.number().finite(),
});

const QueueJobSchema = z.object({
  id: z.string(),
  source: z.string().min(1),
  dest: z.string().min(1),
  mode: ModeSchema,
  conflict: z.enum(["overwrite", "skip"]),
  folderMode: z.enum(["into", "merge"]),
  throttle: z.number().finite().min(0).max(500),
  verify: z.boolean(),
  verifyMode: z.enum(["structural", "hash"]),
  workers: z.number().int().min(0).max(8).optional(),
  filter: z.string().optional(),
});

export function isValidQueueJob(v: unknown): v is QueueJob {
  return QueueJobSchema.safeParse(v).success;
}

export function isValidRecentEntry(v: unknown): v is RecentEntry {
  return RecentEntrySchema.safeParse(v).success;
}

function unwrapVersioned<T>(parsed: unknown, validate: (v: unknown) => boolean): T[] {
  if (Array.isArray(parsed)) return parsed.filter(validate) as T[];
  if (
    parsed &&
    typeof parsed === "object" &&
    "v" in (parsed as Record<string, unknown>) &&
    "data" in (parsed as Record<string, unknown>)
  ) {
    const o = parsed as Record<string, unknown>;
    if (o["v"] === STORAGE_VERSION && Array.isArray(o["data"])) {
      return (o["data"] as unknown[]).filter(validate) as T[];
    }
    // Unknown version — treat as corrupt, caller will clear
    return [];
  }
  return [];
}

function isVersionedArray(parsed: unknown): boolean {
  return (
    !!parsed &&
    typeof parsed === "object" &&
    "v" in (parsed as Record<string, unknown>) &&
    "data" in (parsed as Record<string, unknown>)
  );
}

export function loadRecent(): RecentEntry[] {
  try {
    const raw = localStorage.getItem("warp-recent");
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    const valid = unwrapVersioned<RecentEntry>(parsed, isValidRecentEntry);
    if (valid.length === 0) {
      const wasArray = Array.isArray(parsed);
      const wasVersioned = isVersionedArray(parsed);
      const hadItems = wasArray
        ? parsed.length > 0
        : wasVersioned
          ? ((parsed as { data: unknown[] }).data?.length ?? 0) > 0
          : false;
      if (hadItems) localStorage.removeItem("warp-recent");
    }
    if (!Array.isArray(parsed) && !isVersionedArray(parsed))
      throw new Error("not array nor versioned");
    return valid;
  } catch {
    try {
      localStorage.removeItem("warp-recent");
    } catch {}
    return [];
  }
}

export function saveRecentEntries(entries: RecentEntry[]): void {
  try {
    localStorage.setItem("warp-recent", JSON.stringify({ v: STORAGE_VERSION, data: entries }));
  } catch {}
}

export function loadQueue(): QueueJob[] {
  try {
    const raw = localStorage.getItem("warp-queue");
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    const valid = unwrapVersioned<QueueJob>(parsed, isValidQueueJob);
    if (valid.length === 0) {
      const wasArray = Array.isArray(parsed);
      const wasVersioned = isVersionedArray(parsed);
      const hadItems = wasArray
        ? parsed.length > 0
        : wasVersioned
          ? ((parsed as { data: unknown[] }).data?.length ?? 0) > 0
          : false;
      if (hadItems) localStorage.removeItem("warp-queue");
    }
    if (!Array.isArray(parsed) && !isVersionedArray(parsed)) throw new Error("not versioned");
    return valid;
  } catch {
    try {
      localStorage.removeItem("warp-queue");
    } catch {}
    return [];
  }
}

export function saveQueue(jobs: QueueJob[]): void {
  try {
    localStorage.setItem("warp-queue", JSON.stringify({ v: STORAGE_VERSION, data: jobs }));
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
