// Keyboard shortcuts — normal window only.
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";

export type KeyActions = {
  handleStart: () => void;
  reset: () => void;
  requestCancel?: () => void;
};

function isModalOpen(ui: UiStore, updater?: { showUpdateModal: boolean }): boolean {
  return (
    ui.showAppearance ||
    ui.showRecent ||
    ui.showQueue ||
    ui.showSyncWarning ||
    ui.dropConflict ||
    !!updater?.showUpdateModal
  );
}

function isInteractiveTarget(target: EventTarget | null): boolean {
  if (!target || typeof target !== "object") return false;
  const el = target as { tagName?: string; isContentEditable?: boolean };
  const tag = el.tagName?.toUpperCase();
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    tag === "BUTTON" ||
    tag === "A" ||
    !!el.isContentEditable
  );
}

export function createKeyHandler(
  transfer: TransferStore,
  ui: UiStore,
  actions: KeyActions,
  updater?: { showUpdateModal: boolean },
): (e: KeyboardEvent) => void {
  return (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      if (isModalOpen(ui, updater)) return;
      if (transfer.isProcessing) {
        if (actions.requestCancel) actions.requestCancel();
        else void transfer.cancelTransfer();
      } else if (transfer.lastSummary) actions.reset();
    }
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "o") {
      e.preventDefault();
      void transfer.browseSource();
    }
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "o") {
      e.preventDefault();
      void transfer.browseDest();
    }
    if (
      e.key === "Enter" &&
      transfer.canStart &&
      !isModalOpen(ui, updater) &&
      !isInteractiveTarget(e.target)
    ) {
      e.preventDefault();
      actions.handleStart();
    }
  };
}
