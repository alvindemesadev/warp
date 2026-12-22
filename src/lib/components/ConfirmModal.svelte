<script lang="ts">
  import ModalShell from "./ModalShell.svelte";

  let {
    title,
    body,
    confirmLabel = "Confirm",
    cancelLabel = "Keep running",
    danger = true,
    onCancel,
    onConfirm,
  }: {
    title: string;
    body: string;
    confirmLabel?: string;
    cancelLabel?: string;
    danger?: boolean;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();
</script>

<ModalShell ariaLabel={title} variant="center" zIndex={220} onDismiss={onCancel}>
  <div class="modal">
    <p class="title">{title}</p>
    <p class="body">{body}</p>
    <div class="actions">
      <button type="button" onclick={onCancel} class="btn btn--ghost">{cancelLabel}</button>
      <button
        type="button"
        onclick={onConfirm}
        class="btn"
        class:btn--danger={danger}
        class:btn--accent={!danger}
      >
        {confirmLabel}
      </button>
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
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0 0 8px;
  }
  .body {
    font-size: 12px;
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
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition:
      opacity 0.15s,
      background 0.15s;
  }
  .btn--ghost {
    border: 1px solid var(--glass-border);
    background: var(--surface-2);
    color: var(--text-primary);
  }
  .btn--ghost:hover {
    background: var(--glass-hover);
  }
  .btn--danger {
    border: none;
    background: var(--red);
    color: #fff;
  }
  .btn--danger:hover {
    opacity: 0.88;
  }
  .btn--accent {
    border: none;
    background: var(--accent);
    color: #fff;
  }
  .btn--accent:hover {
    background: var(--accent-hover);
  }
</style>
