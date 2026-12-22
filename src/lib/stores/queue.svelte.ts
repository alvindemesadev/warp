/// <reference types="svelte" />
// Queue store — sequential multi-job runs with validated persistence.

import { loadQueue, saveQueue } from "$lib/storage";
import { emptyErrorSummary } from "$lib/transfer";
import type { QueueJob, WarpSummary } from "$lib/types";

export type QueueJobStatus = "pending" | "running" | "done" | "failed" | "cancelled";

const MAX_QUEUE_JOBS = 50;

function sameJob(a: QueueJob, b: QueueJob): boolean {
  return a.source === b.source && a.dest === b.dest && a.mode === b.mode;
}

function newId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

export class QueueStore {
  jobs = $state<QueueJob[]>([]);
  isRunning = $state(false);
  /** 1-based index of the job currently executing (0 when idle). */
  index = $state(0);
  total = $state(0);
  results = $state<WarpSummary[]>([]);
  statuses = $state<Record<string, QueueJobStatus>>({});

  initFromStorage() {
    this.jobs = loadQueue();
  }

  add(job: Omit<QueueJob, "id">): boolean {
    if (this.jobs.length >= MAX_QUEUE_JOBS) return false;
    const candidate = job as QueueJob;
    if (this.jobs.some((j) => sameJob(j, candidate))) return false;
    this.jobs.push({ ...candidate, id: newId() });
    saveQueue(this.jobs);
    return true;
  }

  move(from: number, to: number) {
    if (this.isRunning) return;
    if (from < 0 || from >= this.jobs.length || to < 0 || to >= this.jobs.length || from === to)
      return;
    const [item] = this.jobs.splice(from, 1);
    if (!item) return;
    this.jobs.splice(to, 0, item);
    saveQueue(this.jobs);
  }

  remove(id: string) {
    if (this.isRunning) return;
    this.jobs = this.jobs.filter((j) => j.id !== id);
    saveQueue(this.jobs);
  }

  clear() {
    if (this.isRunning) return;
    this.jobs = [];
    this.statuses = {};
    saveQueue(this.jobs);
  }

  removeCompleted() {
    if (this.isRunning) return;
    this.jobs = this.jobs.filter((j) => this.statuses[j.id] !== "done");
    saveQueue(this.jobs);
  }

  /** Run a snapshot of the queue sequentially using the provided executor. */
  async run(exec: (job: QueueJob) => Promise<WarpSummary>): Promise<WarpSummary | null> {
    if (this.isRunning || this.jobs.length === 0) return null;
    this.isRunning = true;
    this.index = 0;
    this.total = this.jobs.length;
    this.results = [];
    this.statuses = {};
    const snapshot = [...this.jobs];
    for (const j of snapshot) this.statuses[j.id] = "pending";
    try {
      for (const job of snapshot) {
        this.index += 1;
        this.statuses[job.id] = "running";
        let summary: WarpSummary;
        try {
          summary = await exec(job);
        } catch (e) {
          summary = emptyErrorSummary(`Queue job failed: ${String(e)}`);
        }
        this.results.push(summary);
        this.statuses[job.id] = summary.cancelled
          ? "cancelled"
          : summary.failed > 0 || summary.errorMessage
            ? "failed"
            : "done";
        if (summary.cancelled) break;
      }
      // Keep failed, cancelled, and unrun jobs in the queue; auto-remove completed jobs.
      this.jobs = this.jobs.filter((j) => this.statuses[j.id] !== "done");
      saveQueue(this.jobs);
      return this.aggregate();
    } finally {
      this.isRunning = false;
    }
  }

  /** Combined summary shown once the whole queue finishes. */
  aggregate(): WarpSummary | null {
    const results = this.results;
    if (results.length === 0) return null;
    const sum = (pick: (s: WarpSummary) => number) => results.reduce((n, s) => n + pick(s), 0);
    const errors = results
      .map((s) => s.errorMessage)
      .filter((m): m is string => !!m)
      .join(" | ");
    return {
      totalFiles: sum((s) => s.totalFiles),
      transferred: sum((s) => s.transferred),
      skipped: sum((s) => s.skipped),
      failed: sum((s) => s.failed),
      durationMs: sum((s) => s.durationMs),
      bytesTransferred: sum((s) => s.bytesTransferred),
      cancelled: results.some((s) => s.cancelled),
      errorCode: results.some((s) => s.errorCode >= 8)
        ? Math.max(...results.map((s) => s.errorCode))
        : results.some((s) => s.errorCode < 0)
          ? -1
          : 0,
      errorMessage: errors,
      verified: results.every((s) => s.verified),
      verifyMismatches: sum((s) => s.verifyMismatches),
      ...(results.reduce((w, s) => Math.max(w, s.workersUsed ?? 0), 0) > 0
        ? { workersUsed: results.reduce((w, s) => Math.max(w, s.workersUsed ?? 0), 0) }
        : {}),
      retriedOk: sum((s) => s.retriedOk ?? 0),
      verifyMode: results[results.length - 1]?.verifyMode ?? "",
    };
  }
}

export const queue = new QueueStore();
