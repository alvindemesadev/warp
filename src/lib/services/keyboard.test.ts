import { describe, it, expect, vi } from "vitest";
import { createKeyHandler } from "./keyboard";
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";

function setup(overrides: Record<string, unknown> = {}) {
  const transfer = {
    isProcessing: false,
    lastSummary: null,
    canStart: true,
    cancelTransfer: vi.fn(),
    browseSource: vi.fn(),
    browseDest: vi.fn(),
    ...overrides,
  };
  const ui: Record<string, unknown> = {
    showAppearance: false,
    showRecent: false,
    showQueue: false,
    showCompare: false,
    showSyncWarning: false,
    dropConflict: null,
    zoomIn: vi.fn(),
    zoomOut: vi.fn(),
    setScale: vi.fn(),
  };
  const actions = { handleStart: vi.fn(), reset: vi.fn() };
  const handler = createKeyHandler(
    transfer as unknown as TransferStore,
    ui as unknown as UiStore,
    actions,
  );
  const key = (value: string, mods: Partial<KeyboardEvent> = {}) => {
    const e = { key: value, preventDefault: vi.fn(), ...mods } as unknown as KeyboardEvent;
    handler(e);
    return e;
  };
  return { transfer, ui, actions, key };
}

describe("createKeyHandler", () => {
  it("calls requestCancel when provided and cancels directly otherwise", () => {
    const requestCancel = vi.fn();
    const transfer = {
      isProcessing: true,
      lastSummary: null,
      canStart: true,
      cancelTransfer: vi.fn(),
      browseSource: vi.fn(),
      browseDest: vi.fn(),
    };
    const ui = {
      showAppearance: false,
      showRecent: false,
      showQueue: false,
      showCompare: false,
      showSyncWarning: false,
      dropConflict: false,
      zoomIn: vi.fn(),
      zoomOut: vi.fn(),
      setScale: vi.fn(),
    };
    const h1 = createKeyHandler(transfer as unknown as TransferStore, ui as unknown as UiStore, {
      handleStart: vi.fn(),
      reset: vi.fn(),
      requestCancel,
    });
    h1({ key: "Escape", preventDefault: vi.fn() } as unknown as KeyboardEvent);
    expect(requestCancel).toHaveBeenCalledOnce();
    expect(transfer.cancelTransfer).not.toHaveBeenCalled();

    const s2 = setup({ isProcessing: true });
    s2.key("Escape");
    expect(s2.transfer.cancelTransfer).toHaveBeenCalledOnce();
  });

  it("resets a completed transfer on Escape", () => {
    const { actions, key } = setup({ lastSummary: { transferred: 1 } });
    key("Escape");
    expect(actions.reset).toHaveBeenCalledOnce();
  });

  it("defers Escape to ModalShell when a modal is open", () => {
    const { ui, actions, transfer, key } = setup({
      isProcessing: true,
      lastSummary: { transferred: 1 },
    });
    ui.showAppearance = true;
    key("Escape");
    expect(transfer.cancelTransfer).not.toHaveBeenCalled();
    expect(actions.reset).not.toHaveBeenCalled();
    expect(ui.showAppearance).toBe(true);
  });

  it("browses source and destination with Ctrl/Cmd+O and Shift+O", () => {
    const { transfer, key } = setup();
    const e1 = key("o", { ctrlKey: true });
    expect(transfer.browseSource).toHaveBeenCalledOnce();
    expect(e1.preventDefault).toHaveBeenCalled();
    key("O", { metaKey: true, shiftKey: true });
    expect(transfer.browseDest).toHaveBeenCalledOnce();
    expect(transfer.browseSource).toHaveBeenCalledOnce();
  });

  it("ignores zoom shortcuts because interface size is locked to normal", () => {
    const { ui, key } = setup();
    key("=", { ctrlKey: true });
    key("+", { metaKey: true });
    key("-", { ctrlKey: true });
    key("_", { metaKey: true });
    key("0", { ctrlKey: true });
    expect(ui.zoomIn).not.toHaveBeenCalled();
    expect(ui.zoomOut).not.toHaveBeenCalled();
    expect(ui.setScale).not.toHaveBeenCalled();
  });

  it("starts on Enter only when eligible and no modal is open", () => {
    const { actions, ui, key } = setup();
    key("Enter");
    expect(actions.handleStart).toHaveBeenCalledOnce();
    for (const flag of [
      "showSyncWarning",
      "showAppearance",
      "showRecent",
      "showQueue",
      "dropConflict",
    ]) {
      ui[flag] = true;
      key("Enter");
      ui[flag] = false;
    }
    expect(actions.handleStart).toHaveBeenCalledOnce();
  });

  it("ignores Enter when focused inside an interactive control", () => {
    const { actions, key } = setup();
    for (const tagName of ["INPUT", "TEXTAREA", "SELECT", "BUTTON", "A"]) {
      key("Enter", { target: { tagName } as unknown as EventTarget });
    }
    expect(actions.handleStart).not.toHaveBeenCalled();
  });

  it("ignores Enter when the transfer cannot start", () => {
    const { actions, key } = setup({ canStart: false });
    key("Enter");
    expect(actions.handleStart).not.toHaveBeenCalled();
  });
});
