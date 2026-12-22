/// <reference types="svelte" />
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";

export class UiStore {
  showSyncWarning = $state(false);
  dropConflict = $state(false);
  showRecent = $state(false);
  showQueue = $state(false);
  showAppearance = $state(false);
  dragTarget = $state<"source" | "dest" | null>(null);
  isDragging = $state(false);
  _pendingDrop = $state("");

  theme = $state<"dark" | "light">("dark");
  scale = $state(1.0);

  applyDropToPending(
    slot: "source" | "dest",
    setSource: (p: string) => void,
    setDest: (p: string) => void,
  ) {
    if (slot === "source") setSource(this._pendingDrop);
    else setDest(this._pendingDrop);
    this.dropConflict = false;
    this._pendingDrop = "";
  }

  resetUi() {
    this.showSyncWarning = false;
    this.dropConflict = false;
    this.showRecent = false;
    this.showQueue = false;
    this.showAppearance = false;
    this.dragTarget = null;
    this.isDragging = false;
    this._pendingDrop = "";
  }

  loadThemeAndScale(resizeWin = true) {
    try {
      const t = localStorage.getItem("warp-theme") as "dark" | "light" | null;
      if (t === "dark" || t === "light") this.theme = t;
      // Interface size is permanently locked to Normal (1.0).
      localStorage.removeItem("warp-scale");
    } catch {}
    this.scale = 1.0;
    this.applyThemeAndScale(resizeWin);
  }

  setTheme(v: "dark" | "light") {
    this.theme = v;
    try {
      localStorage.setItem("warp-theme", v);
    } catch {}
    this.applyThemeAndScale(false);
  }

  setScale(_v: number) {
    this.scale = 1.0;
    try {
      localStorage.removeItem("warp-scale");
    } catch {}
    this.applyThemeAndScale(false);
  }

  zoomIn() {
    this.setScale(1.0);
  }

  zoomOut() {
    this.setScale(1.0);
  }

  async resizeWindow() {
    try {
      const win = getCurrentWindow();
      await win.setSize(new LogicalSize(600, 820));
    } catch {}
  }

  applyThemeAndScale(resizeWin = false) {
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    root.setAttribute("data-theme", this.theme);
    root.setAttribute("data-scale", "1");
    root.style.setProperty("--scale", "1");
    root.style.fontSize = "16px";
    if (resizeWin) {
      void this.resizeWindow();
    }
  }
}

export const ui = new UiStore();
