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
  it("cancels an in-flight transfer on Escape", () => {
    const { transfer, key } = setup({ isProcessing: true });
    key("Escape");
    expect(transfer.cancelTransfer).toHaveBeenCalledOnce();
  });

  it("resets a completed transfer on Escape", () => {
    const { actions, key } = setup({ lastSummary: { transferred: 1 } });
    key("Escape");
    expect(actions.reset).toHaveBeenCalledOnce();
  });

  it("closes modals one at a time on Escape", () => {
    const { ui, key } = setup();
    ui.showAppearance = true;
    key("Escape");
    expect(ui.showAppearance).toBe(false);
    ui.showRecent = true;
    key("Escape");
    expect(ui.showRecent).toBe(false);
    ui.showQueue = true;
    key("Escape");
    expect(ui.showQueue).toBe(false);
    ui.showCompare = true;
    key("Escape");
    expect(ui.showCompare).toBe(false);
    ui.showSyncWarning = true;
    key("Escape");
    expect(ui.showSyncWarning).toBe(false);
    ui.dropConflict = "source";
    key("Escape");
    expect(ui.dropConflict).toBe(false);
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

  it("handles zoom shortcuts and scale reset", () => {
    const { ui, key } = setup();
    key("=", { ctrlKey: true });
    key("+", { metaKey: true });
    expect(ui.zoomIn).toHaveBeenCalledTimes(2);
    key("-", { ctrlKey: true });
    key("_", { metaKey: true });
    expect(ui.zoomOut).toHaveBeenCalledTimes(2);
    key("0", { ctrlKey: true });
    expect(ui.setScale).toHaveBeenCalledWith(1.0);
  });

  it("starts on Enter only when eligible and no modal is open", () => {
    const { actions, ui, key } = setup();
    key("Enter");
    expect(actions.handleStart).toHaveBeenCalledOnce();
    ui.showSyncWarning = true;
    key("Enter");
    expect(actions.handleStart).toHaveBeenCalledOnce();
  });

  it("ignores Enter when the transfer cannot start", () => {
    const { actions, key } = setup({ canStart: false });
    key("Enter");
    expect(actions.handleStart).not.toHaveBeenCalled();
  });
});
