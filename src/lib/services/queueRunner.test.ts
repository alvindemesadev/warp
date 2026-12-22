import { describe, it, expect, vi } from "vitest";
import { applyCliLaunch, loadJobIntoTransfer, executeQueue } from "./queueRunner";
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { QueueStore } from "$lib/stores/queue.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";
import type { QueueJob, WarpSummary } from "$lib/types";

function makeSummary(overrides: Partial<WarpSummary> = {}): WarpSummary {
  return {
    totalFiles: 1,
    transferred: 1,
    skipped: 0,
    failed: 0,
    durationMs: 10,
    bytesTransferred: 100,
    cancelled: false,
    errorCode: 0,
    errorMessage: "",
    verified: false,
    verifyMismatches: 0,
    ...overrides,
  };
}

function makeStores() {
  const transfer = {
    sourcePath: "",
    destPath: "",
    mode: "copy",
    conflict: "overwrite",
    folderMode: "into",
    throttle: 0,
    verify: false,
    verifyMode: "structural",
    workers: 0,
    filter: "",
    errorLogs: [] as string[],
    lastSummary: null as WarpSummary | null,
    setSource: vi.fn(async () => {}),
    setDest: vi.fn(async () => {}),
    notifyDone: vi.fn(async () => {}),
    startWarp: vi.fn(async () => {
      transfer.lastSummary = makeSummary();
    }),
  };
  const added: Array<Omit<QueueJob, "id">> = [];
  const queue = {
    add: vi.fn((job: Omit<QueueJob, "id">) => {
      added.push(job);
      return true;
    }),
    clear: vi.fn(() => {
      added.length = 0;
    }),
    run: vi.fn(async (exec: (j: QueueJob) => Promise<WarpSummary>) => {
      const s = await exec({
        id: "1",
        source: "C:\\a",
        dest: "D:\\b",
        mode: "copy",
        conflict: "overwrite",
        folderMode: "into",
        throttle: 0,
        verify: false,
        verifyMode: "structural",
      });
      return s;
    }),
  };
  const ui = { showQueue: false };
  return {
    transfer: transfer as unknown as TransferStore,
    queue: queue as unknown as QueueStore,
    ui: ui as unknown as UiStore,
    raw: { transfer, queue, ui, added },
  };
}

describe("queueRunner", () => {
  it("loads a job into the transfer store and rescans when requested", async () => {
    const { transfer, ui, raw } = makeStores();
    await loadJobIntoTransfer(
      {
        id: "j1",
        source: "C:\\src",
        dest: "D:\\dst",
        mode: "move",
        conflict: "skip",
        folderMode: "merge",
        throttle: 25,
        verify: true,
        verifyMode: "hash",
        workers: 4,
        filter: "*.tmp",
      },
      transfer,
      ui,
      true,
    );
    expect(raw.transfer.mode).toBe("move");
    expect(raw.transfer.verifyMode).toBe("hash");
    expect(raw.transfer.workers).toBe(0);
    expect(raw.transfer.setSource).toHaveBeenCalledWith("C:\\src");
    expect(raw.transfer.setDest).toHaveBeenCalledWith("D:\\dst");
  });

  it("executes a queue and aggregates errors", async () => {
    const { transfer, queue, ui, raw } = makeStores();
    raw.transfer.errorLogs = ["boom"];
    const ok = await executeQueue(queue, transfer, ui);
    expect(ok).toBe(true);
    expect(raw.transfer.errorLogs).toEqual(["boom"]);
    expect(raw.transfer.startWarp).toHaveBeenCalledWith({ notify: false });
    expect(raw.transfer.notifyDone).toHaveBeenCalledOnce();
  });

  it("applies single-item and multi-item CLI launch payloads", async () => {
    const s1 = makeStores();
    expect(applyCliLaunch({ sources: [], target: "D:\\Out" }, s1.transfer, s1.queue, s1.ui)).toBe(
      "",
    );
    const msg1 = applyCliLaunch(
      { sources: ["C:\\One"], target: "D:\\Out" },
      s1.transfer,
      s1.queue,
      s1.ui,
    );
    expect(msg1).toContain("C:\\One");
    expect(s1.raw.transfer.setSource).toHaveBeenCalledWith("C:\\One");
    expect(s1.raw.transfer.setDest).toHaveBeenCalledWith("D:\\Out");

    const s2 = makeStores();
    const onCompactMode = vi.fn();
    const onStartBatch = vi.fn();
    const msg2 = applyCliLaunch(
      {
        sources: ["C:\\One", "C:\\Two"],
        target: "D:\\Out",
        mode: "copy",
        autoStart: true,
        compact: true,
      },
      s2.transfer,
      s2.queue,
      s2.ui,
      { onCompactMode, onStartBatch },
    );
    expect(msg2).toBe("");
    expect(s2.raw.added.length).toBe(2);
    expect(s2.raw.ui.showQueue).toBe(false);
    expect(onCompactMode).toHaveBeenCalledWith({
      mode: "copy",
      target: "D:\\Out",
      count: 2,
      notice: "",
    });
    expect(onStartBatch).toHaveBeenCalledOnce();

    // Notice (e.g. empty clipboard) triggers compact notice card without touching slots.
    const s3 = makeStores();
    const emptyCompact = vi.fn();
    expect(
      applyCliLaunch(
        { sources: [], target: "D:\\Out", compact: true, notice: "No files in clipboard" },
        s3.transfer,
        s3.queue,
        s3.ui,
        { onCompactMode: emptyCompact },
      ),
    ).toBe("No files in clipboard");
    expect(emptyCompact).toHaveBeenCalledWith({
      mode: "copy",
      target: "D:\\Out",
      count: 0,
      notice: "No files in clipboard",
    });

    // Busy transfer: appends silently to internal batch runner without opening Queue UI.
    const s4 = makeStores();
    (s4.raw.transfer as unknown as { isProcessing: boolean }).isProcessing = true;
    const busyMsg = applyCliLaunch(
      { sources: ["C:\\Busy"], target: "D:\\Out", compact: true },
      s4.transfer,
      s4.queue,
      s4.ui,
    );
    expect(busyMsg).toBe("Added 1 item");
    expect(s4.raw.added.length).toBe(1);
    expect(s4.raw.ui.showQueue).toBe(false);
    expect(s4.raw.transfer.setSource).not.toHaveBeenCalled();

    // Auto-start fires for move/copy, never for sync.
    const onAutoStartSingle = vi.fn();
    applyCliLaunch(
      { sources: ["C:\\One"], target: "D:\\Out", mode: "move", autoStart: true },
      s3.transfer,
      s3.queue,
      s3.ui,
      { onAutoStartSingle },
    );
    expect(s3.raw.transfer.mode).toBe("move");
    const syncStart = vi.fn();
    applyCliLaunch(
      { sources: ["C:\\One"], target: "D:\\Out", mode: "sync", autoStart: true },
      s3.transfer,
      s3.queue,
      s3.ui,
      { onAutoStartSingle: syncStart },
    );
    expect(syncStart).not.toHaveBeenCalled();
  });
});
