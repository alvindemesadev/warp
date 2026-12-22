// Transfer-related helpers — extracted from +page.svelte for testability.
// Types live in ./types (single source of truth); re-exported for compat.
import type { Mode, Conflict, WarpSummary } from "./types";

export type { Mode, Conflict };

/** Construct a failed WarpSummary when a transfer cannot start or returns no result. */
export function emptyErrorSummary(errorMessage: string): WarpSummary {
  return {
    totalFiles: 0,
    transferred: 0,
    skipped: 0,
    failed: 0,
    durationMs: 0,
    bytesTransferred: 0,
    cancelled: false,
    errorCode: -1,
    errorMessage,
    verified: false,
    verifyMismatches: 0,
  };
}

/** Clamp custom speed to 1..500, 0 = unlimited. */
export function normalizeThrottleInput(v: number): number {
  if (!Number.isFinite(v)) return 50;
  if (v <= 0) return 0;
  return Math.min(500, Math.max(1, Math.round(v)));
}

/** OneDrive / network heuristic. */
export function isSpecialPath(p: string): string | null {
  const lower = p.toLowerCase();
  if (lower.includes("onedrive")) return "OneDrive path — ensure files are downloaded locally";
  if (p.startsWith("\\\\")) return "Network path — speed may be limited";
  return null;
}
