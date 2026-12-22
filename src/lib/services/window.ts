// Window management — normal app window only.
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { tick } from "svelte";
import type { UiStore } from "$lib/stores/ui.svelte";

export async function setCompactWindow(): Promise<void> {
  try {
    const win = getCurrentWindow();
    await win.setMinSize(new LogicalSize(400, 145));
    await win.setResizable(true);
    await win.setSize(new LogicalSize(440, 190));
    await win.setResizable(false);
    await win.center();
  } catch {}
  try {
    await tick();
    const win = getCurrentWindow();
    await win.show();
    await win.setFocus();
  } catch (error) {
    console.error("Could not show Explorer transfer window", error);
  }
}

export async function resizeCompactResult(): Promise<void> {
  try {
    const win = getCurrentWindow();
    await win.setResizable(true);
    try {
      await win.setSize(new LogicalSize(440, 150));
    } finally {
      await win.setResizable(false);
    }
  } catch (error) {
    console.error("Could not resize Explorer transfer result", error);
  }
}

export async function setNormalWindow(ui: UiStore): Promise<void> {
  try {
    const win = getCurrentWindow();
    // Keep in sync with minWidth/minHeight in src-tauri/tauri.conf.json.
    await win.setMinSize(new LogicalSize(420, 480));
    await win.setResizable(true);
    await ui.resizeWindow();
    await win.center();
    await win.show();
    await win.setFocus();
  } catch {}
}
