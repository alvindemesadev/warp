// Keyboard shortcuts — normal window only.
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";

export type KeyActions = {
  handleStart: () => void;
  reset: () => void;
};

export function createKeyHandler(
  transfer: TransferStore,
  ui: UiStore,
  actions: KeyActions,
): (e: KeyboardEvent) => void {
  return (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      if (transfer.isProcessing) void transfer.cancelTransfer();
      else if (transfer.lastSummary) actions.reset();
      else if (ui.showAppearance) ui.showAppearance = false;
      else if (ui.showRecent) ui.showRecent = false;
      else if (ui.showQueue) ui.showQueue = false;
      else if (ui.showCompare) ui.showCompare = false;
      else if (ui.showSyncWarning) ui.showSyncWarning = false;
      else if (ui.dropConflict) ui.dropConflict = false;
    }
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "o") {
      e.preventDefault();
      void transfer.browseSource();
    }
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "o") {
      e.preventDefault();
      void transfer.browseDest();
    }
    if ((e.metaKey || e.ctrlKey) && (e.key === "=" || e.key === "+")) {
      e.preventDefault();
      ui.zoomIn();
    }
    if ((e.metaKey || e.ctrlKey) && (e.key === "-" || e.key === "_")) {
      e.preventDefault();
      ui.zoomOut();
    }
    if ((e.metaKey || e.ctrlKey) && e.key === "0") {
      e.preventDefault();
      ui.setScale(1.0);
    }
    if (e.key === "Enter" && transfer.canStart && !ui.showSyncWarning) {
      e.preventDefault();
      actions.handleStart();
    }
  };
}
