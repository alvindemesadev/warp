<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";

  let {
    recentCount = 0,
    isProcessing = false,
    updateState = "idle",
    updateVersion = "",
    hideActions = false,
    compactLabel = "",
    onRecentToggle,
    onAppearanceToggle,
    onUpdateOpen,
    onRequestCloseConfirm,
  }: {
    recentCount?: number;
    isProcessing?: boolean;
    updateState?: string;
    updateVersion?: string;
    hideActions?: boolean;
    compactLabel?: string;
    onRecentToggle?: () => void;
    onAppearanceToggle?: () => void;
    onUpdateOpen?: () => void;
    onRequestCloseConfirm: () => void;
  } = $props();

  const win = getCurrentWindow();

  function handleClose() {
    if (isProcessing) {
      onRequestCloseConfirm();
      return;
    }
    try {
      win.close();
    } catch {}
  }
</script>

<div class="traffic-bar" data-tauri-drag-region>
  <button onclick={handleClose} aria-label="Close" class="traffic traffic--red"
    ><span class="traffic-x">✕</span></button
  >

  <button onclick={() => win.minimize()} aria-label="Minimize" class="traffic traffic--yellow"
    ><span class="traffic-min">−</span></button
  >

  <div class="traffic-actions">
    {#if hideActions}
      {#if compactLabel}
        <span class="compact-label" data-tauri-drag-region>{compactLabel}</span>
      {/if}
    {:else}
      {#if updateState === "available" && updateVersion && onUpdateOpen}
        <button
          onclick={onUpdateOpen}
          title={`Update available — Warp v${updateVersion} is ready to install`}
          class="chip chip--update">⬆ UPDATE</button
        >
      {/if}
      {#if onAppearanceToggle}
        <button
          onclick={onAppearanceToggle}
          title="Appearance settings (Theme and Size)"
          class="chip chip--appearance"
          aria-label="Appearance settings"
        >
          APPEARANCE
        </button>
      {/if}
      {#if recentCount > 0 && !isProcessing && onRecentToggle}
        <button onclick={onRecentToggle} title="Recent transfers" class="chip chip--recent"
          >RECENT</button
        >
      {/if}
    {/if}
  </div>
</div>

<style>
  .traffic-bar {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    height: 44px;
    z-index: 50;
    display: flex;
    align-items: center;
    padding: 6px 14px 0;
    gap: 8px;
    cursor: default;
    background: transparent;
    border-bottom: none;
  }
  .traffic {
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: none;
    padding: 0;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    box-shadow:
      0 1px 3px rgba(0, 0, 0, 0.35),
      inset 0 1px 0 rgba(255, 255, 255, 0.22);
    transition:
      transform 0.12s,
      filter 0.12s;
    margin-top: -8px;
  }
  .traffic:hover {
    transform: scale(1.08);
    filter: brightness(1.1);
  }
  .traffic:active {
    transform: scale(0.96);
  }
  .traffic:hover span,
  .traffic:focus-visible span {
    opacity: 1;
  }
  .traffic--red {
    background: #ff5f57;
  }
  .traffic--yellow {
    background: #ffbd2e;
  }
  .traffic-x {
    opacity: 0;
    font-size: 7px;
    font-weight: 900;
    color: rgba(0, 0, 0, 0.65);
    line-height: 1;
    pointer-events: none;
  }
  .traffic-min {
    opacity: 0;
    font-size: 10px;
    font-weight: 900;
    color: rgba(0, 0, 0, 0.55);
    line-height: 1;
    margin-top: -1px;
    pointer-events: none;
  }
  .traffic-actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .chip {
    height: 24px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--glass-border);
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.06em;
    font-family: var(--font-sf);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--seg-bg);
    color: var(--text-secondary);
    transition: all 0.15s;
  }
  .chip--update {
    background: rgba(10, 132, 255, 0.15);
    color: var(--accent);
    border-color: rgba(10, 132, 255, 0.3);
    font-weight: 700;
    animation: update-pulse 2.2s ease-in-out infinite;
  }
  .chip--update:hover {
    background: rgba(10, 132, 255, 0.25);
  }
  .chip--recent,
  .chip--appearance {
    background: var(--seg-bg);
    color: var(--text-secondary);
  }
  .chip--recent:hover,
  .chip--appearance:hover {
    background: var(--seg-hover);
    color: var(--text-primary);
  }
  .compact-label {
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: var(--text-secondary);
    text-transform: uppercase;
    user-select: none;
    margin-top: -6px;
  }
</style>
