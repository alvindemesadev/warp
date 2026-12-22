<script lang="ts">
  import type { Conflict, FolderMode, VerifyMode } from "$lib/types";
  import { basename } from "$lib/format";
  let {
    folderMode = $bindable("into"),
    conflict = $bindable("overwrite"),
    verify = $bindable(false),
    verifyMode = $bindable("hash"),
    mode = "copy",
    destPath = "",
    sourcePath = "",
    filter = $bindable(""),
  }: {
    folderMode: FolderMode;
    conflict: Conflict;
    verify: boolean;
    verifyMode: VerifyMode;
    mode: string;
    destPath: string;
    sourcePath: string;
    filter?: string;
  } = $props();

  const DEFAULT_FILTER = "*.tmp; *.log; node_modules; .git; __pycache__; .DS_Store; Thumbs.db";
</script>

<div class="opts">
  <div class="opts-row">
    <div class="opt-group">
      <span class="opt-label">Destination</span>
      <div class="seg" role="group" aria-label="Destination behavior">
        {#each [{ id: "into", label: "Inside folder", title: `Files land in: ${destPath && sourcePath ? basename(destPath) + "\\" + basename(sourcePath) + "\\" : "destination\\source_name\\"}` }, { id: "merge", label: "Merge contents", title: `Files land directly in: ${destPath ? basename(destPath) + "\\" : "destination\\"}` }] as opt}
          <button
            class="seg-btn"
            class:on={folderMode === opt.id}
            title={opt.title}
            onclick={() => (folderMode = opt.id as FolderMode)}>{opt.label}</button
          >
        {/each}
      </div>
    </div>
    <div class="opt-group">
      <span class="opt-label">If a file exists</span>
      <div
        class="seg"
        role="group"
        aria-label="Conflict resolution"
        class:seg--disabled={mode === "move"}
      >
        {#each [{ id: "overwrite", label: "Overwrite", title: "Replace existing files in the destination" }, { id: "skip", label: "Skip", title: "Keep existing files; only copy new ones" }] as opt}
          <button
            class="seg-btn"
            class:on={conflict === opt.id}
            disabled={mode === "move"}
            title={mode === "move" ? "Not applicable for Move" : opt.title}
            onclick={() => (conflict = opt.id as Conflict)}>{opt.label}</button
          >
        {/each}
      </div>
    </div>
  </div>
  <div class="opts-row">
    <div class="opt-group">
      <span class="opt-label">Verify</span>
      <div class="seg" role="group" aria-label="Verify after transfer">
        <button
          class="seg-btn"
          class:on={!verify}
          title="Skip post-transfer verification (fastest)"
          onclick={() => (verify = false)}>Off</button
        >
        <button
          class="seg-btn"
          class:on-green={verify}
          title="Compares SHA-256 checksums of source and destination after transfer to ensure every file is identical (byte-accurate)"
          onclick={() => {
            verify = true;
            verifyMode = "hash";
          }}>On</button
        >
      </div>
    </div>
    <div class="opt-group">
      <span class="opt-label">Skip junk</span>
      <div class="seg" role="group" aria-label="Skip junk files">
        <button
          class="seg-btn"
          class:on={filter === ""}
          title="Include all files and folders"
          onclick={() => (filter = "")}>Off</button
        >
        <button
          class="seg-btn"
          class:on-green={filter !== ""}
          title={`Skips: ${DEFAULT_FILTER}`}
          onclick={() => (filter = DEFAULT_FILTER)}>On</button
        >
      </div>
    </div>
  </div>
</div>

<style>
  .opts {
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: center;
  }
  .opts-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 14px;
    justify-content: center;
    align-items: flex-start;
  }
  .opt-group {
    display: flex;
    flex-direction: column;
    gap: 5px;
    align-items: flex-start;
  }
  .opt-label {
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-secondary);
    padding-left: 3px;
  }
  .seg {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    background: var(--seg-bg);
    border: 1px solid var(--glass-border);
    border-radius: 9px;
    min-width: 0;
    flex-wrap: nowrap;
    transition:
      background 0.2s,
      border-color 0.2s;
  }
  .seg-btn {
    padding: 4px 11px;
    border-radius: 7px;
    font-size: 11px;
    font-weight: 600;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    transition:
      background 0.15s,
      color 0.15s,
      box-shadow 0.15s;
    font-family: var(--font-sf);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .seg-btn:hover {
    background: var(--seg-hover);
    color: var(--text-primary);
  }
  .seg-btn.on {
    background: var(--seg-active-bg);
    color: var(--text-primary);
    box-shadow: var(--seg-active-shadow);
  }
  .seg-btn.on-green {
    background: rgba(48, 209, 88, 0.2);
    color: var(--green);
    box-shadow: var(--seg-active-shadow);
  }
  .seg--disabled {
    opacity: 0.45;
  }
  .seg-btn:disabled {
    cursor: not-allowed;
    color: var(--text-secondary);
    background: transparent;
    box-shadow: none;
  }
</style>
