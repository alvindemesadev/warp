<script lang="ts">
  import { onMount } from "svelte";
  import type { Snippet } from "svelte";

  let {
    ariaLabel,
    variant = "center",
    zIndex = 200,
    dismissible = true,
    onDismiss,
    children,
  }: {
    ariaLabel: string;
    variant?: "center" | "popover";
    zIndex?: number;
    dismissible?: boolean;
    onDismiss: () => void;
    children: Snippet;
  } = $props();

  let dialogEl = $state<HTMLDivElement | null>(null);

  const FOCUSABLE =
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

  function getFocusable(): HTMLElement[] {
    if (!dialogEl) return [];
    return Array.from(dialogEl.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
      (el) => !el.classList.contains("modal-shell-backdrop"),
    );
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      if (!dismissible) return;
      e.preventDefault();
      e.stopPropagation();
      onDismiss();
      return;
    }
    if (e.key === "Tab") {
      const items = getFocusable();
      if (items.length === 0) {
        e.preventDefault();
        dialogEl?.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement as HTMLElement | null;
      if (e.shiftKey) {
        if (!active || active === first || !dialogEl?.contains(active)) {
          e.preventDefault();
          last?.focus();
        }
      } else if (!active || active === last || !dialogEl?.contains(active)) {
        e.preventDefault();
        first?.focus();
      }
    }
  }

  onMount(() => {
    const prev = document.activeElement as HTMLElement | null;
    const focusables = getFocusable();
    if (focusables.length > 0) focusables[0]?.focus();
    else dialogEl?.focus();

    return () => {
      if (prev && typeof prev.focus === "function" && document.contains(prev)) {
        prev.focus();
      }
    };
  });
</script>

<div
  bind:this={dialogEl}
  class="modal-shell"
  class:modal-shell--center={variant === "center"}
  class:modal-shell--popover={variant === "popover"}
  class:modal-shell--top={zIndex >= 200}
  role="dialog"
  aria-modal="true"
  aria-label={ariaLabel}
  tabindex="-1"
  onkeydown={handleKeydown}
>
  <button
    type="button"
    class="modal-shell-backdrop"
    aria-label="Dismiss"
    onclick={() => {
      if (dismissible) onDismiss();
    }}
  ></button>
  {@render children()}
</div>

<style>
  .modal-shell {
    position: fixed;
    inset: 0;
    z-index: 100;
  }
  .modal-shell--top {
    z-index: 200;
  }
  .modal-shell--center {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    overflow-y: auto;
  }
  .modal-shell--popover {
    display: block;
  }
  .modal-shell-backdrop {
    position: fixed;
    inset: 0;
    border: none;
    padding: 0;
    margin: 0;
    background: rgba(0, 0, 0, 0.45);
    backdrop-filter: blur(5px);
    cursor: default;
  }
  .modal-shell:focus {
    outline: none;
  }
</style>
