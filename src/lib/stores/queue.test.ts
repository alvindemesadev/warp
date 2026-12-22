import { describe, it, expect, beforeEach, vi } from "vitest";
import { QueueStore } from "./queue.svelte";
import { isValidQueueJob, loadQueue, saveQueue } from "$lib/storage";
import type { QueueJob, WarpSummary } from "$lib/types";

class MemoryStorage {
  private m = new Map<string, string>();
  getItem(k: string) {
    return this.m.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.m.set(k, v);
  }
  removeItem(k: string) {
    this.m.delete(k);
  }
  clear() {
    this.m.clear();
  }
}

const store = new MemoryStorage();
vi.stubGlobal("localStorage", store);

const job = (source: string, dest = "D:\\dest"): Omit<QueueJob, "id"> => ({
  source,
  dest,
  mode: "copy",
  conflict: "overwrite",
  folderMode: "into",
  throttle: 0,
  verify: false,
  verifyMode: "structural",
});

const summary = (transferred: number, overrides: Partial<WarpSummary> = {}): WarpSummary => ({
  totalFiles: transferred,
  transferred,
  skipped: 0,
  failed: 0,
  durationMs: 100,
  bytesTransferred: transferred * 10,
  cancelled: false,
  errorCode: 0,
  errorMessage: "",
  verified: false,
  verifyMismatches: 0,
  ...overrides,
});

describe("queue validation and persistence", () => {
  beforeEach(() => store.clear());

  it("accepts valid jobs and rejects malformed ones", () => {
    expect(isValidQueueJob({ ...job("C:\\a"), id: "1" })).toBe(true);
    expect(isValidQueueJob({ ...job(""), id: "1" })).toBe(false);
    expect(isValidQueueJob({ id: "1", source: "a", dest: "b", mode: "copy" })).toBe(false);
  });

  it("round-trips through versioned storage", () => {
    saveQueue([{ ...job("C:\\a"), id: "1" }]);
    expect(loadQueue()).toHaveLength(1);
    expect(loadQueue()[0]?.source).toBe("C:\\a");
  });

  it("clears corrupt queue data", () => {
    store.setItem("warp-queue", "{not json");
    expect(loadQueue()).toEqual([]);
    expect(store.getItem("warp-queue")).toBeNull();
  });
});

describe("QueueStore", () => {
  beforeEach(() => store.clear());

  it("keeps every item in a batch larger than 50", async () => {
    const q = new QueueStore();
    for (let i = 0; i < 60; i++) expect(q.add(job(`C:\\item${i}`))).toBe(true);
    const result = await q.run(async () => summary(1));
    expect(result?.transferred).toBe(60);
  });

  it("adds, deduplicates, removes and clears jobs", () => {
    const q = new QueueStore();
    expect(q.add(job("C:\\a"))).toBe(true);
    expect(q.add(job("C:\\a"))).toBe(false);
    expect(q.add(job("C:\\b"))).toBe(true);
    expect(q.jobs).toHaveLength(2);
    q.remove(q.jobs[0]?.id ?? "");
    expect(q.jobs).toHaveLength(1);
    q.clear();
    expect(q.jobs).toHaveLength(0);
  });

  it("loads saved jobs on init", () => {
    saveQueue([{ ...job("C:\\saved"), id: "saved" }]);
    const q = new QueueStore();
    q.initFromStorage();
    expect(q.jobs[0]?.source).toBe("C:\\saved");
  });

  it("runs jobs sequentially and removes completed ones from storage", async () => {
    const q = new QueueStore();
    q.add(job("C:\\a"));
    q.add(job("C:\\b"));
    q.add(job("C:\\c"));
    const seen: string[] = [];
    const result = await q.run(async (j) => {
      seen.push(j.source);
      return summary(1);
    });
    expect(seen).toEqual(["C:\\a", "C:\\b", "C:\\c"]);
    expect(q.index).toBe(3);
    expect(q.total).toBe(3);
    expect(result?.transferred).toBe(3);
    expect(result?.bytesTransferred).toBe(30);
    expect(q.isRunning).toBe(false);
    expect(q.jobs).toHaveLength(0);
    expect(loadQueue()).toHaveLength(0);
  });

  it("stops after a cancelled job and keeps cancelled + remaining jobs", async () => {
    const q = new QueueStore();
    q.add(job("C:\\a"));
    q.add(job("C:\\b"));
    const seen: string[] = [];
    await q.run(async (j) => {
      seen.push(j.source);
      return summary(1, { cancelled: j.source === "C:\\a" });
    });
    expect(seen).toEqual(["C:\\a"]);
    // Cancelled and unrun jobs stay visible in the queue; only done jobs are auto-removed.
    expect(q.jobs).toHaveLength(2);
    expect(q.statuses[q.jobs[0]?.id ?? ""]).toBe("cancelled");
    expect(q.statuses[q.jobs[1]?.id ?? ""]).toBe("pending");
    expect(loadQueue()).toHaveLength(2);
  });

  it("removes completed jobs automatically and keeps failed jobs", async () => {
    const q = new QueueStore();
    q.add(job("C:\\ok"));
    q.add(job("C:\\fail"));
    await q.run(async (j) =>
      j.source === "C:\\fail" ? summary(0, { failed: 1, errorCode: 8 }) : summary(1),
    );
    expect(q.jobs).toHaveLength(1);
    expect(q.jobs[0]?.source).toBe("C:\\fail");
    expect(q.statuses[q.jobs[0]?.id ?? ""]).toBe("failed");
    expect(loadQueue()).toHaveLength(1);
  });

  it("aggregates failures and keeps the pending jobs", async () => {
    const q = new QueueStore();
    q.add(job("C:\\a"));
    const result = await q.run(async () => {
      throw new Error("boom");
    });
    expect(result?.errorCode).toBe(-1);
    expect(result?.errorMessage).toContain("boom");
  });

  it("refuses to run twice concurrently", async () => {
    const q = new QueueStore();
    q.add(job("C:\\a"));
    let release: (() => void) | undefined;
    const first = q.run(
      () =>
        new Promise<WarpSummary>((resolve) => {
          release = () => resolve(summary(1));
        }),
    );
    expect(await q.run(async () => summary(1))).toBeNull();
    release?.();
    await first;
  });

  it("reorders jobs with move() and keeps larger batches", () => {
    const q = new QueueStore();
    q.add(job("C:\\a"));
    q.add(job("C:\\b"));
    q.add(job("C:\\c"));
    q.move(0, 2);
    expect(q.jobs.map((j) => j.source)).toEqual(["C:\\b", "C:\\c", "C:\\a"]);
    for (let i = 3; i < 55; i++) {
      q.add(job(`C:\\dir${i}`));
    }
    expect(q.jobs.length).toBe(55);
  });
});
