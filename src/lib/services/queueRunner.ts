// Queue execution & CLI launch payload helper extracted from +page.svelte.
import { emptyErrorSummary } from "$lib/transfer";
import type { QueueStore } from "$lib/stores/queue.svelte";
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";
import type { QueueJob } from "$lib/types";
import type { CliLaunchPayload } from "./warp";

export async function loadJobIntoTransfer(
  job: QueueJob,
  transfer: TransferStore,
  ui: UiStore,
  scan = true,
): Promise<void> {
  transfer.sourcePath = job.source;
  transfer.destPath = job.dest;
  transfer.mode = job.mode;
  transfer.conflict = job.conflict;
  transfer.folderMode = job.folderMode;
  transfer.throttle = job.throttle;
  transfer.verify = job.verify;
  transfer.verifyMode = job.verifyMode;
  transfer.workers = 0;
  transfer.filter = job.filter ?? "";
  ui.showQueue = false;
  if (scan) {
    await Promise.all([transfer.setSource(job.source), transfer.setDest(job.dest)]);
    transfer.workers = 0;
  }
}

export async function executeQueue(
  queue: QueueStore,
  transfer: TransferStore,
  ui: UiStore,
  options?: { scan?: boolean },
): Promise<boolean> {
  ui.showQueue = false;
  const shouldScan = options?.scan ?? true;
  const batchErrors: string[] = [];
  const combined = await queue.run(async (job) => {
    await loadJobIntoTransfer(job, transfer, ui, shouldScan);
    await transfer.startWarp({ notify: false });
    if (transfer.errorLogs.length > 0) {
      for (const err of transfer.errorLogs) {
        if (batchErrors.length < 500) batchErrors.push(err);
      }
    }
    return transfer.lastSummary ?? emptyErrorSummary("Transfer returned no summary");
  });
  if (combined) {
    transfer.lastSummary = combined;
    transfer.errorLogs = batchErrors;
    if (!combined.cancelled) void transfer.notifyDone(combined);
    return true;
  }
  return false;
}

export function applyCliLaunch(
  payload: CliLaunchPayload,
  transfer: TransferStore,
  queue: QueueStore,
  ui: UiStore,
  callbacks?: {
    onAutoStartSingle?: () => void;
    onStartBatch?: () => void;
    onCompactMode?: (info: {
      mode: "copy" | "move";
      target: string;
      count: number;
      notice: string;
    }) => void;
  },
): string {
  const sources = payload.sources.filter(Boolean);
  const compactMode: "copy" | "move" = payload.mode === "move" ? "move" : "copy";
  ui.showQueue = false;

  if (sources.length === 0) {
    if (payload.compact) {
      callbacks?.onCompactMode?.({
        mode: compactMode,
        target: payload.target,
        count: 0,
        notice: payload.notice ?? "No files to transfer",
      });
    }
    return payload.notice ?? "";
  }

  // If Warp is already running a transfer, append silently to the internal batch
  // runner without interrupting the active transfer or opening any Queue UI.
  if (transfer.isProcessing || queue.isRunning) {
    let added = 0;
    for (const src of sources) {
      const ok = queue.add({
        source: src,
        dest: payload.target || transfer.destPath || src,
        mode:
          payload.mode === "copy" || payload.mode === "move" || payload.mode === "sync"
            ? payload.mode
            : transfer.mode,
        conflict: transfer.conflict,
        folderMode: transfer.folderMode,
        throttle: 0,
        verify: transfer.verify,
        verifyMode: transfer.verifyMode,
        workers: 0,
        filter: transfer.filter || undefined,
      });
      if (ok) added += 1;
    }
    if (payload.compact) {
      callbacks?.onCompactMode?.({
        mode: compactMode,
        target: payload.target || transfer.destPath,
        count: added,
        notice: payload.notice ?? "",
      });
    }
    const base = `Added ${added} item${added === 1 ? "" : "s"}`;
    return payload.notice ? `${base} (${payload.notice})` : base;
  }

  if (payload.mode === "copy" || payload.mode === "move" || payload.mode === "sync") {
    transfer.mode = payload.mode;
  }
  const canAutoStart = !!payload.autoStart && transfer.mode !== "sync" && !!payload.target;

  // Explorer paste / --warp-list: switch to the dedicated compact transfer card
  // and start immediately without pre-scanning the whole tree twice.
  if (payload.compact && payload.target) {
    callbacks?.onCompactMode?.({
      mode: compactMode,
      target: payload.target,
      count: sources.length,
      notice: payload.notice ?? "",
    });
    if (sources.length === 1) {
      const first = sources[0]!;
      transfer.sourcePath = first;
      transfer.destPath = payload.target;
      transfer.sourceInfo = null;
      transfer.destInfo = null;
      transfer.mode = compactMode;
      if (canAutoStart && callbacks?.onAutoStartSingle) {
        callbacks.onAutoStartSingle();
      }
      return payload.notice ?? "";
    }
    queue.clear();
    let added = 0;
    for (const src of sources) {
      const ok = queue.add({
        source: src,
        dest: payload.target,
        mode: compactMode,
        conflict: transfer.conflict,
        folderMode: transfer.folderMode,
        throttle: 0,
        verify: transfer.verify,
        verifyMode: transfer.verifyMode,
        workers: 0,
        filter: transfer.filter || undefined,
      });
      if (ok) added += 1;
    }
    transfer.destPath = payload.target;
    if (canAutoStart && added > 0 && callbacks?.onStartBatch) {
      callbacks.onStartBatch();
    }
    return payload.notice ?? "";
  }

  if (sources.length === 1) {
    const first = sources[0]!;
    const p1 = transfer.setSource(first);
    const p2 = payload.target ? transfer.setDest(payload.target) : Promise.resolve();
    if (canAutoStart && callbacks?.onAutoStartSingle) {
      void Promise.all([p1, p2]).then(() => callbacks.onAutoStartSingle?.());
      return payload.notice ?? `Starting ${transfer.mode} for ${first}`;
    }
    return payload.notice ?? `Loaded ${first}`;
  }

  // Non-compact multi-select (--source without destination): load the first item
  // cleanly into the setup form without ever opening a Queue drawer.
  void transfer.setSource(sources[0]!);
  if (payload.target) void transfer.setDest(payload.target);
  return payload.notice ?? `Loaded ${sources[0]!}`;
}
