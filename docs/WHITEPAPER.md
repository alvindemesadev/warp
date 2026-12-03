# Warp — High-Speed File Transfer: Technical Whitepaper

**Version:** 2.0.0  
**Author:** Alvin  
**Date:** August 2026  
**Repo:** https://github.com/alvindemesadev/warp  
**License:** MIT

---

## Abstract

Warp is a minimal Windows desktop app that wraps the built-in `robocopy` engine in a modern Tauri + Rust + Svelte interface. It adds accurate byte-level progress, live speed/ETA, parallel sharded transfers, pause/resume, verification (structural or SHA-256), throttling, and safe path handling — plus an optional native Win32 copy engine for unfiltered local jobs. This paper explains _how_ Warp works, _why_ those design choices were made, and where the limits are.

> Tagline: _We split your folders into lanes, so it copies in parallel. One lane would crawl, eight just flies._

---

## 1. Introduction & Goals

Typical file copies on Windows (Explorer, `copy`/`xcopy`) lack:

- true total-bytes progress (they count files, not bytes)
- live throughput and ETA
- safe pause/resume and cancel without orphans
- multi-lane parallelism
- verification of what was actually copied

Warp's goals:

1. **Stay native and tiny.** <10 MB installer vs ~150 MB for Electron.
2. **Reuse a battle-tested engine** instead of rewriting copy loops — while allowing a native fast path when it is provably safe.
3. **Be honest** about progress, speed, and failures.
4. **Be safe** — never recurse into itself, never silently delete, never orphan `robocopy`.

Non-goals (v2.0): macOS/Linux support, admin-elevated copies, cloud-sync/scheduler features.

---

## 2. Why Robocopy (and when not to use it)

`robocopy` ships with every Windows since Vista. Properties Warp relies on:

| Capability          | Flag used     | Why it matters                 |
| ------------------- | ------------- | ------------------------------ |
| List-only dry run   | `/L`          | Scan pass without copying      |
| Byte-accurate sizes | `/BYTES`      | Progress from bytes, not files |
| Multi-threaded copy | `/MT:4..32`   | Throughput                     |
| Long paths          | `\\?\` prefix | Bypass `MAX_PATH` 260          |
| Junction exclusion  | `/XJ /XJD`    | Prevent symlink cycles         |
| Inter-packet gap    | `/IPG:n`      | Bandwidth throttling           |
| Restartable mode    | `/Z`          | USB / large-file resilience    |
| Mirror              | `/MIR`        | Sync extra-file deletion       |
| Skip existing       | `/XO /XN`     | Conflict = skip                |

`robocopy` has 20+ years of hardening for locked files, retries (`/R:3 /W:5`), and accurate exit codes (bitmask `0–16`).

**Where robocopy isn't enough:** for unfiltered, unthrottled, local jobs with >1 worker, Warp uses a native engine (`src-tauri/src/engine_native.rs:349`) based on `CopyFileExW` and — on ReFS — `FSCTL_DUPLICATE_EXTENTS_TO_FILE` block cloning (`src-tauri/src/engine_native.rs:75`). This avoids spawning multiple robocopy processes and gives finer progress granularity.

---

## 3. Why Tauri + Svelte + Rust?

| Layer    | Choice                                  | Rationale                                       |
| -------- | --------------------------------------- | ----------------------------------------------- |
| Shell    | Tauri 2 (`src-tauri/tauri.conf.json`)   | Native WebView2, <5 MB overhead, Rust IPC       |
| Frontend | SvelteKit 2 + Svelte 5 (`package.json`) | Compiler, no VDOM, <50 KB JS                    |
| Styling  | Custom CSS tokens (`src/app.css`)       | No framework, single theme source               |
| Backend  | Rust 2021 (`src-tauri/Cargo.toml`)      | Child processes, parsing, FS walks, Win32 APIs  |
| IPC      | `invoke` + `emit` events                | `warp-progress`, `warp-error`, `warp-verifying` |

**Why not Electron?** Electron bundles Chromium (~150 MB); Warp ships a ~5 MB NSIS installer.

The frontend is a single page (`src/routes/+page.svelte:1`) that composes rune-class stores (`src/lib/stores/transfer.svelte.ts:1`) and typed IPC wrappers (`src/lib/services/warp.ts:1`). SSR is disabled.

---

## 4. System Architecture

```
┌─────────────────────────────────────────────────────┐
│  Svelte UI (+page.svelte)                           │
│  stores: transfer / ui / updater                    │
│  services: warp / validation / keyboard / notify    │
│  invoke("warp_file_op") ──►  Rust (lib.rs:134)      │
│  listen("warp-progress" / "warp-error") ◄── emit    │
└──────────────────────┬──────────────────────────────┘
                       │ Tauri IPC (spawn_blocking)
┌──────────────────────▼──────────────────────────────┐
│  coordinator.rs:47 — run_transfer                   │
│  • preflight.rs — overlap / FAT32 / UNC / space      │
│  • fs_walk.rs:46 — quick byte/file stats             │
│  • shards.rs:79 — disjoint cost-balanced partition   │
│  • engine selection (coordinator.rs:26)              │
│      ├─ engine_native.rs:349 — CopyFileExW / ReFS    │
│      ├─ transfer_parallel (coordinator.rs:655)       │
│      └─ engine_seq.rs:67 — single robocopy           │
│  • shared: pool.rs (Tracker), progress.rs, parser.rs │
│  • control.rs:23 — child registry + pause/cancel     │
│  • platform.rs:43 — JobObject kill-on-close          │
│  • verify.rs:39 — structural / SHA-256               │
└──────────────┬──────────────────┬───────────────────┘
               │ spawn            │ spawn N
        robocopy.exe (1)    robocopy.exe (N shards)
               │                  │
               ▼                  ▼
        NTFS / USB / Network destination
```

**Key invariants:**

- All long-running work runs on `spawn_blocking` (`src-tauri/src/lib.rs:134`) — never blocks Tokio IPC.
- Children are tracked in `TransferControl.children: Mutex<HashMap<u64, Child>>` (`src-tauri/src/control.rs:23`) — cancel/close kills _all_.
- Frontend and backend share `WarpProgress`/`WarpSummary` (`src-tauri/src/types.rs:7`, `src-tauri/src/types.rs:28`) via serde `camelCase`, guarded by an inline snapshot test.

---

## 5. Transfer Pipeline

### 5.1 Preflights

Before any byte moves, `run_transfer` (`src-tauri/src/coordinator.rs:47`) runs, in order:

1. **Resolve effective destination** `resolve_effective_dest` (`src-tauri/src/preflight.rs:189`) — `into` appends the source basename unless the destination already ends with it (prevents `Photos/Photos`).
2. **Overlap guard** `check_overlap` (`src-tauri/src/preflight.rs:209`) — blocks the same folder, dest-inside-source, and source-inside-dest.
3. **Network preflight** `check_network_dest` (`src-tauri/src/preflight.rs:276`) — bounded `\\server\share` reachability check.
4. **FAT32 preflight** `check_fat32_source` (`src-tauri/src/preflight.rs:316`) — rejects a >4 GiB file when the destination is FAT32; `max_file_size` (`src-tauri/src/preflight.rs:158`) caps early.
5. **Quick walk** `dir_stats` (`src-tauri/src/fs_walk.rs:46`) — byte/file counts double as metadata-cache warmup for partitioning.
6. **Free space** `ensure_free_space` (`src-tauri/src/preflight.rs:331`) — needs `total_bytes + 100 MB`.
7. **Health probe** `health_mbps` (`src-tauri/src/preflight.rs:125`) — a 64 KB write on the destination; on slow SD/SMR (<10 MB/s) Auto mode caps at 2 lanes and emits `warp-health-warning`.

Long paths are converted to `\\?\C:\...` / `\\?\UNC\...` by `to_long_path` (`src-tauri/src/preflight.rs:6`). Zero-byte-only jobs set `indeterminate = total_bytes == 0` (`src-tauri/src/engine_seq.rs:88`) and the UI pulses instead of showing a percentage.

### 5.2 Engine selection

`should_attempt_parallel` (`src-tauri/src/coordinator.rs:26`) and `resolve_workers_for` (`src-tauri/src/pool.rs:346`) choose the engine:

- **Throttle > 0** → sequential: `/IPG` caps are per-process, so parallel processes would multiply the cap.
- **Requested 1 worker**, or <2 top-level dirs → sequential.
- **Native** (`src-tauri/src/engine_native.rs:349`) when workers > 1, no filter, non-sync, unthrottled, local paths. Supports ReFS block cloning (`src-tauri/src/engine_native.rs:75`) and `CopyFileExW` with `FILE_FLAG_NO_BUFFERING` for very large files (`src-tauri/src/engine_native.rs:150`).
- **Parallel robocopy** otherwise (`src-tauri/src/coordinator.rs:655`).
- Auto policy: USB → 2, network → 3, local → `available_parallelism()/2` clamped to 2–6.

### 5.3 Sequential engine

`warp_file_op_sync` (`src-tauri/src/engine_seq.rs:67`) builds:

```
args = [source, effective_dest, /E /NP /R:3 /W:5 /BYTES /NJH /NJS /256 /XJ /XJD /COPY:DAT]
     + mode:    /MOVE or /MIR or none
     + conflict skip: /XO /XN
     + filter:  /XF /XD patterns
     + throttle / USB / large-file MT/Z logic
```

Throttle math lives in `ipg_for_throttle` (`src-tauri/src/progress.rs:53`): `ipg = round(62.5 / MB/s)`. `robocopy_cmd` (`src-tauri/src/robocopy.rs:17`) sets `CREATE_NO_WINDOW` and pipes stdio.

### 5.4 Progress tracking

`overall_pct` (`src-tauri/src/progress.rs:19`) clamps `done/total` to 0..99. Robocopy stdout is streamed line-by-line and parsed by `parse_line` (`src-tauri/src/parser.rs:18`):

- `FileHeader` → one file; bytes credited immediately for small files.
- Files ≥10 MB are **deferred** (`src-tauri/src/engine_seq.rs:210`): bytes come from `Percent` lines for smooth large-file progress, then finalized on the next line.
- Speed uses `SpeedEwma` (`src-tauri/src/progress.rs:63`) over a 400 ms window (0.7 old / 0.3 new).
- Emits are throttled by `EmitThrottle` (`src-tauri/src/progress.rs:118`): at most every 150 ms unless the percentage changes.

### 5.5 Parallel engine and sharding

`partition_balanced_with_stats` (`src-tauri/src/shards.rs:79`) enforces **every file belongs to exactly one shard**. Cost = bytes + files × 64 KB. Loose files go into a `/LEV:1` shard; a dominant child (>40%, >64 MB or >500 files) is recursively split to depth 2 by `split_dir` (`src-tauri/src/shards.rs:215`). Coverage/disjointness is tested in `src-tauri/src/shards.rs:408`.

`transfer_parallel` (`src-tauri/src/coordinator.rs:655`) runs a bounded worker pool. Shared `Tracker` (`src-tauri/src/pool.rs:31`) aggregates display progress; each shard has a `LocalCounters`/`ShardOutcome` pair (`src-tauri/src/pool.rs:230`) and the final summary is the sum of outcomes, not the live tracker. Failed shards (exit bit 8) are retried sequentially up to twice; `recovered_from_retry` (`src-tauri/src/pool.rs:375`) reports bytes/files recovered. `revert_bytes` undoes a failed shard's display bytes before retry.

**Sync two-phase:** for `mode == "sync"`, `collect_extra_files` (`src-tauri/src/coordinator.rs:516`) gathers destination-only files first. Phase 1 deletes them with the worker pool; only after that completes does Phase 2 copy the source with `/E` (no concurrent delete/copy within a shard). Any delete failure aborts the copy. Sync with <2 top-level directories falls back to the sequential `/MIR` engine.

### 5.6 Pause and cancel

`TransferControl` (`src-tauri/src/control.rs:23`) holds `cancelled`/`paused` atomics and a registry of child processes. `cancel_warp` (`src-tauri/src/lib.rs:98`) calls `kill_all`; `pause_warp` (`src-tauri/src/lib.rs:108`) sets a cooperative dispatch gate — in-flight folders finish, no threads are suspended. As a final safety net, `platform::assign_to_job` (`src-tauri/src/platform.rs:43`) puts children in a Windows JobObject with `KILL_ON_JOB_CLOSE`, and `RunEvent::Destroyed`/`Exit` handlers (`src-tauri/src/lib.rs:201`) kill remaining children.

---

## 6. Robocopy Parser — Locale Robustness

`parse_line` (`src-tauri/src/parser.rs:18`) is the most subtle code.

**Problem:** robocopy status words (`New File`, `Same`, `ERROR`) are localized, but columns are not.

**Solution:** key off tab-delimited column layout:

- File rows: 5+ columns; split the raw line (not trimmed) to preserve the leading empty column.
- `*EXTRA` rows are skipped; directory rows (3 columns) are skipped.
- Size is `cols[3].parse::<u64>()`; failures are skipped.
- Errors are detected by the locale-independent `dec (0xHEX)` token pair, with hint mapping in `robocopy_exit_message` (`src-tauri/src/robocopy.rs:26`).
- Percent lines end in `%`; speed lines contain `bytes/sec`.

Unrecognized status words are treated as regular copies — the safe direction, since progress never misses a file. Proptest and non-English fixture tests are in `src-tauri/src/parser.rs:100`.

---

## 7. Verify Pass

Verification is selected in the UI as Off / Quick (structural) / Hash (SHA-256). `verify_with_mode` (`src-tauri/src/verify.rs:39`) dispatches:

- **Structural** (`verify_transfer`, `src-tauri/src/verify.rs:12`) — `robocopy /L` re-compare: existence + size + timestamp. If the parser misses a localized `Same`, exit code ≠ 0 forces at least one mismatch so verification never false-passes.
- **Hash** (`verify_checksums_sha256`, `src-tauri/src/verify.rs:72`) — streams 1 MB chunks through `hash_file_sha256` (`src-tauri/src/verify.rs:51`) and compares digests for every matching source/destination pair.

The chosen mode is surfaced in the result UI and summary.

---

## 8. Frontend Details

- **Drag & drop** — source/destination hit testing with `devicePixelRatio` scaling and a third-folder conflict modal.
- **Browse** — `plugin-dialog` directory pickers in the transfer store.
- **Overlap warning** — mirrors the Rust guard, including the effective destination for `into` mode (`src/lib/services/validation.ts:1`).
- **Cross-drive move warning** — surfaced from `PathInfo.drive`.
- **Appearance** — AA/AAA-tuned light/dark tokens and 100/110/115% interface scale.
- **Recent transfers** — last five jobs persisted with zod validation.
- **Notifications** — OS notification on completion, preference-gated.
- **Updater** — minisign-verified in-app updates (`src/lib/stores/updater.svelte.ts:1`).
- **Keyboard** — Enter to start, Esc to cancel/reset, Ctrl/Cmd+O to browse, zoom shortcuts (`src/lib/services/keyboard.ts:1`).

A **multi-job queue** (`src/lib/stores/queue.svelte.ts`) holds saved transfer configurations in zod-validated storage. Jobs run sequentially through the same transfer store and finish with a combined summary; `ProgressCard` shows `Job N of M`. A **Compare** dry run (`engine_seq::compare`) shows what would be copied, skipped or deleted. **Portable mode** (`Warp.exe --portable`) disables self-update and keeps app-managed files in `%TEMP%`.

---

## 9. Safety & Reliability

| Guard                    | Where                                          | Effect                              |
| ------------------------ | ---------------------------------------------- | ----------------------------------- |
| Long paths               | `to_long_path` `src-tauri/src/preflight.rs:6`  | `\\?\C:\` or `\\?\UNC\` when needed |
| Symlink cycles           | `/XJ /XJD` + Win32 walker skips reparse points | Never follow junctions              |
| FAT32 4 GiB              | `is_fat32_volume` + `max_file_size`            | Block with pretty bytes             |
| Disk full                | `free_bytes_available` + `ensure_free_space`   | Block with `need +100 MB` headroom  |
| Network offline          | `check_network_dest`                           | Block with share path               |
| Concurrent mirror delete | Sync two-phase (`collect_extra_files`)         | Deletes finish before copies start  |
| Inaccurate throttle cap  | single-process gate                            | `/IPG` stays true                   |
| Orphan children          | `TransferControl` + JobObject + exit hooks     | No surviving `robocopy`             |

Logging (`src-tauri/src/logging.rs:12`) writes structured JSON events with SHA-256-hashed paths to `%TEMP%\warp.log`, rotating at 5 MB. Per-file errors stream to the UI via `warp-error` events.

---

## 10. Testing

- **Frontend:** Vitest (`npm test`) — 60 tests over formatting, storage versioning/corruption, validation, transfer helpers, store behavior, the three extracted services, and an IPC key snapshot. Coverage is ~90% lines; thresholds in `vitest.config.ts:1` are lines 70 / functions 60 / branches 70 / statements 70.
- **Rust:** `cargo test --lib` — 54 tests (52 passing, 2 ignored perf smokes): parser proptest and non-English fixtures, tracker invariants, shard disjointness, worker policy, native copy, long paths, real-robocopy integration (`src-tauri/src/lib.rs:520`), and minisign verification (`src-tauri/src/lib.rs:452`).
- **E2E:** 11 Playwright UI scenarios run with a mocked Tauri IPC shim (no `tauri-driver` needed), plus the a11y spec. Real filesystem behaviour is covered by the Rust `real_robocopy` tests.

Run: `npm test` then `cargo test --lib --manifest-path src-tauri/Cargo.toml`.

---

## 11. Known Limitations (v2.0)

- Windows only — `robocopy` and the native engine use Win32 APIs.
- No admin elevation → protected locations such as `Program Files` fail.
- OneDrive virtual files can copy as 0-byte placeholders; detection is a path heuristic.
- Throttle is approximate (`/IPG`), and forces the sequential engine.
- Pause is folder-granular: the active folder finishes before the gate applies.
- Hash verification is opt-in and slower; structural verification is the default.
- Non-English robocopy output: `Same`/`ERROR` classification is best-effort, but progress and verify stay correct via columns + exit code.

---

## 12. Updates & Distribution

- **Installers** — NSIS `.exe` and MSI, built by `npm run build:win` (`scripts/build.js` finds `vcvars64.bat` and the updater signing key).
- **Signing** — minisign keypair; the public key is in `src-tauri/tauri.conf.json`, checked against built artifacts by `src-tauri/src/lib.rs:452`.
- **Artifacts** — `scripts/updater-manifest.js` generates `latest.json`; `scripts/release.js` bumps versions across both repos, rebuilds, syncs `docs/` and the site's `public/`, then commits/tags/pushes.
- **In-app** — update check on launch and after a 4 s delay; WebView2 bootstrapper embedded for offline-first installs.

---

## 13. Future Work

- Content-defined chunking for single huge-file parallelism (today only directory fan-out).
- Per-shard `/Z` resume across app restarts.
- Raising coverage gates to the 95/90 roadmap targets.

---

## 14. Acknowledgements

Tauri, Svelte, Robocopy, `windows` crate (`0.58`), `minisign-verify`.

## References

- `docs/ARCHITECTURE.md` — component and file map
- `src-tauri/src/coordinator.rs` — engine selection and orchestration
- `src-tauri/src/pool.rs` — Tracker, worker policy, consume_stream
- `src-tauri/src/shards.rs` — partitioner
- `src/routes/+page.svelte` — UI composition
- `src-tauri/tauri.conf.json` — window, bundle, updater
- `README.md` — user-facing feature table
- `scripts/build.js`, `scripts/release.js`, `scripts/updater-manifest.js`

---

_Warp wraps what Windows already does best, and gets out of the way. — If you found this useful, star the repo and share a transfer screenshot._
