/// <reference types="svelte" />
// Transfer store — single job state + progress. Svelte 5 runes ($state/$derived) via class.
// Extracted from +page.svelte:32-... for Phase 2.

import { basename } from "$lib/format";
import { loadRecent as loadRecentEntries, saveRecentEntries as persistRecent } from "$lib/storage";
import { emptyErrorSummary } from "$lib/transfer";
import { notifyTransferDone } from "$lib/services/notify";
import type {
  Mode,
  Conflict,
  FolderMode,
  VerifyMode,
  PathInfo,
  WarpProgress,
  WarpSummary,
  RecentEntry,
} from "$lib/types";
import {
  getOverlappingPath,
  isCrossDriveMove,
  canStartTransfer,
  getStartLabel,
} from "$lib/services/validation";
import {
  getPathInfo,
  warpFileOp,
  cancelWarp as cancelWarpInvoke,
  pauseWarp,
  checkHealth,
} from "$lib/services/warp";
export class TransferStore {
  sourcePath = $state("");
  destPath = $state("");
  sourceInfo = $state<PathInfo | null>(null);
  destInfo = $state<PathInfo | null>(null);
  mode = $state<Mode>("copy");
  conflict = $state<Conflict>("overwrite");
  folderMode = $state<FolderMode>("into");
  throttle = $state(0);
  verify = $state(false);
  verifyMode = $state<VerifyMode>("structural");
  workers = $state(0);
  filter = $state("");
  customSpeed = $state(false);
  customSpeedValue = $state(50);

  progress = $state(0);
  currentFile = $state("");
  speed = $state("");
  filesDone = $state(0);
  filesTotal = $state(0);
  bytesDone = $state(0);
  totalBytes = $state(0);
  etaSeconds = $state(0);
  transferredFiles = $state<string[]>([]);
  liveWorkers = $state(0);
  shardsDone = $state(0);
  shardsTotal = $state(0);
  paused = $state(false);
  slowDrive = $state(false);

  isProcessing = $state(false);
  isScanning = $state(false);
  isScanningDest = $state(false);
  isVerifying = $state(false);
  isIndeterminate = $state(false);
  lastSummary = $state<WarpSummary | null>(null);
  errorLogs = $state<string[]>([]);
  recentTransfers = $state<RecentEntry[]>([]);

  _runId = 0;
  _srcScanId = 0;
  _dstScanId = 0;

  overlappingPath = $derived.by(() =>
    getOverlappingPath(this.sourcePath, this.destPath, this.folderMode),
  );
  crossDriveMove = $derived.by(() => isCrossDriveMove(this.mode, this.sourceInfo, this.destInfo));
  canStart = $derived.by(() =>
    canStartTransfer(
      this.sourcePath,
      this.destPath,
      this.isProcessing,
      this.sourceInfo,
      this.destInfo,
      this.overlappingPath,
    ),
  );
  startLabel = $derived.by(() =>
    getStartLabel(
      this.sourcePath,
      this.destPath,
      this.sourceInfo,
      this.destInfo,
      this.overlappingPath,
      this.mode,
    ),
  );

  syncSpeedMode(t: number) {
    const isPreset = [0, 100, 25, 5].includes(t);
    this.customSpeed = t > 0 && !isPreset;
    if (this.customSpeed) this.customSpeedValue = t;
  }

  resetTransferOnly() {
    this.sourcePath = this.destPath = "";
    this.sourceInfo = this.destInfo = null;
    this.progress = 0;
    this.speed = "";
    this.currentFile = "";
    this.filesDone = this.filesTotal = 0;
    this.bytesDone = this.totalBytes = 0;
    this.etaSeconds = 0;
    this.transferredFiles = [];
    this.isProcessing = false;
    this.isScanning = false;
    this.isScanningDest = false;
    this.isVerifying = false;
    this.isIndeterminate = false;
    this.lastSummary = null;
    this.errorLogs = [];
    this.paused = false;
    this.slowDrive = false;
    this.liveWorkers = 0;
    this.shardsDone = 0;
    this.shardsTotal = 0;
  }

  async setSource(p: string) {
    const scanId = ++this._srcScanId;
    this.sourcePath = p;
    this.sourceInfo = null;
    if (!p) {
      this.isScanning = false;
      return;
    }
    this.isScanning = true;
    try {
      const info = await getPathInfo(p);
      if (scanId !== this._srcScanId) return;
      this.sourceInfo = info;
      if (this.workers !== 0 && (info.removable || p.startsWith("\\\\"))) {
        this.workers = 0;
      }
    } catch {
      if (scanId !== this._srcScanId) return;
      this.sourceInfo = null;
      if (this.workers !== 0 && p.startsWith("\\\\")) {
        this.workers = 0;
      }
    }
    if (scanId === this._srcScanId) this.isScanning = false;
  }

  async setDest(p: string) {
    const scanId = ++this._dstScanId;
    this.destPath = p;
    this.destInfo = null;
    if (!p) {
      this.isScanningDest = false;
      this.slowDrive = false;
      return;
    }
    this.isScanningDest = true;
    try {
      const info = await getPathInfo(p);
      if (scanId !== this._dstScanId) return;
      this.destInfo = info;
      if (this.workers !== 0 && (info.removable || p.startsWith("\\\\"))) {
        this.workers = 0;
      }
    } catch {
      if (scanId !== this._dstScanId) return;
      this.destInfo = null;
      if (this.workers !== 0 && p.startsWith("\\\\")) {
        this.workers = 0;
      }
    }
    // Preview the same health probe the transfer engine uses, so a slow
    // destination is visible before the job starts as well as during it.
    try {
      const mbps = await checkHealth(p);
      if (scanId !== this._dstScanId) return;
      this.slowDrive = mbps !== null && mbps < 10;
    } catch {
      if (scanId !== this._dstScanId) return;
      this.slowDrive = false;
    }
    if (scanId === this._dstScanId) this.isScanningDest = false;
  }

  swapPaths() {
    const tmpPath = this.sourcePath;
    const tmpInfo = this.sourceInfo;
    this.sourcePath = this.destPath;
    this.sourceInfo = this.destInfo;
    this.destPath = tmpPath;
    this.destInfo = tmpInfo;
  }

  async browseSource() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Source Folder",
    });
    if (selected && typeof selected === "string") this.setSource(selected);
  }

  async browseDest() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Destination Folder",
    });
    if (selected && typeof selected === "string") this.setDest(selected);
  }

  handleProgress(payload: WarpProgress) {
    this.progress = payload.percentage;
    this.currentFile = basename(payload.currentFile);
    if (payload.speed) this.speed = payload.speed;
    this.filesDone = payload.filesDone;
    this.filesTotal = payload.filesTotal;
    this.bytesDone = payload.bytesDone;
    this.totalBytes = payload.totalBytes;
    this.isIndeterminate = payload.indeterminate;
    this.liveWorkers = payload.activeWorkers ?? 0;
    this.shardsDone = payload.shardsDone ?? 0;
    this.shardsTotal = payload.shardsTotal ?? 0;
    const currentName = payload.currentFile ? basename(payload.currentFile) : "";
    if (currentName && this.transferredFiles[0] !== currentName) {
      this.transferredFiles = [currentName, ...this.transferredFiles].slice(0, 20);
    }
    if (!payload.indeterminate && payload.bytesPerSec > 0 && payload.totalBytes > 0) {
      const remaining = Math.max(0, payload.totalBytes - payload.bytesDone);
      this.etaSeconds = Math.round(remaining / payload.bytesPerSec);
    } else {
      this.etaSeconds = 0;
    }
  }

  handleWarpError(payload: string) {
    if (this.errorLogs.length < 500) {
      this.errorLogs.push(payload);
    } else if (this.errorLogs.length === 500) {
      this.errorLogs.push("…additional errors truncated (see %TEMP%\\warp.log)");
    }
  }

  handleWarpVerifying() {
    this.isVerifying = true;
    this.currentFile = "Verifying...";
  }

  handleHealthWarning(slow: boolean) {
    this.slowDrive = slow;
  }

  initFromStorage() {
    this.recentTransfers = loadRecentEntries();
  }

  saveRecent(entry: RecentEntry) {
    const updated = [entry, ...this.recentTransfers].slice(0, 5);
    this.recentTransfers = updated;
    persistRecent(updated);
  }

  loadRecent(entry: RecentEntry) {
    this.setSource(entry.source);
    this.setDest(entry.dest);
    this.mode = entry.mode;
  }

  async notifyDone(s: WarpSummary) {
    await notifyTransferDone(this.mode, s);
  }

  async startWarp(options?: { onSuccess?: (s: WarpSummary) => void }) {
    if (!this.sourcePath || !this.destPath || this.isProcessing) return;
    const id = ++this._runId;
    this.isProcessing = true;
    this.progress = 0;
    this.speed = "";
    this.filesDone = 0;
    this.filesTotal = 0;
    this.bytesDone = 0;
    this.totalBytes = 0;
    this.etaSeconds = 0;
    this.transferredFiles = [];
    this.isVerifying = false;
    this.currentFile = "Scanning...";
    this.lastSummary = null;
    this.errorLogs = [];
    this.paused = false;
    this.slowDrive = false;
    this.liveWorkers = 0;
    this.shardsDone = 0;
    this.shardsTotal = 0;
    try {
      const s = await warpFileOp({
        source: this.sourcePath,
        destination: this.destPath,
        mode: this.mode,
        conflict: this.conflict,
        folderMode: this.folderMode,
        throttle: this.throttle,
        verify: this.verify,
        verifyMode: this.verifyMode,
        workers: this.workers,
        filter: this.filter || undefined,
      });
      if (id !== this._runId) return;
      this.lastSummary = s;
      if (!s.cancelled) {
        this.progress = 100;
        this.currentFile = "";
        this.isIndeterminate = false;
        this.saveRecent({
          source: this.sourcePath,
          dest: this.destPath,
          mode: this.mode,
          transferred: s.transferred,
          bytes: s.bytesTransferred,
          duration_ms: s.durationMs,
          timestamp: Date.now(),
        });
        this.notifyDone(s);
        options?.onSuccess?.(s);
      } else {
        this.progress = 0;
        this.isIndeterminate = false;
      }
    } catch (err) {
      if (id !== this._runId) return;
      this.lastSummary = emptyErrorSummary(`Could not start the transfer: ${String(err)}`);
      this.isIndeterminate = false;
    } finally {
      if (id === this._runId) {
        this.isProcessing = false;
        this.isVerifying = false;
      }
    }
  }

  async cancelTransfer() {
    this.currentFile = "Cancelling...";
    this.paused = false;
    try {
      await cancelWarpInvoke();
    } catch (err) {
      console.warn("cancelWarp failed:", err);
    }
  }

  async togglePause() {
    const next = !this.paused;
    try {
      await pauseWarp(next);
      this.paused = next;
    } catch (err) {
      console.warn("pauseWarp failed:", err);
    }
  }

  currentJobConfig(): {
    source: string;
    dest: string;
    mode: Mode;
    conflict: Conflict;
    folderMode: FolderMode;
    throttle: number;
    verify: boolean;
    verifyMode: VerifyMode;
    workers?: number | undefined;
    filter?: string | undefined;
  } {
    return {
      source: this.sourcePath,
      dest: this.destPath,
      mode: this.mode,
      conflict: this.conflict,
      folderMode: this.folderMode,
      throttle: this.throttle,
      verify: this.verify,
      verifyMode: this.verifyMode,
      workers: this.workers,
      filter: this.filter || undefined,
    };
  }
}

export const transfer = new TransferStore();
