<script lang="ts">
  import ModalShell from "./ModalShell.svelte";
  import { basename } from "$lib/format";
  let {
    pendingPath,
    onCancel,
    onPick,
  }: { pendingPath: string; onCancel: () => void; onPick: (slot: "source" | "dest") => void } =
    $props();
</script>

<ModalShell ariaLabel="Replace which slot?" variant="center" zIndex={200} onDismiss={onCancel}>
  <div class="modal">
    <p class="title">Replace which slot?</p>
    <p class="sub" title={pendingPath}>
      <strong>{basename(pendingPath)}</strong>
      <span class="full-path">{pendingPath}</span>
    </p>
    <div class="actions">
      <button onclick={() => onPick("source")} class="btn btn--source">← Source</button>
      <button onclick={() => onPick("dest")} class="btn btn--dest">Destination →</button>
    </div>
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
    padding: 22px;
    max-width: 340px;
    width: 100%;
  }
  .title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0 0 6px;
  }
  .sub {
    font-size: 11px;
    color: var(--text-secondary);
    margin: 0 0 16px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .full-path {
    font-family: monospace;
    font-size: 10px;
    overflow-wrap: anywhere;
    opacity: 0.85;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .btn {
    flex: 1;
    padding: 10px;
    border-radius: 10px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition:
      opacity 0.15s,
      background 0.15s;
  }
  .btn--source {
    border: 1px solid rgba(10, 132, 255, 0.3);
    background: rgba(10, 132, 255, 0.12);
    color: var(--accent);
  }
  .btn--source:hover {
    background: rgba(10, 132, 255, 0.2);
  }
  .btn--dest {
    border: 1px solid rgba(48, 209, 88, 0.3);
    background: rgba(48, 209, 88, 0.12);
    color: var(--green);
  }
  .btn--dest:hover {
    background: rgba(48, 209, 88, 0.2);
  }
</style>
