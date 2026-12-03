import { beforeEach, describe, expect, it, vi } from "vitest";

const notification = vi.hoisted(() => ({
  isPermissionGranted: vi.fn(),
  requestPermission: vi.fn(),
  sendNotification: vi.fn(),
}));
const storage = vi.hoisted(() => ({ getNotifyPref: vi.fn() }));

vi.mock("@tauri-apps/plugin-notification", () => notification);
vi.mock("$lib/storage", () => storage);

import { notifyTransferDone } from "./notify";
import type { WarpSummary } from "$lib/types";

const summary: WarpSummary = {
  totalFiles: 3,
  transferred: 3,
  skipped: 0,
  failed: 0,
  bytesTransferred: 1024,
  durationMs: 1200,
  cancelled: false,
  errorCode: 0,
  errorMessage: "",
  verified: false,
  verifyMismatches: 0,
};

describe("notifyTransferDone", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    storage.getNotifyPref.mockReturnValue("always");
    notification.isPermissionGranted.mockResolvedValue(true);
    notification.requestPermission.mockResolvedValue("granted");
  });

  it("does nothing when notifications are disabled", async () => {
    storage.getNotifyPref.mockReturnValue("never");
    await notifyTransferDone("copy", summary);
    expect(notification.isPermissionGranted).not.toHaveBeenCalled();
    expect(notification.sendNotification).not.toHaveBeenCalled();
  });

  it("sends a completion notification when permission is granted", async () => {
    await notifyTransferDone("move", summary);
    expect(notification.sendNotification).toHaveBeenCalledOnce();
    const arg = notification.sendNotification.mock.calls[0]?.[0];
    expect(arg?.title).toContain("Transfer Complete");
    expect(arg.body).toContain("Moved 3 files");
  });

  it("uses the correct verb for sync", async () => {
    await notifyTransferDone("sync", summary);
    expect(notification.sendNotification.mock.calls[0]?.[0]?.body).toContain("Synced");
  });

  it("requests permission when it has not been granted", async () => {
    notification.isPermissionGranted.mockResolvedValue(false);
    await notifyTransferDone("copy", summary);
    expect(notification.requestPermission).toHaveBeenCalledOnce();
    expect(notification.sendNotification).toHaveBeenCalledOnce();
  });

  it("does not send when permission is denied", async () => {
    notification.isPermissionGranted.mockResolvedValue(false);
    notification.requestPermission.mockResolvedValue("denied");
    await notifyTransferDone("copy", summary);
    expect(notification.sendNotification).not.toHaveBeenCalled();
  });

  it("swallows plugin failures", async () => {
    notification.isPermissionGranted.mockRejectedValue(new Error("not in Tauri"));
    await expect(notifyTransferDone("copy", summary)).resolves.toBeUndefined();
  });
});
