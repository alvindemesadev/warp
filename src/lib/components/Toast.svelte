<script lang="ts">
  let { message = "" }: { message: string } = $props();
</script>

<div class="toast-region" role="status" aria-live="polite" aria-atomic="true">
  {#if message}
    <div class="toast">{message}</div>
  {/if}
</div>

<style>
  .toast-region {
    position: fixed;
    bottom: 18px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 300;
    pointer-events: none;
  }
  .toast {
    background: var(--modal-bg);
    border: 1px solid var(--modal-border);
    border-radius: 10px;
    padding: 8px 14px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    box-shadow: var(--modal-shadow);
    pointer-events: none;
    transition: background 0.2s;
    max-width: min(440px, calc(100vw - 32px));
    text-align: center;
  }
</style>
