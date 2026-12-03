# Warp — Next Features (v2.1+)

> Windows-only, no bloat. Each feature is a shippable slice that keeps the 5 MB promise.
> Items marked **Shipped** are in v2.0; only the open items below are future work.

---

## 1. Safety net

**Effort:** 3 days · **Impact:** high

### Undo for Move — Shipped (v2.0)

- [x] 7-day JSON trash log in `%TEMP%\.warp-trash\` with pruning and 1000-entry / 50 MB caps (`src-tauri/src/trash.rs`).
- [x] `ResultCards` shows an **Undo move** button on successful Move jobs; calls the `undo_last` command.

### Undo for Sync — Shipped (v2.0)

- [x] Both engines back up destination-only files before deletion and `undo_last` restores them. A backup failure aborts the job before any file is deleted.

### Disk health preflight — Shipped (v2.0)

- [x] 64 KB health probe (`src-tauri/src/preflight.rs::health_mbps`); <10 MB/s on Auto caps workers at 2 and emits `warp-health-warning`.

---

## 2. Power-user polish (no bloat)

**Effort:** 1 day each · **Impact:** medium

### Filter — Shipped (v2.0)

- [x] `OptionsPanel` skip-junk input (`*.tmp; node_modules; …`) → `/XF /XD` via `parse_filter` and `shard_args_with_filter`.

### Compare before copy — Shipped (v2.0)

- [x] Compare button runs `compare_transfer` (`engine_seq::compare`, `/L /E /BYTES`) and shows files, bytes, skips and Sync deletes without changing anything.

---

## 3. Trust

**Effort:** 1–2 days · **Impact:** medium (for perfectionists)

### Hash verify toggle — Shipped (v2.0)

- [x] `Verify: Off / Quick (structural) / Hash (SHA-256)` in `OptionsPanel`.
- [x] `verify_with_mode` streams 1 MB chunks and compares digests; `ResultCards` reports the mode.

### Portable mode — Shipped (v2.0)

- [x] `Warp.exe --portable` (or `WARP_PORTABLE=1`) disables self-update, creates `%TEMP%\warp-portable` and shows a Portable badge. App-managed logs/trash remain in `%TEMP%`; WebView2's localStorage profile is browser-managed.

**Done when:** Compare shows correct counts without copying; portable exe runs from USB without install.

---

## 4. Multi-job queue — Shipped (v2.0)

- [x] `queue.svelte.ts` store with zod-validated `warp-queue` persistence, dedupe, and sequential execution.
- [x] `QueuePanel` UI: add / load / remove / clear / run, with `Job N of M` in `ProgressCard` and a combined summary.
- [x] Ten Playwright UI scenarios now run with a mocked Tauri IPC shim (`e2e/support/tauri-mock.ts`).

---

## What we won't add

Cloud sync, built-in scheduler service, or file preview — they bloat the 5 MB promise and duplicate Explorer.

## Suggested order

All v2.1 candidates from the previous plan have shipped. Next ideas: per-shard `/Z` resume and a scheduler.

---

_Source of truth: `docs/ARCHITECTURE.md`, `docs/WHITEPAPER.md`, `ROADMAP.md`. Update this file when a feature ships._
