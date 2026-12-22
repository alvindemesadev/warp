<div class="bg" aria-hidden="true">
  <div class="bg-glow"></div>
</div>

<style>
  .bg {
    position: fixed;
    inset: 0;
    z-index: -10;
    background: var(--surface-0);
    transition: background 0.25s ease;
    pointer-events: none;
  }
  .bg-glow {
    position: absolute;
    top: -80px;
    left: 50%;
    transform: translateX(-50%);
    width: 500px;
    height: 280px;
    background: var(--glow-bg);
    border-radius: 50%;
    pointer-events: none;
    transition: background 0.25s ease;
  }
</style>
