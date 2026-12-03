# Warp Optimization, Modularization & Memory Efficiency Plan

Comprehensive engineering plan covering code optimization, modularization, rate limits, queues, speed, best practices, and RAM/memory efficiency across the Rust backend (`src-tauri/src/`) and Svelte/TypeScript frontend (`src/`).

> **Baseline:** `v2.0.0` — all existing lint, typecheck, Vitest (69 tests), Clippy, and Cargo (59 unit tests) checks pass.

---

## Priority Overview

| Phase       | Focus                                        | Impact                                               | Risk   |
| ----------- | -------------------------------------------- | ---------------------------------------------------- | ------ |
| **Phase 1** | RAM / Memory Efficiency & UI Safety          | Prevents OOM / WebView freezes on large trees        | Low    |
| **Phase 2** | Speed, Startup Deduplication & Work-Stealing | Cuts startup latency & eliminates straggler workers  | Medium |
| **Phase 3** | Rate Limits, IPC Throttling & Scan Races     | Eliminates IPC floods & stale scan overwrites        | Low    |
| **Phase 4** | Modularization & Deduplication               | Removes duplicate state machines & 12-arg signatures | Medium |
| **Phase 5** | Queue Resilience & Disk Quota Safety         | Protects `%TEMP%` & improves multi-job UX            | Low    |

---

## Phase 1: RAM / Memory Efficiency & UI Safety

### 1.1 Cap `errorLogs` and `transferredFiles` in `TransferStore`

- **Where:** `src/lib/stores/transfer.svelte.ts:217-233`, `src/lib/components/ProgressCard.svelte:128`
- **Problem:**
  - `errorLogs` has no cap and uses `[...this.errorLogs, payload]` (`O(N^2)` array copies), which can freeze the WebView on thousands of permission errors.
  - `transferredFiles` allocates a new 200-element array on every progress event even though `ProgressCard.svelte` only renders `.slice(0, 5)`.
- **Plan:**
  - [ ] Cap `errorLogs` at `500` entries and track `droppedErrorCount` (or append a truncation notice) instead of unbounded growth.
  - [ ] Cap `transferredFiles` at `20` entries and skip reallocation when `basename(payload.currentFile)` equals `transferredFiles[0]`.
  - [ ] Add unit tests in `src/lib/stores/transfer.test.ts` verifying the `errorLogs` cap and deduplicated `transferredFiles` updates.

### 1.2 Eliminate Full Vector Clone in `engine_native`

- **Where:** `src-tauri/src/engine_native.rs:219-252`, `src-tauri/src/engine_native.rs:397-398`
- **Problem:** `precreate_directories` materializes `Vec<(PathBuf, PathBuf)>` for the entire tree, and `.chunks(...).map(|c| c.to_vec()).collect()` clones the entire vector a second time.
- **Plan:**
  - [ ] Wrap `file_pairs` in `Arc<Vec<(PathBuf, PathBuf)>>` and dispatch via an `AtomicUsize` cursor (zero cloning).
  - [ ] Apply the same pattern to `run_native_transfer` (`engine_native.rs:293-294`).

### 1.3 Stream `robocopy /L` Output in `scan` and `compare`

- **Where:** `src-tauri/src/engine_seq.rs:26-114`
- **Problem:** `scan()` and `compare()` call `.output()` and `String::from_utf8_lossy(&out.stdout)`, buffering the entire `robocopy /L` listing in RAM before parsing.
- **Plan:**
  - [ ] Replace `.output()` with `.spawn()` + `BufReader::new(stdout).lines()` so memory stays `O(1)` regardless of file count.
  - [ ] Wait on the child process and preserve existing exit/error fallback behavior.

### 1.4 Convert `cleanup_extra_empty_dirs` to `O(depth)` Post-Order DFS

- **Where:** `src-tauri/src/coordinator.rs:580-654`
- **Problem:** Collects every subdirectory `PathBuf` in `effective_dest` into a `Vec` and sorts by path length.
- **Plan:**
  - [ ] Walk `effective_dest` recursively (post-order DFS, skipping symlinks and filtered names) and remove empty extra directories on unwind, matching `fs_walk::remove_empty_dirs` with `O(depth)` memory.

---

## Phase 2: Speed, Startup Deduplication & Work-Stealing

### 2.1 Dynamic Work-Stealing in `engine_native`

- **Where:** `src-tauri/src/engine_native.rs:396-398`, `src-tauri/src/engine_native.rs:457-516`
- **Problem:** Static `chunks(len / num_threads)` splits by file count, so one worker can get all multi-GB files while others finish early.
- **Plan:**
  - [ ] Record file sizes during directory discovery (using `FindFirstFileExW` on Windows or `entry.metadata()`), sort descending by size (largest-first), and dispatch via a shared `AtomicUsize` cursor so workers steal the next file dynamically.

### 2.2 Eliminate Duplicate Startup Directory Walks

- **Where:** `src-tauri/src/coordinator.rs:87-88`, `src-tauri/src/engine_native.rs:386`, `src-tauri/src/shards.rs:240-269`
- **Problem:**
  - `run_transfer` walks `source` via `dir_stats`, then `top_level_dir_count`, and then `engine_native` walks `source` again via `std::fs::read_dir`.
  - `shards::should_split` and `split_dir` call `list_children(child_path)` twice when splitting a dominant child.
- **Plan:**
  - [ ] Have `shards::split_dir` return or reuse the `ChildrenList` from `should_split` instead of listing twice.
  - [ ] Use Win32 `FindFirstFileExW` (or share `fs_walk` traversal) inside `engine_native::precreate_directories` for faster metadata + directory enumeration.

### 2.3 Cache `health_mbps` Probe per Drive

- **Where:** `src-tauri/src/preflight.rs:125-143`, `src-tauri/src/coordinator.rs:110`, `src/lib/stores/transfer.svelte.ts:168`
- **Problem:** Every destination selection and every transfer start writes a 64 KB file + `f.sync_all()`, stalling slow HDDs/SMR drives and network shares.
- **Plan:**
  - [ ] Skip `health_mbps` for UNC network paths (`\\...`) where `is_network` already caps workers.
  - [ ] Cache `health_mbps` per drive root with a 60-second TTL (`OnceLock<Mutex<HashMap<String, (Instant, Option<f64>)>>>`).

### 2.4 Pre-Lowercase Filter Patterns & Remove Redundant `parse_line`

- **Where:** `src-tauri/src/coordinator.rs:476-505`, `src-tauri/src/pool.rs:433-442`
- **Plan:**
  - [ ] Pre-lowercase filter patterns once in `parse_filter` (or before the loop in `collect_extra_files` / `cleanup_extra_empty_dirs`) instead of per-entry in `matches_filter`.
  - [ ] In `pool::consume_stream` (`pool.rs:433-442`), bind the matched `RoboLine::Percent` / `RoboLine::Speed` variant directly instead of calling `parse_line(&line)` a second time.

### 2.5 Parallelize SHA-256 Verification (`verifyMode: "hash"`)

- **Where:** `src-tauri/src/verify.rs:72-119`
- **Plan:**
  - [ ] Collect `(src_file, dst_file)` pairs and hash them across a bounded worker pool (e.g., `2..=4` threads on local drives) using `std::thread::scope`.

---

## Phase 3: Rate Limits, IPC Throttling & Scan Races

### 3.1 Use `EmitThrottle` in `engine_native`

- **Where:** `src-tauri/src/engine_native.rs:410-453`, `src-tauri/src/progress.rs:116-145`
- **Problem:** `engine_native` sleeps `60ms` and emits `"warp-progress"` unconditionally even when `bytes_done` and `files_done` are unchanged (e.g. while paused or stalled on a large file).
- **Plan:**
  - [ ] Track `last_emitted_bytes` / `last_emitted_files` and gate emissions through `progress::EmitThrottle` so idle/paused ticks emit zero IPC events.
  - [ ] Wire `CopyFileExW` cancellation via `CopyProgressRoutine` checking `control.is_cancelled()` so large in-flight native copies abort immediately on Cancel.

### 3.2 Guard `setSource` / `setDest` Against Stale Scans

- **Where:** `src/lib/stores/transfer.svelte.ts:128-174`
- **Problem:** Rapidly dropping or loading two folders starts overlapping `getPathInfo` / `checkHealth` calls; an older slow scan can overwrite newer `sourceInfo` / `destInfo` / `slowDrive`.
- **Plan:**
  - [ ] Add `_srcScanId` and `_dstScanId` counters (matching `_runId` on line 71) and discard results if the scan ID is no longer current.

### 3.3 Buffered `logging.rs` Writer

- **Where:** `src-tauri/src/logging.rs:12-42`
- **Problem:** Calls `std::fs::metadata` + `OpenOptions::open` + `writeln!` synchronously on every `log_json` / `log_event`.
- **Plan:**
  - [ ] Keep a `Mutex<Option<LogWriter>>` holding a `BufWriter<File>` and an approximate byte counter, checking rotation only when the counter crosses 5 MB (flushing on error/end-of-job).

---

## Phase 4: Modularization & Deduplication

### 4.1 Unify `engine_seq` onto `pool::Tracker`

- **Where:** `src-tauri/src/engine_seq.rs:280-478`, `src-tauri/src/pool.rs:31-225`
- **Plan:**
  - [ ] Replace `engine_seq`'s inline `pending_large`, `indeterminate_tick`, `SpeedEwma`, and `EmitThrottle` loop with `pool::Tracker::new(..., defer_large: true)`.
  - [ ] Keep `engine_seq`'s `"Deleting <name>"` formatting for `RoboLine::Extra` and verify all existing `real_robocopy` and `pool::tests` cases pass.

### 4.2 Introduce `TransferRequest` Struct & Remove `#![allow(...)]` Suppressions

- **Where:** `src-tauri/src/lib.rs:1,175`, `src-tauri/src/coordinator.rs:49,657`, `src-tauri/src/engine_seq.rs:119`, `src-tauri/src/engine_native.rs:352`
- **Plan:**
  - [ ] Group transfer parameters (`source`, `destination`, `effective_dest`, `mode`, `conflict`, `folder_mode`, `throttle`, `verify`, `verify_mode`, `workers`, `filter`) into a `TransferRequest` struct.
  - [ ] Remove `#![allow(clippy::too_many_arguments)]` from `lib.rs` and `coordinator.rs`.

### 4.3 Consolidate Duplicate Helpers

- **Where:**
  - `src-tauri/src/coordinator.rs:425-465` → reuse `run_shard` or a shared `spawn_and_consume_robocopy` helper.
  - `src-tauri/src/coordinator.rs:986-1019` & `1103-1133` → extract `build_cancelled_summary`.
  - `src-tauri/src/pool.rs:314-328` → call `crate::parse_filter` instead of duplicating filter splitting.
  - `src-tauri/src/parser.rs:13` & `src-tauri/src/robocopy.rs:13` → share a single `pub(crate) fn basename`.
  - `src/lib/transfer.ts` → add `emptyErrorSummary(message: string)` shared by `transfer.svelte.ts`, `queue.svelte.ts`, and `+page.svelte`.
  - Split sync extra-file cleanup (`collect_extra_files`, `cleanup_extra_empty_dirs`, `matches_filter`) out of `coordinator.rs` into `src-tauri/src/sync.rs`.

---

## Phase 5: Queue Resilience & Disk Quota Safety

### 5.1 Enforce Real Disk Quota on Sync Backups in `trash.rs`

- **Where:** `src-tauri/src/trash.rs:117-143`
- **Problem:** The 50 MB cap only sums `.json` metadata files and ignores the size of `warp-trash-*-files` backup directories.
- **Plan:**
  - [ ] Include each backup directory's total byte size when enforcing the 50 MB `%TEMP%\.warp-trash` cap, and surface a warning if a single Sync backup exceeds a safe threshold.

### 5.2 Queue UX & Error Aggregation Improvements

- **Where:** `src/lib/stores/queue.svelte.ts`, `src/routes/+page.svelte:192-200`, `src/lib/components/QueuePanel.svelte`
- **Plan:**
  - [ ] Cap `QueueStore` at a reasonable max (e.g., 50 jobs) and add a `move(from, to)` reorder method.
  - [ ] Aggregate `errorLogs` across all jobs during `runQueue()` so errors from earlier jobs in a batch are not lost when the next job starts.
  - [ ] Log non-fatal `catch` failures (e.g. `cancelWarp`, `pauseWarp`, `notifyTransferDone`) to `console.warn` in dev instead of silent `catch {}`.

---

## Verification Checklist

After each phase, run the full CI gate:

```powershell
npm run fix
npm run ci
```

All of the following must pass with zero warnings:

- `eslint .` & `prettier --check .`
- `tsc --noEmit` & `svelte-check`
- `vitest run --coverage`
- `cargo fmt --check` & `cargo clippy -- -D warnings`
- `cargo test --lib`
- `node scripts/check-versions.js` & `node scripts/check-anchors.js`
