// Window management — normal app window only.
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import type { UiStore } from "$lib/stores/ui.svelte";

export async function setNormalWindow(ui: UiStore): Promise<void> {
  try {
    const win = getCurrentWindow();
    // Keep in sync with minWidth/minHeight in src-tauri/tauri.conf.json.
    await win.setMinSize(new LogicalSize(360, 180));
    await win.setResizable(true);
    await ui.resizeWindow();
    await win.center();
    await win.show();
    await win.setFocus();
  } catch {}
}
