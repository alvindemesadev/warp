<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { basename, compactPath } from "$lib/format";
  import { transfer } from "$lib/stores/transfer.svelte";
  import { updater } from "$lib/stores/updater.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import { queue } from "$lib/stores/queue.svelte";
  import {
    listenWarpProgress,
    listenWarpError,
    listenFailedFile,
    listenWarpVerifying,
    listenHealthWarning,
    listenCliLoad,
    undoLast,
    getSystemInfo,
    openFolder,
    openLogFile,
    takeStartupArgs,
    cancelWarp,
  } from "$lib/services/warp";
  import {
    setNormalWindow as setNormalWindowSvc,
    setCompactWindow as setCompactWindowSvc,
    resizeCompactResult,
  } from "$lib/services/window";
  import { createKeyHandler } from "$lib/services/keyboard";
  import { attachDragDropListener } from "$lib/services/dragdrop";
  import { executeQueue, applyCliLaunch } from "$lib/services/queueRunner";

  import Background from "$lib/components/Background.svelte";
  import Toast from "$lib/components/Toast.svelte";
  import TrafficLights from "$lib/components/TrafficLights.svelte";
  import SyncWarningModal from "$lib/components/SyncWarningModal.svelte";
  import DropConflictModal from "$lib/components/DropConflictModal.svelte";
  import ConfirmModal from "$lib/components/ConfirmModal.svelte";
  import UpdateModal from "$lib/components/UpdateModal.svelte";
  import RecentPanel from "$lib/components/RecentPanel.svelte";
  import AppearanceModal from "$lib/components/AppearanceModal.svelte";
  import PathCard from "$lib/components/PathCard.svelte";
  import ModePicker from "$lib/components/ModePicker.svelte";
  import OptionsPanel from "$lib/components/OptionsPanel.svelte";
  import ProgressCard from "$lib/components/ProgressCard.svelte";
  import ResultCards from "$lib/components/ResultCards.svelte";
  import ExplorerTransferCard from "$lib/components/ExplorerTransferCard.svelte";

  const win = getCurrentWindow();
  let isPortable = $state(false);
  let lastResultIsQueue = $state(false);
  let prefsReady = $state(false);
  let confirmMode = $state<"cancel" | "close" | null>(null);
  let explorerMode = $state(false);
  let startupReady = $state(false);
  let explorerPreparing = $state(false);
  let explorerNotice = $state("");
  let explorerItemCount = $state(0);
  let explorerTarget = $state("");
  let explorerVerb = $state<"copy" | "move">("copy");
  let compactSetup: Promise<void> = Promise.resolve();

  async function setNormalWindow() {
    await setNormalWindowSvc(ui);
  }

  function enterExplorerCard(info: {
    mode: "copy" | "move";
    target: string;
    count: number;
    notice: string;
  }) {
    const wasCompact = explorerMode;
    explorerMode = true;
    explorerVerb = info.mode;
    explorerTarget = info.target || explorerTarget;
    explorerItemCount =
      transfer.isProcessing || queue.isRunning ? explorerItemCount + info.count : info.count;
    explorerNotice = info.notice;
    if (info.count > 0 && !transfer.isProcessing && !queue.isRunning) {
      explorerPreparing = true;
    }
    ui.showQueue = false;
    ui.showRecent = false;
    ui.showAppearance = false;
    if (!wasCompact) {
      compactSetup = setCompactWindowSvc();
    }
  }

  $effect(() => {
    document.documentElement.classList.toggle("explorer-compact", explorerMode);
    return () => document.documentElement.classList.remove("explorer-compact");
  });

  $effect(() => {
    if (
      explorerMode &&
      transfer.lastSummary &&
      !transfer.lastSummary.errorMessage &&
      !transfer.isProcessing &&
      !queue.isRunning
    ) {
      void compactSetup.then(() => resizeCompactResult());
    }
  });

  function closeExplorerWindow() {
    if (transfer.isProcessing || queue.isRunning) {
      confirmMode = "close";
      return;
    }
    try {
      void win.close();
    } catch {}
  }

  function runCliPayload(payload: Parameters<typeof applyCliLaunch>[0]) {
    const msg = applyCliLaunch(payload, transfer, queue, ui, {
      onCompactMode: (info) => enterExplorerCard(info),
      onAutoStartSingle: () => {
        if (transfer.sourcePath && transfer.destPath && !transfer.isProcessing) {
          handleStart();
          explorerPreparing = false;
        }
      },
      onStartBatch: () => {
        void runQueue();
      },
    });
    if (msg && !explorerMode) updater.showToast(msg);
  }

  $effect(() => {
    // Track preference fields so changes persist automatically after init.
    void transfer.mode;
    void transfer.conflict;
    void transfer.folderMode;
    void transfer.verify;
    void transfer.verifyMode;
    void transfer.throttle;
    void transfer.customSpeed;
    void transfer.customSpeedValue;
    void transfer.filter;
    if (prefsReady) transfer.persistPrefs();
  });

  onMount(() => {
    getVersion()
      .then((v) => updater.initUpdater(v))
      .catch(() => {});
    getSystemInfo()
      .then((info) => {
        isPortable = info.isPortable;
      })
      .catch(() => {
        isPortable = false;
      });
    transfer.initFromStorage();
    queue.clear();
    prefsReady = true;
    ui.loadThemeAndScale(false);

    let disposed = false;
    const unlisten: Array<() => void> = [];
    const trackUnlisten = (fn: () => void) => {
      if (disposed) fn();
      else unlisten.push(fn);
    };
    (async () => {
      trackUnlisten(await listenWarpProgress((p) => transfer.handleProgress(p)));
      trackUnlisten(await listenWarpError((m) => transfer.handleWarpError(m)));
      trackUnlisten(await listenFailedFile((p) => transfer.handleFailedFile(p)));
      trackUnlisten(await listenWarpVerifying(() => transfer.handleWarpVerifying()));
      trackUnlisten(
        await listenHealthWarning((slow, target) => transfer.handleHealthWarning(slow, target)),
      );
      trackUnlisten(await listenCliLoad((payload) => runCliPayload(payload)));
      trackUnlisten(await attachDragDropListener(win, transfer, ui));
      let enteredCompact = false;
      try {
        const startup = await takeStartupArgs();
        if (startup && !disposed) {
          enteredCompact = !!startup.compact;
          startupReady = true;
          runCliPayload(startup);
        }
      } catch {}
      if (!enteredCompact && !disposed) {
        startupReady = true;
        void setNormalWindow();
      }
    })();

    const onKey = createKeyHandler(
      transfer,
      ui,
      {
        handleStart,
        reset,
        requestCancel: () => {
          confirmMode = "cancel";
        },
      },
      updater,
    );
    window.addEventListener("keydown", onKey);
    const _autoCheck = setTimeout(() => updater.checkForUpdates(true), 4000);
    return () => {
      disposed = true;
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
    lastResultIsQueue = false;
    void transfer.startWarp({
      onSuccess: () => {
        // Auto-drain any items silently queued from Explorer while this job ran.
        if (!queue.isRunning && queue.jobs.length > 0) {
          void runQueue();
        }
      },
    });
  }

  function reset() {
    lastResultIsQueue = false;
    transfer.resetTransferOnly();
    ui.resetUi();
  }

  async function confirmCancelOrClose() {
    const mode = confirmMode;
    confirmMode = null;
    if (mode === "close") {
      try {
        await cancelWarp();
      } catch {}
      try {
        await win.close();
      } catch {}
    } else if (mode === "cancel") {
      await transfer.cancelTransfer();
    }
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

  async function handleOpenDest() {
    try {
      await openFolder(transfer.destPath);
    } catch (e) {
      updater.showToast(e instanceof Error ? e.message : String(e));
    }
  }

  async function handleOpenLog() {
    try {
      await openLogFile();
    } catch (e) {
      updater.showToast(e instanceof Error ? e.message : String(e));
    }
  }

  function handleRetryFailed() {
    if (!transfer.sourcePath || !transfer.destPath) return;
    if (transfer.failedFiles.length > 0) {
      const files = [...transfer.failedFiles];
      const baseSrc = transfer.sourcePath.replace(/[\\/]+$/, "");
      const baseDst =
        !transfer.sourceInfo?.isFile &&
        transfer.folderMode === "into" &&
        basename(transfer.destPath).toLowerCase() !== basename(transfer.sourcePath).toLowerCase()
          ? transfer.destPath.replace(/[\\/]+$/, "") + "\\" + basename(transfer.sourcePath)
          : transfer.destPath.replace(/[\\/]+$/, "");
      let added = 0;
      for (const filePath of files) {
        const normSrc = filePath.replace(/\//g, "\\");
        const normBase = baseSrc.replace(/\//g, "\\");
        let targetDir = baseDst;
        if (
          !transfer.sourceInfo?.isFile &&
          normSrc.toLowerCase().startsWith(normBase.toLowerCase() + "\\")
        ) {
          const rel = normSrc.slice(normBase.length + 1);
          const idx = rel.lastIndexOf("\\");
          if (idx > 0) targetDir = baseDst + "\\" + rel.slice(0, idx);
        }
        const ok = queue.add({
          source: filePath,
          dest: targetDir,
          mode: transfer.mode === "sync" ? "copy" : transfer.mode,
          conflict: "overwrite",
          folderMode: "merge",
          throttle: 0,
          verify: transfer.verify,
          verifyMode: transfer.verifyMode,
          workers: 1,
        });
        if (ok) added += 1;
      }
      if (added > 0) {
        lastResultIsQueue = true;
        void runQueue();
        return;
      }
    }
    const prevConflict = transfer.conflict;
    transfer.conflict = "skip";
    lastResultIsQueue = false;
    void transfer.startWarp().finally(() => {
      transfer.conflict = prevConflict;
    });
  }

  async function runQueue() {
    const finished = await executeQueue(queue, transfer, ui, { scan: !explorerMode });
    explorerPreparing = false;
    if (finished) lastResultIsQueue = true;
  }
</script>

{#if startupReady}
  {#if !explorerMode}
    <Background />
  {/if}

  {#if confirmMode}
    <ConfirmModal
      title={confirmMode === "close" ? "Close Warp?" : "Cancel transfer?"}
      body={confirmMode === "close"
        ? "A transfer is currently running. Closing Warp will cancel it immediately."
        : "A transfer is currently running. Cancel it now?"}
      confirmLabel={confirmMode === "close" ? "Close & Cancel" : "Cancel transfer"}
      cancelLabel="Keep running"
      onCancel={() => (confirmMode = null)}
      onConfirm={confirmCancelOrClose}
    />
  {/if}
  {#if explorerMode}
    <ExplorerTransferCard
      mode={explorerVerb}
      itemCount={explorerItemCount}
      targetPath={explorerTarget || transfer.destPath}
      currentFile={transfer.currentFile}
      progress={transfer.progress}
      speed={transfer.speed}
      etaSeconds={transfer.etaSeconds}
      filesDone={transfer.filesDone}
      filesTotal={transfer.filesTotal}
      activeWorkers={transfer.liveWorkers}
      paused={transfer.paused}
      isPreparing={explorerPreparing &&
        !transfer.isProcessing &&
        !queue.isRunning &&
        !transfer.lastSummary}
      isProcessing={transfer.isProcessing || queue.isRunning}
      isIndeterminate={transfer.isIndeterminate}
      batchIndex={queue.index}
      batchTotal={queue.total}
      summary={transfer.isProcessing || queue.isRunning ? null : transfer.lastSummary}
      notice={explorerNotice}
      {undoing}
      onCancel={() => {
        confirmMode = "cancel";
      }}
      onTogglePause={() => transfer.togglePause()}
      onClose={closeExplorerWindow}
      onOpenDest={handleOpenDest}
      onUndo={undoLastTransfer}
      onRetryFailed={handleRetryFailed}
    />
  {:else}
    {#if ui.showSyncWarning}
      <SyncWarningModal
        destPath={transfer.destPath}
        onCancel={() => (ui.showSyncWarning = false)}
        onConfirm={() => {
          ui.showSyncWarning = false;
          lastResultIsQueue = false;
          void transfer.startWarp({
            onSuccess: () => {
              if (!queue.isRunning && queue.jobs.length > 0) {
                void runQueue();
              }
            },
          });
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
        onInstall={() => updater.installUpdate()}
      />
    {/if}
    <Toast message={updater.toast} />
    <TrafficLights
      recentCount={transfer.recentTransfers.length}
      isProcessing={transfer.isProcessing}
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
      onRequestCloseConfirm={() => {
        confirmMode = "close";
      }}
    />

    <main class="page">
      <div class="shell">
        <div class="header">
          <h1 class="header-title">Warp</h1>
          <p class="header-sub">
            High-speed file transfer{#if isPortable}<span class="portable-badge">
                · Portable</span
              >{/if}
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
            speedSamples={transfer.speedSamples}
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
            onClearSource={() => transfer.setSource("")}
            onClearDest={() => transfer.setDest("")}
            onSwap={() => transfer.swapPaths()}
          />

          <ModePicker
            bind:mode={transfer.mode}
            sourceIsFile={transfer.sourceInfo?.isFile ?? false}
          />

          <OptionsPanel
            bind:folderMode={transfer.folderMode}
            bind:conflict={transfer.conflict}
            bind:verify={transfer.verify}
            bind:verifyMode={transfer.verifyMode}
            bind:filter={transfer.filter}
            mode={transfer.mode}
            destPath={transfer.destPath}
            sourcePath={transfer.sourcePath}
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
              <p class="warn-text">
                ! <strong
                  >Slow drive{transfer.slowDriveLabel
                    ? ` (${transfer.slowDriveLabel})`
                    : ""}:</strong
                >
                Using 2 lanes for best speed
              </p>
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

          <p class="hint">
            {#if transfer.sourcePath && transfer.destPath && transfer.sourceInfo && !transfer.destInfo?.isFile}
              {@const effectiveDest =
                !transfer.sourceInfo.isFile &&
                transfer.folderMode === "into" &&
                basename(transfer.destPath).toLowerCase() !==
                  basename(transfer.sourcePath).toLowerCase()
                  ? transfer.destPath.replace(/\\+$/, "") + "\\" + basename(transfer.sourcePath)
                  : transfer.destPath}
              {basename(transfer.sourcePath)} ->
              <span class="mono" title={effectiveDest}>{compactPath(effectiveDest, 42)}</span>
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
            errorsTruncated={transfer.errorsTruncated}
            isQueueResult={lastResultIsQueue}
            onReset={reset}
            onUndo={undoLastTransfer}
            onOpenDest={handleOpenDest}
            onOpenLog={handleOpenLog}
            onRetryFailed={handleRetryFailed}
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
  {/if}
{/if}

<style>
  .page {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 52px 16px 24px;
    margin: 0;
    overflow-x: hidden;
    overflow-y: auto;
    font-family: var(--font-sf);
    cursor: default;
    box-sizing: border-box;
  }
  .shell {
    width: 100%;
    max-width: 480px;
    margin-block: auto;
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
  .hint {
    text-align: center;
    font-size: 11px;
    color: var(--text-secondary);
    margin: 4px 0 0;
    max-width: 100%;
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  .mono {
    font-family: monospace;
    font-size: 10px;
    overflow-wrap: anywhere;
    word-break: break-all;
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
    background: transparent;
    -webkit-font-smoothing: antialiased;
    -moz-osx-font-smoothing: grayscale;
  }
  :global(button:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
