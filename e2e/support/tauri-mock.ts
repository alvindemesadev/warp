import type { Page } from "@playwright/test";

/**
 * Installs a minimal Tauri v2 IPC shim before the app boots. It lets Playwright
 * exercise the real Svelte UI flows without a Tauri driver or a real robocopy.
 * Backend correctness is covered by the Rust `real_robocopy` tests instead.
 */
export type MockOptions = {
  summary?: Record<string, unknown>;
  cancelledSummary?: Record<string, unknown>;
  pathInfo?: Record<string, Record<string, unknown>>;
  delayMs?: number;
  failWarp?: string;
  compareResult?: Record<string, unknown>;
  portable?: boolean;
  updateAvailable?: boolean;
  startupPayload?: Record<string, unknown>;
};

type TestBridge = {
  calls: Array<{ cmd: string; args: Record<string, unknown> }>;
  emit: (event: string, payload: unknown) => void;
  reset: () => void;
};

export async function installTauriMock(page: Page, options: MockOptions = {}): Promise<void> {
  await page.addInitScript((config: MockOptions) => {
    type Handler = (event: { event: string; payload: unknown; windowLabel: string }) => void;
    const listeners = new Map<string, Map<number, Handler>>();
    const callbacks = new Map<number, Handler>();
    const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
    class MockNotification {
      static permission = "granted";
      static async requestPermission() {
        return "granted";
      }
      constructor(title: string, options: NotificationOptions) {
        calls.push({ cmd: "notification", args: { title, ...options } });
      }
    }
    Object.defineProperty(window, "Notification", { value: MockNotification, configurable: true });
    const state = { cancelled: false };
    let nextId = 1;

    const defaultSummary = {
      totalFiles: 3,
      transferred: 3,
      skipped: 0,
      failed: 0,
      durationMs: 1200,
      bytesTransferred: 3072,
      cancelled: false,
      errorCode: 0,
      errorMessage: "",
      verified: false,
      verifyMismatches: 0,
      workersUsed: 2,
      retriedOk: 0,
      verifyMode: "structural",
      ...config.summary,
    };
    const defaultInfo = {
      files: 3,
      bytes: 3072,
      isFile: false,
      drive: "C:",
      removable: false,
    };

    const emit = (event: string, payload: unknown) => {
      for (const cb of listeners.get(event)?.values() ?? []) {
        cb({ event, payload, windowLabel: "main" });
      }
    };

    const internals = {
      metadata: { currentWindow: { label: "main" } },
      transformCallback: (cb: Handler) => {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case "get_path_info":
            return config.pathInfo?.[String(args.path)] ?? defaultInfo;
          case "plugin:app|version":
            return "2.0.0";
          case "plugin:updater|check":
            return config.updateAvailable
              ? { rid: 42, currentVersion: "2.0.0", version: "2.0.1", body: "" }
              : null;
          case "plugin:updater|download_and_install":
            return new Promise(() => {});
          case "plugin:notification|is_permission_granted":
            return true;
          case "plugin:notification|request_permission":
            return "granted";
          case "plugin:event|listen": {
            const event = String(args.event);
            const cb = callbacks.get(Number(args.handler));
            if (!listeners.has(event)) listeners.set(event, new Map());
            const eventId = nextId++;
            if (cb) listeners.get(event)?.set(eventId, cb);
            return eventId;
          }
          case "plugin:event|unlisten":
            listeners.get(String(args.event))?.delete(Number(args.eventId));
            return null;
          case "cancel_warp":
            state.cancelled = true;
            return null;
          case "pause_warp":
          case "check_health":
          case "undo_last":
            return cmd === "check_health" ? 42 : cmd === "undo_last" ? "Undid last transfer" : null;
          case "portable_mode":
            return config.portable ?? false;
          case "take_startup_args":
            return config.startupPayload ?? null;
          case "compare_transfer":
            return config.compareResult ?? { bytes: 3072, files: 3, skipped: 1, extra: 0 };
          case "warp_file_op": {
            if (config.failWarp) throw config.failWarp;
            emit("warp-progress", {
              percentage: 25,
              currentFile: "C:\\src\\Nouveau fichier.jpg",
              speed: "10 MB/s",
              filesDone: 1,
              filesTotal: 3,
              indeterminate: false,
              bytesPerSec: 10_000_000,
              bytesDone: 1024,
              totalBytes: 3072,
              activeWorkers: 2,
              shardsDone: 1,
              shardsTotal: 2,
            });
            return await new Promise((resolve) => {
              setTimeout(() => {
                emit("warp-progress", {
                  ...defaultSummary,
                  percentage: 100,
                  currentFile: "",
                  filesDone: defaultSummary.totalFiles,
                  filesTotal: defaultSummary.totalFiles,
                  bytesDone: defaultSummary.bytesTransferred,
                  bytesPerSec: 10_000_000,
                });
                if (state.cancelled) {
                  resolve({
                    ...defaultSummary,
                    ...config.cancelledSummary,
                    cancelled: true,
                    transferred: 1,
                  });
                } else {
                  resolve(defaultSummary);
                }
              }, config.delayMs ?? 150);
            });
          }
          default:
            return null;
        }
      },
    };
    (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] = internals;
    (window as unknown as Record<string, unknown>)["__TAURI_EVENT_PLUGIN_INTERNALS__"] = {
      unregisterListener: () => {},
    };
    (window as unknown as Record<string, unknown>)["__warpTest"] = {
      calls,
      emit,
      reset() {
        calls.length = 0;
        state.cancelled = false;
      },
    };
  }, options);
}

/** Wait until the app's onMount event listeners have registered. */
export async function waitForApp(page: Page): Promise<void> {
  await page.waitForFunction(() => {
    const t = (window as unknown as Record<string, unknown>)["__warpTest"] as TestBridge;
    return (
      !!t && t.calls.filter((c: { cmd: string }) => c.cmd === "plugin:event|listen").length >= 4
    );
  });
}

/** Drop two folders into the app using the mocked drag-and-drop event. */
export async function dropFolders(page: Page, source: string, dest: string): Promise<void> {
  await page.evaluate(
    ({ source, dest }) => {
      const t = (window as unknown as Record<string, unknown>)["__warpTest"] as TestBridge;
      t.emit("tauri://drag-drop", { paths: [source], position: { x: 0, y: 0 } });
      t.emit("tauri://drag-drop", { paths: [dest], position: { x: 0, y: 0 } });
    },
    { source, dest },
  );
}

export async function mockCalls(
  page: Page,
): Promise<Array<{ cmd: string; args: Record<string, unknown> }>> {
  return page.evaluate(
    () => ((window as unknown as Record<string, unknown>)["__warpTest"] as TestBridge).calls,
  );
}
