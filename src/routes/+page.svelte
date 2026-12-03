<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { basename } from "$lib/format";
  import { emptyErrorSummary } from "$lib/transfer";
  import { transfer } from "$lib/stores/transfer.svelte";
  import { updater } from "$lib/stores/updater.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import { queue } from "$lib/stores/queue.svelte";
  import type { QueueJob } from "$lib/types";
  import {
    listenWarpProgress,
    listenWarpError,
    listenWarpVerifying,
    listenHealthWarning,
    undoLast,
    compareTransfer,
    portableMode,
  } from "$lib/services/warp";
  import { setNormalWindow as setNormalWindowSvc } from "$lib/services/window";
  import { createKeyHandler } from "$lib/services/keyboard";

  import Background from "$lib/components/Background.svelte";
  import Toast from "$lib/components/Toast.svelte";
  import TrafficLights from "$lib/components/TrafficLights.svelte";
  import SyncWarningModal from "$lib/components/SyncWarningModal.svelte";
  import DropConflictModal from "$lib/components/DropConflictModal.svelte";
  import UpdateModal from "$lib/components/UpdateModal.svelte";
  import RecentPanel from "$lib/components/RecentPanel.svelte";
  import AppearanceModal from "$lib/components/AppearanceModal.svelte";
  import PathCard from "$lib/components/PathCard.svelte";
  import ModePicker from "$lib/components/ModePicker.svelte";
  import OptionsPanel from "$lib/components/OptionsPanel.svelte";
  import ProgressCard from "$lib/components/ProgressCard.svelte";
  import ResultCards from "$lib/components/ResultCards.svelte";
  import QueuePanel from "$lib/components/QueuePanel.svelte";
  import CompareModal from "$lib/components/CompareModal.svelte";
  import type { CompareSummary } from "$lib/types";

  const win = getCurrentWindow();
  let isPortable = $state(false);

  // Keep document theme/scale in sync with ui store
  $effect(() => {
    // Access to track
    void ui.theme;
    void ui.scale;
    ui.applyThemeAndScale(true);
  });

  async function setNormalWindow() {
    await setNormalWindowSvc(ui);
  }

  onMount(() => {
    getVersion()
      .then((v) => updater.initUpdater(v))
      .catch(() => setNormalWindow());
    portableMode()
      .then((p) => (isPortable = p))
      .catch(() => (isPortable = false));
    transfer.initFromStorage();
    queue.initFromStorage();
    ui.loadThemeAndScale(false);
    void setNormalWindow();

    const unlisten: Array<() => void> = [];
    (async () => {
      unlisten.push(await listenWarpProgress((p) => transfer.handleProgress(p)));
      unlisten.push(await listenWarpError((m) => transfer.handleWarpError(m)));
      unlisten.push(await listenWarpVerifying(() => transfer.handleWarpVerifying()));
      unlisten.push(await listenHealthWarning((slow) => transfer.handleHealthWarning(slow)));
      unlisten.push(
        await win.onDragDropEvent((e) => {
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
            if (paths.length > 0) {
              const p = paths[0];
              if (!p) return;
              if (target === "source") transfer.setSource(p);
              else if (target === "dest") transfer.setDest(p);
              else if (!transfer.sourcePath) transfer.setSource(p);
              else if (!transfer.destPath) transfer.setDest(p);
              else {
                ui.dropConflict = true;
                ui._pendingDrop = p;
              }
            }
          } else {
            ui.dragTarget = null;
            ui.isDragging = false;
          }
        }),
      );
    })();

    const onKey = createKeyHandler(transfer, ui, {
      handleStart,
      reset,
    });
    window.addEventListener("keydown", onKey);
    const _autoCheck = setTimeout(() => updater.checkForUpdates(true), 4000);
    return () => {
      unlisten.forEach((fn) => fn());
      window.removeEventListener("keydown", onKey);
      clearTimeout(_autoCheck);
    };
  });

  function handleStart() {
    if (transfer.mode === "sync" && !ui.showSyncWarning) {
      ui.showSyncWarning = true;
      return;
    }
    ui.showSyncWarning = false;
    transfer.startWarp();
  }

  function reset() {
    transfer.resetTransferOnly();
    ui.resetUi();
  }

  let undoing = $state(false);

  async function undoLastTransfer() {
    if (undoing) return;
    undoing = true;
    try {
      const message = await undoLast();
      updater.showToast(message);
    } catch (e) {
      updater.showToast(e instanceof Error ? e.message : String(e));
    } finally {
      undoing = false;
    }
  }

  function addToQueue() {
    if (queue.add(transfer.currentJobConfig())) {
      updater.showToast("Added to queue");
    } else {
      updater.showToast("That job is already in the queue");
    }
  }

  async function loadQueuedJob(job: QueueJob, scan = true) {
    transfer.sourcePath = job.source;
    transfer.destPath = job.dest;
    transfer.mode = job.mode;
    transfer.conflict = job.conflict;
    transfer.folderMode = job.folderMode;
    transfer.throttle = job.throttle;
    transfer.verify = job.verify;
    transfer.verifyMode = job.verifyMode;
    transfer.workers = job.workers ?? 0;
    transfer.filter = job.filter ?? "";
    ui.showQueue = false;
    if (scan) {
      await Promise.all([transfer.setSource(job.source), transfer.setDest(job.dest)]);
      transfer.workers = job.workers ?? 0;
    }
  }

  async function runQueue() {
    ui.showQueue = false;
    const batchErrors: string[] = [];
    const combined = await queue.run(async (job) => {
      await loadQueuedJob(job, true);
      await transfer.startWarp();
      if (transfer.errorLogs.length > 0) {
        for (const err of transfer.errorLogs) {
          if (batchErrors.length < 500) batchErrors.push(err);
        }
      }
      return transfer.lastSummary ?? emptyErrorSummary("Transfer returned no summary");
    });
    if (combined) {
      transfer.lastSummary = combined;
      transfer.errorLogs = batchErrors;
    }
  }

  let compareResult = $state<CompareSummary | null>(null);
  let compareBusy = $state(false);
  let compareError = $state("");

  async function runCompare() {
    ui.showCompare = true;
    compareBusy = true;
    compareError = "";
    compareResult = null;
    try {
      compareResult = await compareTransfer({
        source: transfer.sourcePath,
        destination: transfer.destPath,
        mode: transfer.mode,
        folderMode: transfer.folderMode,
        filter: transfer.filter || undefined,
      });
    } catch (e) {
      compareError = e instanceof Error ? e.message : String(e);
    } finally {
      compareBusy = false;
    }
  }
</script>

<Background />

{#if ui.showSyncWarning}
  <SyncWarningModal
    destPath={transfer.destPath}
    onCancel={() => (ui.showSyncWarning = false)}
    onConfirm={() => {
      ui.showSyncWarning = false;
      transfer.startWarp();
    }}
  />
{/if}
{#if ui.dropConflict}
  <DropConflictModal
    pendingPath={ui._pendingDrop}
    onCancel={() => {
      ui.dropConflict = false;
      ui._pendingDrop = "";
    }}
    onPick={(slot) =>
      ui.applyDropToPending(
        slot,
        (p) => transfer.setSource(p),
        (p) => transfer.setDest(p),
      )}
  />
{/if}
{#if ui.showRecent}
  <RecentPanel
    entries={transfer.recentTransfers}
    onLoad={(r) => {
      transfer.loadRecent(r);
      ui.showRecent = false;
    }}
    onClear={() => {
      transfer.recentTransfers = [];
      localStorage.removeItem("warp-recent");
      ui.showRecent = false;
    }}
    onClose={() => (ui.showRecent = false)}
  />
{/if}
{#if ui.showQueue}
  <QueuePanel
    {queue}
    onLoad={loadQueuedJob}
    onRun={runQueue}
    onClose={() => (ui.showQueue = false)}
  />
{/if}
{#if ui.showCompare}
  <CompareModal
    result={compareResult}
    busy={compareBusy}
    error={compareError}
    onClose={() => (ui.showCompare = false)}
  />
{/if}
{#if ui.showAppearance}
  <AppearanceModal onClose={() => (ui.showAppearance = false)} />
{/if}
{#if updater.showUpdateModal && updater.updateInfo}
  <UpdateModal
    version={updater.updateInfo.version}
    currentVersion={updater.APP_VERSION}
    body={updater.updateInfo.body ?? ""}
    phase={updater.updateState}
    progress={updater.updateProgress}
    onDismiss={() => (updater.showUpdateModal = false)}
    onInstall={updater.installUpdate}
  />
{/if}
<Toast message={updater.toast} />
<TrafficLights
  recentCount={transfer.recentTransfers.length}
  isProcessing={transfer.isProcessing}
  lastSummary={transfer.lastSummary}
  updateState={updater.updateState}
  updateVersion={updater.updateInfo?.version ?? ""}
  onRecentToggle={() => {
    ui.showRecent = !ui.showRecent;
    if (ui.showRecent) ui.showAppearance = false;
  }}
  onAppearanceToggle={() => {
    ui.showAppearance = !ui.showAppearance;
    if (ui.showAppearance) ui.showRecent = false;
  }}
  onUpdateOpen={() => (updater.showUpdateModal = true)}
/>

<main class="page">
  <div class="shell">
    <div class="header">
      <h1 class="header-title">Warp</h1>
      <p class="header-sub">
        High-speed file transfer{#if isPortable}<span class="portable-badge"> · Portable</span>{/if}
      </p>
    </div>

    {#if transfer.isProcessing}
      <ProgressCard
        progress={transfer.progress}
        currentFile={transfer.currentFile}
        speed={transfer.speed}
        filesDone={transfer.filesDone}
        filesTotal={transfer.filesTotal}
        etaSeconds={transfer.etaSeconds}
        isIndeterminate={transfer.isIndeterminate}
        isQueueRunning={queue.isRunning}
        queueIndex={queue.index}
        queueTotal={queue.total}
        sourcePath={transfer.sourcePath}
        destPath={transfer.destPath}
        transferredFiles={transfer.transferredFiles}
        onCancel={() => transfer.cancelTransfer()}
        activeWorkers={transfer.liveWorkers}
        shardsDone={transfer.shardsDone}
        shardsTotal={transfer.shardsTotal}
        paused={transfer.paused}
        onTogglePause={() => transfer.togglePause()}
      />
    {:else if !transfer.lastSummary}
      <PathCard
        sourcePath={transfer.sourcePath}
        destPath={transfer.destPath}
        sourceInfo={transfer.sourceInfo}
        destInfo={transfer.destInfo}
        isScanning={transfer.isScanning}
        isScanningDest={transfer.isScanningDest}
        bind:dragTarget={ui.dragTarget}
        isDragging={ui.isDragging}
        onBrowseSource={() => transfer.browseSource()}
        onBrowseDest={() => transfer.browseDest()}
        onClearSource={() => {
          transfer.sourcePath = "";
          transfer.sourceInfo = null;
        }}
        onClearDest={() => {
          transfer.destPath = "";
          transfer.destInfo = null;
        }}
        onSwap={() => transfer.swapPaths()}
      />

      <ModePicker bind:mode={transfer.mode} />

      <OptionsPanel
        bind:folderMode={transfer.folderMode}
        bind:conflict={transfer.conflict}
        bind:throttle={transfer.throttle}
        bind:verify={transfer.verify}
        bind:verifyMode={transfer.verifyMode}
        bind:customSpeed={transfer.customSpeed}
        bind:customSpeedValue={transfer.customSpeedValue}
        bind:workers={transfer.workers}
        bind:filter={transfer.filter}
        mode={transfer.mode}
        destPath={transfer.destPath}
        sourcePath={transfer.sourcePath}
        sourceInfo={transfer.sourceInfo}
        destInfo={transfer.destInfo}
      />

      {#if transfer.overlappingPath}
        <div class="warn warn--red">
          <p class="warn-text">
            ! <strong>Invalid paths:</strong>
            {transfer.overlappingPath}. Choose a different destination.
          </p>
        </div>
      {/if}
      {#if transfer.crossDriveMove}
        <div class="warn warn--orange">
          <p class="warn-text">
            ! <strong>Cross-drive move:</strong> Robocopy will copy files to {transfer.destInfo
              ?.drive ?? "dest"} then delete from {transfer.sourceInfo?.drive ?? "source"}. If
            cancelled mid-transfer, source files may be partially deleted. Consider using
            <strong>Copy</strong> instead.
          </p>
        </div>
      {/if}
      {#if transfer.slowDrive}
        <div class="warn warn--orange">
          <p class="warn-text">! <strong>Slow drive:</strong> Using 2 lanes for best speed</p>
        </div>
      {/if}

      <button
        onclick={handleStart}
        disabled={!transfer.canStart}
        class="engage"
        class:engage--accent={transfer.canStart}
        class:engage--disabled={!transfer.canStart}
        style="margin-top: 14px">{transfer.startLabel}</button
      >

      <div class="queue-actions">
        <button onclick={addToQueue} disabled={!transfer.canStart} class="queue-btn"
          >+ Add to queue</button
        >
        <button onclick={() => (ui.showQueue = !ui.showQueue)} class="queue-btn"
          >Queue ({queue.jobs.length})</button
        >
        <button onclick={runCompare} disabled={!transfer.canStart} class="queue-btn">Compare</button
        >
      </div>

      <p class="hint">
        {#if transfer.sourcePath && transfer.destPath && transfer.sourceInfo && !transfer.sourceInfo.isFile && !transfer.destInfo?.isFile}
          {@const effectiveDest =
            transfer.folderMode === "into" &&
            basename(transfer.destPath).toLowerCase() !==
              basename(transfer.sourcePath).toLowerCase()
              ? transfer.destPath.replace(/\\+$/, "") + "\\" + basename(transfer.sourcePath)
              : transfer.destPath}
          {basename(transfer.sourcePath)} -> <span class="mono">{effectiveDest}</span>
        {:else if transfer.sourcePath && !transfer.destPath}
          Now drop or browse a destination folder
        {/if}
      </p>
    {:else}
      <ResultCards
        summary={transfer.lastSummary}
        mode={transfer.mode}
        sourcePath={transfer.sourcePath}
        destPath={transfer.destPath}
        errorLogs={transfer.errorLogs}
        onReset={reset}
        onUndo={undoLastTransfer}
        {undoing}
      />
    {/if}

    {#if !isPortable}
      <button
        onclick={() => updater.checkForUpdates()}
        disabled={updater.updateState === "checking"}
        title="Check for updates"
        class="check-updates"
      >
        {updater.updateState === "checking" ? "Checking..." : "Check for updates"}
      </button>
    {/if}
  </div>
</main>

<style>
  .page {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 0 16px;
    margin: 0;
    font-family: var(--font-sf);
    cursor: default;
    box-sizing: border-box;
  }
  .shell {
    width: 100%;
    max-width: 480px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .header {
    text-align: center;
    margin-bottom: 4px;
  }
  .header-title {
    font-size: 34px;
    font-weight: 700;
    letter-spacing: -0.04em;
    color: var(--text-primary);
    margin: 0;
    line-height: 1;
    cursor: default;
    user-select: none;
  }
  .header-sub {
    margin: 3px 0 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    letter-spacing: 0.01em;
  }
  .portable-badge {
    color: var(--accent);
    font-weight: 700;
  }
  .warn {
    border-radius: 12px;
    padding: 12px 16px;
    border-width: 1.5px;
  }
  .warn--orange {
    background: rgba(255, 170, 43, 0.14);
    border: 1.5px solid rgba(255, 170, 43, 0.35);
  }
  .warn--red {
    background: rgba(255, 84, 73, 0.14);
    border: 1.5px solid rgba(255, 84, 73, 0.38);
  }
  .warn-text {
    font-size: 12px;
    font-weight: 600;
    margin: 0;
    line-height: 1.5;
  }
  .warn--orange .warn-text {
    color: var(--orange);
  }
  .warn--red .warn-text {
    color: var(--red);
  }
  .engage {
    width: 100%;
    padding: 13px;
    border-radius: 14px;
    border: none;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.01em;
    transition: all 0.15s;
    font-family: var(--font-sf);
    margin-top: 6px;
    outline: none;
  }
  .engage--accent {
    background: var(--accent);
    color: #fff;
    box-shadow: 0 2px 20px rgba(56, 152, 255, 0.28);
    cursor: pointer;
  }
  .engage--accent:hover {
    background: var(--accent-hover);
  }
  .engage--disabled {
    background: var(--disabled-bg);
    border: 1px solid var(--disabled-border);
    color: var(--text-secondary);
    cursor: not-allowed;
    box-shadow: none;
  }
  .queue-actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
  .queue-btn {
    flex: 1;
    padding: 9px;
    border-radius: 11px;
    border: 1px solid var(--glass-border);
    background: var(--glass-bg);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }
  .queue-btn:hover:not(:disabled) {
    background: var(--glass-hover);
  }
  .queue-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .hint {
    text-align: center;
    font-size: 11px;
    color: var(--text-secondary);
    margin: -5px 0 0;
  }
  .mono {
    font-family: monospace;
    font-size: 10px;
  }
  .check-updates {
    display: block;
    margin: 8px auto 0;
    background: none;
    border: none;
    padding: 4px 12px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    cursor: pointer;
    font-family: var(--font-sf);
    letter-spacing: 0.02em;
    transition: color 0.15s;
  }
  .check-updates:hover {
    color: var(--accent);
  }
  .check-updates:disabled {
    cursor: default;
  }
  :global(*) {
    box-sizing: border-box;
  }
  :global(body) {
    margin: 0;
    overflow: auto;
    background: transparent;
    -webkit-font-smoothing: antialiased;
    -moz-osx-font-smoothing: grayscale;
  }
  :global(::-webkit-scrollbar) {
    width: 4px;
  }
  :global(::-webkit-scrollbar-track) {
    background: transparent;
  }
  :global(::-webkit-scrollbar-thumb) {
    background: var(--scrollbar-thumb);
    border-radius: 4px;
  }
  :global(button:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  @keyframes update-pulse {
    0%,
    100% {
      box-shadow: 0 0 0 0 rgba(10, 132, 255, 0.35);
    }
    50% {
      box-shadow: 0 0 0 4px rgba(10, 132, 255, 0);
    }
  }
  @keyframes update-indeterminate {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(300%);
    }
  }
</style>
