<script lang="ts">
  import TrafficLights from "./TrafficLights.svelte";
  import { compactPath, fmtBytes, fmtDuration, fmtEta } from "$lib/format";
  import type { WarpSummary } from "$lib/types";

  let {
    mode = "copy",
    itemCount = 1,
    targetPath = "",
    currentFile = "",
    progress = 0,
    speed = "",
    etaSeconds = 0,
    filesDone = 0,
    filesTotal = 0,
    activeWorkers = 0,
    paused = false,
    isPreparing = false,
    isProcessing = false,
    isIndeterminate = false,
    batchIndex = 0,
    batchTotal = 0,
    summary = null,
    notice = "",
    undoing = false,
    onCancel,
    onTogglePause,
    onClose,
    onOpenDest,
    onUndo,
    onRetryFailed,
  }: {
    mode: "copy" | "move";
    itemCount: number;
    targetPath: string;
    currentFile: string;
    progress: number;
    speed: string;
    etaSeconds: number;
    filesDone: number;
    filesTotal: number;
    activeWorkers: number;
    paused: boolean;
    isPreparing?: boolean;
    isProcessing: boolean;
    isIndeterminate: boolean;
    batchIndex: number;
    batchTotal: number;
    summary: WarpSummary | null;
    notice: string;
    undoing: boolean;
    onCancel: () => void;
    onTogglePause: () => void;
    onClose: () => void;
    onOpenDest: () => void;
    onUndo: () => void;
    onRetryFailed: () => void;
  } = $props();

  let fillEl = $state<HTMLDivElement | null>(null);
  $effect(() => {
    const ratio = Math.min(1, Math.max(0, progress / 100));
    fillEl?.style.setProperty("--p", String(ratio));
  });

  const isActive = $derived(isPreparing || isProcessing);
  const displayCount = $derived(batchTotal > 0 ? batchTotal : itemCount);
  const itemsLabel = $derived(`${displayCount} ${displayCount === 1 ? "item" : "items"}`);
  const activeTitle = $derived(mode === "move" ? `Moving ${itemsLabel}` : `Copying ${itemsLabel}`);
  const doneTitle = $derived(
    summary?.cancelled
      ? "Transfer cancelled"
      : summary && (summary.failed > 0 || summary.errorMessage)
        ? "Completed with errors"
        : mode === "move"
          ? `Moved ${itemsLabel}`
          : `Copied ${itemsLabel}`,
  );
  const chipLabel = $derived(
    isActive
      ? mode === "move"
        ? "MOVING"
        : "COPYING"
      : summary
        ? summary.cancelled
          ? "CANCELLED"
          : summary.failed > 0 || summary.errorMessage
            ? "ERRORS"
            : "DONE"
        : "WARP",
  );
  const isIndet = $derived(isIndeterminate || isPreparing || (isProcessing && progress === 0));
  const destShort = $derived(targetPath ? compactPath(targetPath, 40) : "");
</script>

<TrafficLights
  hideActions={true}
  compactLabel={chipLabel}
  isProcessing={isActive}
  onRequestCloseConfirm={onClose}
/>

<main class="explorer-page" role="region" aria-label="File Explorer transfer">
  <div class="card">
    {#if isActive}
      <div class="head">
        <div class="spinner" aria-hidden="true"></div>
        <div class="head-text">
          <p class="title">{activeTitle}</p>
          {#if targetPath}
            <p class="sub" title={targetPath}>→ {destShort}</p>
          {/if}
        </div>
        <span class="speed" aria-live="polite">
          {speed || (isIndet ? "…" : `${progress}%`)}
        </span>
      </div>

      <div
        class="bar"
        role="progressbar"
        aria-label={activeTitle}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={isIndet ? undefined : progress}
      >
        {#if isIndet}
          <div class="fill fill--indet"></div>
        {:else}
          <div class="fill" bind:this={fillEl}></div>
        {/if}
      </div>

      <div class="meta-row" role="status" aria-live="polite">
        <span class="current" title={currentFile}>
          {#if paused}
            Paused — finishing active files
          {:else if isPreparing}
            Preparing transfer…
          {:else if currentFile}
            {currentFile}
          {:else if batchTotal > 1}
            Item {Math.min(batchIndex, batchTotal)} of {batchTotal}
          {:else}
            Starting…
          {/if}
        </span>
        <span class="counts">
          {#if batchTotal > 1}
            {Math.min(batchIndex, batchTotal)}/{batchTotal}
          {:else if filesTotal > 0}
            {filesDone.toLocaleString()}/{filesTotal.toLocaleString()}
          {/if}
          {#if etaSeconds > 0}
            · {fmtEta(etaSeconds)}
          {/if}
          {#if !isIndet}
            · {progress}%
          {/if}
        </span>
      </div>

      <div class="footer-row">
        <div class="chips">
          {#if activeWorkers > 1}
            <span class="pool-chip pool-chip--workers">⚡ {activeWorkers} lanes</span>
          {/if}
        </div>
        <div class="controls">
          {#if activeWorkers > 1 || batchTotal > 1}
            <button class="pill pill--pause" onclick={onTogglePause}>
              {paused ? "RESUME" : "PAUSE"}
            </button>
          {/if}
          <button class="pill pill--cancel" onclick={onCancel}>CANCEL</button>
        </div>
      </div>
    {:else if summary}
      <div class="head">
        <div
          class="status-icon"
          class:status-icon--cancel={summary.cancelled}
          class:status-icon--error={!summary.cancelled &&
            (summary.failed > 0 || !!summary.errorMessage)}
          class:status-icon--ok={!summary.cancelled &&
            summary.failed === 0 &&
            !summary.errorMessage}
        >
          {#if summary.cancelled}
            <svg width="16" height="16" viewBox="0 0 20 20" fill="none">
              <path
                d="M6 6l8 8M14 6l-8 8"
                stroke="var(--orange)"
                stroke-width="2"
                stroke-linecap="round"
              />
            </svg>
          {:else if summary.failed > 0 || summary.errorMessage}
            <svg width="16" height="16" viewBox="0 0 20 20" fill="none">
              <circle cx="10" cy="10" r="7" stroke="var(--red)" stroke-width="1.6" />
              <path
                d="M10 6.5v4m0 2.5v.5"
                stroke="var(--red)"
                stroke-width="1.7"
                stroke-linecap="round"
              />
            </svg>
          {:else}
            <svg width="16" height="16" viewBox="0 0 20 20" fill="none">
              <path
                d="M5.5 10.5l3 3 6-6.5"
                stroke="var(--green)"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          {/if}
        </div>
        <div class="head-text">
          <p class="title">{doneTitle}</p>
          <p class="sub" title={targetPath}>
            {fmtDuration(summary.durationMs)}{#if summary.bytesTransferred > 0}
              · {fmtBytes(summary.bytesTransferred)}{/if}{#if summary.failed > 0}
              · {summary.failed} failed{/if}{#if summary.skipped > 0}
              · {summary.skipped} skipped{/if}
          </p>
        </div>
      </div>

      {#if summary.errorMessage}
        <p class="err-msg">{summary.errorMessage}</p>
      {/if}

      <div class="actions">
        {#if summary.failed > 0 && !summary.cancelled}
          <button class="btn btn--ghost" onclick={onRetryFailed}>Retry failed</button>
        {:else if mode === "move" && summary.failed === 0 && !summary.cancelled}
          <button class="btn btn--ghost" onclick={onUndo} disabled={undoing}>
            {undoing ? "Undoing…" : "Undo"}
          </button>
        {/if}
        {#if targetPath}
          <button class="btn btn--ghost" onclick={onOpenDest}>Open folder</button>
        {/if}
        <button class="btn btn--primary" onclick={onClose}>Close</button>
      </div>
    {:else}
      <div class="head">
        <div class="status-icon status-icon--info">
          <svg width="16" height="16" viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="7" stroke="var(--accent)" stroke-width="1.6" />
            <path
              d="M10 9v4.5m0-6.5v.5"
              stroke="var(--accent)"
              stroke-width="1.7"
              stroke-linecap="round"
            />
          </svg>
        </div>
        <div class="head-text">
          <p class="title">{notice || "No files to transfer"}</p>
          {#if targetPath}
            <p class="sub" title={targetPath}>→ {destShort}</p>
          {/if}
        </div>
      </div>
      <div class="actions">
        <button class="btn btn--primary" onclick={onClose}>Close</button>
      </div>
    {/if}
  </div>
</main>

<style>
  .explorer-page {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 40px 16px 16px;
    font-family: var(--font-sf);
    box-sizing: border-box;
  }
  .card {
    width: 100%;
    background: var(--glass-bg);
    border: 1px solid var(--glass-border);
    backdrop-filter: blur(48px) saturate(180%);
    border-radius: 16px;
    box-shadow: var(--card-shadow);
    padding: 15px 16px;
    display: flex;
    flex-direction: column;
    gap: 11px;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }
  .head-text {
    flex: 1;
    min-width: 0;
  }
  .spinner {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    flex-shrink: 0;
    border: 2px solid rgba(56, 152, 255, 0.25);
    border-top-color: var(--accent);
    animation: spin-smooth 1.2s linear infinite;
  }
  .status-icon {
    width: 32px;
    height: 32px;
    border-radius: 10px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .status-icon--ok {
    background: rgba(48, 209, 88, 0.14);
  }
  .status-icon--error {
    background: rgba(255, 69, 58, 0.14);
  }
  .status-icon--cancel {
    background: rgba(255, 159, 10, 0.14);
  }
  .status-icon--info {
    background: rgba(56, 152, 255, 0.14);
  }
  .title {
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
    margin: 0;
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font-size: 11px;
    color: var(--text-secondary);
    margin: 2px 0 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .speed {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--accent);
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }
  .bar {
    height: 4px;
    background: var(--surface-3);
    border-radius: 100px;
    overflow: hidden;
    position: relative;
  }
  .fill {
    height: 100%;
    width: 100%;
    background: linear-gradient(90deg, var(--accent), #5e5ce6);
    border-radius: 100px;
    transform-origin: left center;
    transform: scaleX(var(--p, 0));
    transition: transform 0.3s cubic-bezier(0.22, 1, 0.36, 1);
    will-change: transform;
  }
  .fill--indet {
    width: 38%;
    transform: translateX(-100%);
    animation: explorer-indeterminate 1.8s cubic-bezier(0.4, 0, 0.2, 1) infinite;
  }
  @keyframes explorer-indeterminate {
    0% {
      transform: translateX(-100%) scaleX(0.75);
    }
    50% {
      transform: translateX(90%) scaleX(1.25);
    }
    100% {
      transform: translateX(265%) scaleX(0.75);
    }
  }
  .meta-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }
  .current {
    flex: 1;
    min-width: 0;
    font-size: 11px;
    font-family: Consolas, monospace;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .counts {
    flex-shrink: 0;
    font-size: 10px;
    font-weight: 500;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }
  .footer-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 2px;
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .pool-chip {
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.04em;
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--seg-bg);
    color: var(--text-secondary);
  }
  .pool-chip--workers {
    background: rgba(56, 152, 255, 0.16);
    color: var(--accent);
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }
  .pill {
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    font-family: var(--font-sf);
    border-radius: 6px;
    padding: 4px 10px;
    cursor: pointer;
    transition: background 0.15s;
  }
  .pill--pause {
    color: var(--yellow);
    background: rgba(255, 214, 10, 0.12);
    border: 1px solid rgba(255, 214, 10, 0.28);
  }
  .pill--pause:hover {
    background: rgba(255, 214, 10, 0.22);
  }
  .pill--cancel {
    color: var(--red);
    background: rgba(255, 84, 73, 0.12);
    border: 1px solid rgba(255, 84, 73, 0.28);
  }
  .pill--cancel:hover {
    background: rgba(255, 84, 73, 0.22);
  }
  .err-msg {
    font-size: 11px;
    color: var(--red);
    margin: 0;
    line-height: 1.4;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 2px;
  }
  .btn {
    padding: 7px 14px;
    border-radius: 10px;
    font-size: 12px;
    font-weight: 600;
    font-family: var(--font-sf);
    cursor: pointer;
    border: none;
    transition:
      background 0.15s,
      opacity 0.15s;
  }
  .btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  .btn--primary {
    background: var(--accent);
    color: #fff;
  }
  .btn--primary:hover {
    background: var(--accent-hover);
  }
  .btn--ghost {
    background: var(--surface-2);
    border: 1px solid var(--glass-border);
    color: var(--text-primary);
  }
  .btn--ghost:hover {
    background: var(--glass-hover);
  }
  @media (prefers-reduced-motion: reduce) {
    .fill {
      transition: none;
    }
    .fill--indet {
      animation: none;
      width: 100%;
      transform: none;
      opacity: 0.65;
    }
    .spinner {
      animation: none;
      border-color: var(--accent);
    }
  }
</style>
