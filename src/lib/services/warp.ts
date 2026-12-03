import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CompareSummary, PathInfo, WarpProgress, WarpSummary } from "$lib/types";

export async function getPathInfo(path: string): Promise<PathInfo> {
  return invoke<PathInfo>("get_path_info", { path });
}

export async function warpFileOp(args: {
  source: string;
  destination: string;
  mode: string;
  conflict: string;
  folderMode: string;
  throttle: number;
  verify: boolean;
  workers: number;
  filter?: string | undefined;
  verifyMode?: string | undefined;
}): Promise<WarpSummary> {
  return invoke<WarpSummary>("warp_file_op", {
    ...args,
    verifyMode: args.verifyMode ?? "structural",
  });
}

export async function cancelWarp(): Promise<void> {
  return invoke("cancel_warp");
}

export async function pauseWarp(paused: boolean): Promise<void> {
  return invoke("pause_warp", { paused });
}

/** Reverse the last Move or backed-up Sync using the 7-day trash log. */
export async function undoLast(): Promise<string> {
  return invoke<string>("undo_last");
}

/** Quick write-speed probe for the destination (MB/s), or null if unavailable. */
export async function checkHealth(path: string): Promise<number | null> {
  return invoke<number | null>("check_health", { path });
}

/** True when the app was launched with --portable (no installer, no self-update). */
export async function portableMode(): Promise<boolean> {
  return invoke<boolean>("portable_mode");
}

/** Read-only dry run: what a transfer would copy, skip, or delete. */
export async function compareTransfer(args: {
  source: string;
  destination: string;
  mode: string;
  folderMode: string;
  filter?: string | undefined;
}): Promise<CompareSummary> {
  return invoke<CompareSummary>("compare_transfer", { ...args });
}

export async function listenHealthWarning(cb: (slow: boolean) => void): Promise<WarpEventUnlisten> {
  return listen<{ slow: boolean; mbps: number }>("warp-health-warning", ({ payload }) =>
    cb(payload.slow),
  );
}

export type WarpEventUnlisten = () => void;

export async function listenWarpProgress(
  cb: (p: WarpProgress) => void,
): Promise<WarpEventUnlisten> {
  return listen<WarpProgress>("warp-progress", ({ payload }) => cb(payload));
}

export async function listenWarpError(cb: (msg: string) => void): Promise<WarpEventUnlisten> {
  return listen<string>("warp-error", ({ payload }) => cb(payload));
}

export async function listenWarpVerifying(cb: () => void): Promise<WarpEventUnlisten> {
  return listen("warp-verifying", () => cb());
}
