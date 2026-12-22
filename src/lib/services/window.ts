// Window management — normal app window only.
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import type { UiStore } from "$lib/stores/ui.svelte";

export async function setCompactWindow(): Promise<void> {
  try {
    const win = getCurrentWindow();
    await win.setMinSize(new LogicalSize(400, 155));
    await win.setResizable(false);
    await win.setSize(new LogicalSize(440, 210));
    await win.center();
  } catch {}
  try {
    const win = getCurrentWindow();
    await win.show();
    await win.setFocus();
  } catch (error) {
    console.error("Could not show Explorer transfer window", error);
  }
}

export async function resizeCompactResult(): Promise<void> {
  try {
    await getCurrentWindow().setSize(new LogicalSize(440, 160));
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
