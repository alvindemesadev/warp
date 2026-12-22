// Drag-and-drop hit-testing & listener registration extracted from +page.svelte.
import type { Window as TauriWindow } from "@tauri-apps/api/window";
import type { TransferStore } from "$lib/stores/transfer.svelte";
import type { UiStore } from "$lib/stores/ui.svelte";

export async function attachDragDropListener(
  win: TauriWindow,
  transfer: TransferStore,
  ui: UiStore,
): Promise<() => void> {
  return win.onDragDropEvent((e) => {
    const t = e.payload.type;
    if (t === "over") {
      ui.isDragging = true;
      const pos = (e.payload as unknown as { position?: { x: number; y: number } }).position;
      if (pos) {
        const scale = window.devicePixelRatio || 1;
        const x = pos.x / scale;
        const y = pos.y / scale;
        const srcEl = document.querySelector('[data-drop="source"]') as HTMLElement | null;
        const destEl = document.querySelector('[data-drop="dest"]') as HTMLElement | null;
        if (srcEl) {
          const r = srcEl.getBoundingClientRect();
          if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
            ui.dragTarget = "source";
            return;
          }
        }
        if (destEl) {
          const r = destEl.getBoundingClientRect();
          if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
            ui.dragTarget = "dest";
            return;
          }
        }
        ui.dragTarget = null;
      }
    } else if (t === "drop") {
      const paths = ((e.payload as { paths?: string[] }).paths as string[]) ?? [];
      const target = ui.dragTarget;
      ui.dragTarget = null;
      ui.isDragging = false;
      if (paths.length === 0) return;
      const first = paths[0];
      if (!first) return;
      if (target === "source") transfer.setSource(first);
      else if (target === "dest") transfer.setDest(first);
      else if (!transfer.sourcePath) transfer.setSource(first);
      else if (!transfer.destPath) transfer.setDest(first);
      else {
        ui.dropConflict = true;
        ui._pendingDrop = first;
      }
    } else {
      ui.dragTarget = null;
      ui.isDragging = false;
    }
  });
}
