<script>
  import "../app.css";
  let { children } = $props();

  /** @param {MouseEvent} event */
  function handleContextMenu(event) {
    const target = event.target;
    if (target instanceof Element && target.closest("input, textarea, [contenteditable='true']")) {
      return;
    }
    event.preventDefault();
  }
</script>

<svelte:window oncontextmenu={handleContextMenu} />

{@render children()}
