// Notification service — extracted from TransferStore for Phase 6.
// Keeps Tauri plugin imports out of the store so it stays unit-testable.
import {
  sendNotification,
  isPermissionGranted,
  requestPermission,
} from "@tauri-apps/plugin-notification";
import { fmtBytes, fmtDuration } from "$lib/format";
import { getNotifyPref } from "$lib/storage";
import type { Mode, WarpSummary } from "$lib/types";

export async function notifyTransferDone(mode: Mode, s: WarpSummary): Promise<void> {
  if (getNotifyPref() === "never") return;
  try {
    let granted = await isPermissionGranted();
    if (!granted) {
      if (getNotifyPref() === "never") return;
      granted = (await requestPermission()) === "granted";
    }
    if (granted) {
      const verb = mode === "move" ? "Moved" : mode === "sync" ? "Synced" : "Copied";
      sendNotification({
        title: "Warp — Transfer Complete",
        body: `${verb} ${s.transferred.toLocaleString()} files - ${fmtBytes(s.bytesTransferred)} in ${fmtDuration(s.durationMs)}`,
      });
    }
  } catch {}
}
