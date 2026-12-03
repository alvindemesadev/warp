/// <reference types="svelte" />
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";

export class UiStore {
  showSyncWarning = $state(false);
  dropConflict = $state(false);
  showRecent = $state(false);
  showQueue = $state(false);
  showCompare = $state(false);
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
    this.showCompare = false;
    this.showAppearance = false;
    this.dragTarget = null;
    this.isDragging = false;
    this._pendingDrop = "";
  }

  loadThemeAndScale(resizeWin = true) {
    try {
      const t = localStorage.getItem("warp-theme") as "dark" | "light" | null;
      if (t === "dark" || t === "light") this.theme = t;
      const s = parseFloat(localStorage.getItem("warp-scale") ?? "");
      if (!Number.isNaN(s) && s >= 1.0 && s <= 1.15) this.scale = Math.round(s * 100) / 100;
      else this.scale = 1.0;
    } catch {
      this.scale = 1.0;
    }
    this.applyThemeAndScale(resizeWin);
  }

  setTheme(v: "dark" | "light") {
    this.theme = v;
    try {
      localStorage.setItem("warp-theme", v);
    } catch {}
    this.applyThemeAndScale(false);
  }

  setScale(v: number) {
    const clamped = Math.min(1.15, Math.max(1.0, Math.round(v * 100) / 100));
    this.scale = clamped;
    try {
      localStorage.setItem("warp-scale", String(clamped));
    } catch {}
    this.applyThemeAndScale(true);
  }

  zoomIn() {
    if (this.scale < 1.05) this.setScale(1.1);
    else if (this.scale < 1.14) this.setScale(1.15);
  }

  zoomOut() {
    if (this.scale > 1.12) this.setScale(1.1);
    else if (this.scale > 1.05) this.setScale(1.0);
  }

  async resizeWindow() {
    try {
      const win = getCurrentWindow();
      const baseWidth = 600;
      const baseHeight = 820;
      const w = Math.round(baseWidth * this.scale);
      const h = Math.round(baseHeight * this.scale);
      await win.setSize(new LogicalSize(w, h));
    } catch {}
  }

  applyThemeAndScale(resizeWin = false) {
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    root.setAttribute("data-theme", this.theme);
    root.setAttribute("data-scale", String(this.scale));
    // Phase 7: single accessible mechanism — CSS var + root font-size (rem).
    // Non-standard `zoom` removed (breaks Firefox/a11y text-spacing).
    root.style.setProperty("--scale", String(this.scale));
    root.style.fontSize = `calc(16px * ${this.scale})`;
    if (resizeWin) {
      void this.resizeWindow();
    }
  }
}

export const ui = new UiStore();
