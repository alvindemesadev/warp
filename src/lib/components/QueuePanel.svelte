<script lang="ts">
  import { basename } from "$lib/format";
  import type { QueueJob } from "$lib/types";
  import type { QueueStore } from "$lib/stores/queue.svelte";

  let {
    queue,
    onLoad,
    onRun,
    onClose,
  }: {
    queue: QueueStore;
    onLoad: (job: QueueJob) => void;
    onRun: () => void;
    onClose: () => void;
  } = $props();
</script>

<div class="overlay" role="dialog" aria-modal="true" aria-label="Transfer queue" tabindex="-1">
  <button type="button" aria-label="Dismiss" onclick={onClose} class="backdrop"></button>
  <div class="panel">
    <div class="head">
      <p class="head-title">Queue ({queue.jobs.length})</p>
      <button onclick={onClose} class="close" aria-label="Close queue">✕</button>
    </div>
    {#if queue.jobs.length === 0}
      <div class="empty">
        <p class="empty-title">Queue is empty</p>
        <p class="empty-sub">Add a transfer below, then run the queue</p>
      </div>
    {:else}
      {#each queue.jobs as job, i (job.id)}
        <div class="row">
          <button class="row-main" onclick={() => onLoad(job)} title="Load this job into the form">
            <span class="row-name">{i + 1}. {basename(job.source)} → {basename(job.dest)}</span>
            <span class="row-meta"
              >{job.mode}{job.throttle ? ` · ${job.throttle} MB/s` : ""}{job.filter
                ? " · filtered"
                : ""}</span
            >
          </button>
          <button
            class="row-remove"
            onclick={() => queue.remove(job.id)}
            disabled={queue.isRunning}
            aria-label={`Remove job ${i + 1}`}>✕</button
          >
        </div>
      {/each}
    {/if}
    <div class="actions">
      <button class="run" onclick={onRun} disabled={queue.isRunning || queue.jobs.length === 0}>
        {queue.isRunning ? `Running ${queue.index}/${queue.total}…` : "Run queue"}
      </button>
      <button
        class="clear"
        onclick={() => queue.clear()}
        disabled={queue.isRunning || queue.jobs.length === 0}>Clear</button
      >
    </div>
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
  .panel {
    position: fixed;
    top: 50px;
    right: 14px;
    width: 320px;
    max-height: 70vh;
    overflow-y: auto;
    background: var(--modal-bg);
    border: 1px solid var(--modal-border);
    box-shadow: var(--modal-shadow);
    border-radius: 14px;
  }
  .head {
    padding: 12px 14px;
    border-bottom: 1px solid var(--glass-border);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .head-title {
    font-size: 11px;
    font-weight: 700;
    color: var(--text-secondary);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    margin: 0;
  }
  .close,
  .row-remove,
  .clear {
    font-size: 11px;
    color: var(--text-secondary);
    background: none;
    border: none;
    cursor: pointer;
    font-family: var(--font-sf);
  }
  .row {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--glass-border);
  }
  .row-main {
    flex: 1;
    min-width: 0;
    padding: 10px 6px 10px 14px;
    text-align: left;
    background: transparent;
    border: none;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .row-main:hover {
    background: var(--glass-hover);
  }
  .row-name {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row-meta {
    font-size: 10px;
    color: var(--text-secondary);
    text-transform: capitalize;
  }
  .row-remove {
    padding: 0 12px;
    color: var(--red);
  }
  .empty {
    padding: 24px 14px;
    text-align: center;
  }
  .empty-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0 0 4px;
  }
  .empty-sub {
    font-size: 10px;
    color: var(--text-secondary);
    margin: 0;
  }
  .actions {
    display: flex;
    gap: 8px;
    padding: 10px 14px;
    border-top: 1px solid var(--glass-border);
  }
  .run {
    flex: 1;
    padding: 9px;
    border-radius: 10px;
    border: none;
    background: var(--accent);
    color: white;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .run:disabled,
  .clear:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .clear {
    padding: 0 8px;
    color: var(--red);
  }
</style>
