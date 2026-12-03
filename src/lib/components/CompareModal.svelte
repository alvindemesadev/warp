<script lang="ts">
  import { fmtBytes, fmtFiles } from "$lib/format";
  import type { CompareSummary } from "$lib/types";

  let {
    result,
    busy = false,
    error = "",
    onClose,
  }: {
    result: CompareSummary | null;
    busy?: boolean;
    error?: string;
    onClose: () => void;
  } = $props();
</script>

<div class="overlay" role="dialog" aria-modal="true" aria-label="Compare before copy" tabindex="-1">
  <button type="button" aria-label="Dismiss" onclick={onClose} class="backdrop"></button>
  <div class="modal">
    <div class="head">
      <p class="title">Compare before copy</p>
      <button onclick={onClose} class="close" aria-label="Close compare">✕</button>
    </div>
    {#if busy}
      <p class="body">Scanning… this does not change any files.</p>
    {:else if error}
      <p class="body error">{error}</p>
    {:else if result}
      <p class="body">
        <strong>{fmtFiles(result.files)}</strong> · {fmtBytes(result.bytes)} would be copied
      </p>
      <p class="meta">{fmtFiles(result.skipped)} already match and will be skipped</p>
      {#if result.extra > 0}
        <p class="meta warn">{fmtFiles(result.extra)} would be deleted (Sync)</p>
      {/if}
    {:else}
      <p class="body">No scan result yet.</p>
    {/if}
    <button class="done" onclick={onClose}>Close</button>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 100;
  }
  .backdrop {
    position: fixed;
    inset: 0;
    border: none;
    padding: 0;
    margin: 0;
    background: rgba(0, 0, 0, 0.4);
    backdrop-filter: blur(4px);
    cursor: default;
  }
  .modal {
    position: relative;
    width: min(340px, calc(100% - 40px));
    margin: 22vh auto 0;
    padding: 16px;
    background: var(--modal-bg);
    border: 1px solid var(--modal-border);
    box-shadow: var(--modal-shadow);
    border-radius: 16px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }
  .title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    margin: 0;
  }
  .close {
    border: none;
    background: none;
    color: var(--text-secondary);
    cursor: pointer;
    font-size: 13px;
  }
  .body {
    font-size: 12px;
    color: var(--text-primary);
    margin: 0 0 8px;
  }
  .meta {
    font-size: 11px;
    color: var(--text-secondary);
    margin: 0 0 6px;
  }
  .error {
    color: var(--red);
  }
  .warn {
    color: var(--orange);
  }
  .done {
    margin-top: 12px;
    width: 100%;
    padding: 10px;
    border: none;
    border-radius: 10px;
    background: var(--accent);
    color: white;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
</style>
