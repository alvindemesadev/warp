import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  win: {
    setMinSize: vi.fn(),
    setResizable: vi.fn(),
    setSize: vi.fn(),
    center: vi.fn(),
    show: vi.fn(),
    setFocus: vi.fn(),
  },
  getCurrentWindow: vi.fn(),
  LogicalSize: vi.fn(function (this: unknown, width: number, height: number) {
    Object.assign(this as object, { width, height });
  }),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: api.getCurrentWindow,
  LogicalSize: api.LogicalSize,
}));

import { resizeCompactResult, setCompactWindow, setNormalWindow } from "./window";
import type { UiStore } from "$lib/stores/ui.svelte";

const ui = { resizeWindow: vi.fn() } as unknown as UiStore;

describe("setNormalWindow", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.getCurrentWindow.mockReturnValue(api.win);
    for (const fn of Object.values(api.win)) fn.mockResolvedValue(undefined);
  });

  it("restores a resizable window and applies the UI scale", async () => {
    await setNormalWindow(ui);
    expect(api.win.setMinSize).toHaveBeenCalledWith({ width: 420, height: 480 });
    expect(api.win.setResizable).toHaveBeenCalledWith(true);
    expect(ui.resizeWindow).toHaveBeenCalledOnce();
    expect(api.win.center).toHaveBeenCalledOnce();
    expect(api.win.show).toHaveBeenCalledOnce();
    expect(api.win.setFocus).toHaveBeenCalledOnce();
  });

  it("sizes the compact transfer and result windows", async () => {
    await setCompactWindow();
    expect(api.win.setSize).toHaveBeenCalledWith({ width: 440, height: 190 });
    await resizeCompactResult();
    expect(api.win.setSize).toHaveBeenLastCalledWith({ width: 440, height: 150 });
    expect(api.win.setResizable).toHaveBeenLastCalledWith(false);
  });

  it("swallows errors when running outside Tauri", async () => {
    api.getCurrentWindow.mockImplementation(() => {
      throw new Error("not in Tauri");
    });
    await expect(setNormalWindow(ui)).resolves.toBeUndefined();
    expect(ui.resizeWindow).not.toHaveBeenCalled();
  });
});
