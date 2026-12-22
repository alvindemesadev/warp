<script lang="ts">
  import ModalShell from "./ModalShell.svelte";
  // `phase` (not `state`) — a prop named `state` collides with the $state rune.
  let {
    version = "",
    currentVersion = "",
    body = "",
    phase = "idle",
    progress = 0,
    onDismiss,
    onInstall,
  }: {
    version: string;
    currentVersion: string;
    body: string;
    phase: string;
    progress: number;
    onDismiss: () => void;
    onInstall: () => void;
  } = $props();

  // Bar scale via a CSS custom property (CSSOM) — GPU-composited and keeps strict CSP intact.
  let fillEl = $state<HTMLDivElement | null>(null);
  $effect(() => {
    const ratio = Math.min(1, Math.max(0, progress / 100));
    fillEl?.style.setProperty("--p", String(ratio));
  });
</script>

<ModalShell
  ariaLabel="Update available"
  variant="center"
  zIndex={200}
  dismissible={phase !== "downloading" && phase !== "installing"}
  {onDismiss}
>
  <div class="modal">
    <div class="head">
      <div class="icon">
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none">
          <path
            d="M10 3v10m0 0l-4-4m4 4l4-4"
            stroke="var(--accent)"
            stroke-width="1.7"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <path
            d="M3.5 14.5v1a2 2 0 002 2h9a2 2 0 002-2v-1"
            stroke="var(--accent)"
            stroke-width="1.7"
            stroke-linecap="round"
          />
        </svg>
      </div>
      <div>
        <p class="title">
          {phase === "downloading"
            ? "Downloading update..."
            : phase === "installing"
              ? "Installing update..."
              : "Update available"}
        </p>
        <p class="sub">Warp v{currentVersion} -> <strong class="accent">v{version}</strong></p>
      </div>
    </div>

    {#if body && phase !== "downloading" && phase !== "installing"}
      <div class="notes"><p class="notes-text">{body}</p></div>
    {/if}

    {#if phase === "downloading"}
      <div class="dl">
        <div
          class="bar"
          role="progressbar"
          aria-label="Update download progress"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progress > 0 ? progress : undefined}
        >
          {#if progress === 0}
            <div class="fill fill--indet"></div>
          {:else}
            <div class="fill" bind:this={fillEl}></div>
          {/if}
        </div>
        <p class="dl-label" role="status" aria-live="polite">
          {progress > 0 ? `${progress}%` : "Downloading installer..."}
        </p>
      </div>
    {:else if phase === "installing"}
      <div class="installed" role="status" aria-live="polite">
        <div class="spinner" aria-hidden="true"></div>
        <p class="installed-text">Installed — Warp will restart to finish the update.</p>
      </div>
    {/if}

    {#if phase !== "downloading" && phase !== "installing"}
      <p class="hint">
        Download the latest version and install it inside Warp. Your transfers and settings are
        kept.
      </p>
      <div class="actions">
        <button onclick={onDismiss} class="btn btn--ghost">Later</button>
        <button onclick={onInstall} class="btn btn--primary">Install Update</button>
      </div>
    {/if}
  </div>
</ModalShell>

<style>
  .modal {
    position: relative;
    z-index: 1;
    background: var(--modal-bg);
    border: 1px solid var(--modal-border);
    box-shadow: var(--modal-shadow);
    border-radius: 18px;
    padding: 24px;
    max-width: 340px;
    width: 100%;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 14px;
  }
  .icon {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    background: rgba(10, 132, 255, 0.15);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0;
  }
  .sub {
    font-size: 11px;
    color: var(--text-secondary);
    margin: 3px 0 0;
  }
  .accent {
    color: var(--accent);
  }
  .notes {
    max-height: 140px;
    overflow-y: auto;
    background: var(--surface-2);
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    padding: 10px 12px;
    margin-bottom: 14px;
  }
  .notes-text {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.55;
    margin: 0;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .dl {
    margin-bottom: 14px;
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
    animation: dl-indeterminate 1.8s cubic-bezier(0.4, 0, 0.2, 1) infinite;
  }
  @keyframes dl-indeterminate {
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
  .dl-label {
    font-size: 10px;
    color: var(--text-secondary);
    margin: 7px 0 0;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .installed {
    display: flex;
    align-items: center;
    gap: 9px;
    background: rgba(48, 209, 88, 0.08);
    border: 1px solid rgba(48, 209, 88, 0.2);
    border-radius: 10px;
    padding: 10px 12px;
    margin-bottom: 14px;
  }
  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    flex-shrink: 0;
    border: 2px solid rgba(48, 209, 88, 0.25);
    border-top-color: var(--green);
    animation: spin-smooth 1.2s linear infinite;
  }
  .installed-text {
    font-size: 11px;
    color: var(--green);
    margin: 0;
  }
  .hint {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.5;
    margin: 0 0 18px;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .btn {
    flex: 1;
    padding: 10px;
    border-radius: 10px;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.15s;
  }
  .btn--ghost {
    border: 1px solid var(--glass-border);
    background: var(--surface-2);
    color: var(--text-primary);
  }
  .btn--ghost:hover {
    background: var(--glass-hover);
  }
  .btn--primary {
    border: none;
    background: var(--accent);
    color: white;
    font-weight: 600;
  }
  .btn--primary:hover {
    background: var(--accent-hover);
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
      border-color: var(--green);
    }
  }
</style>
