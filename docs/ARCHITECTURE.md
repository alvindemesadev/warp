# Warp Architecture — 2.0.2

> One-page view of `docs/WHITEPAPER.md` — mermaid + file map.

```mermaid
flowchart TD
  UI[+page.svelte<br/>composition only] --> T[stores/transfer.svelte.ts<br/>job state]
  UI --> U[stores/ui.svelte.ts<br/>theme/scale/modals]
  UI --> UP[stores/updater.svelte.ts]
  UI --> V[services/validation.ts<br/>overlap/preflight]
  UI --> W[services/window.ts<br/>sizing]
  UI --> K[services/keyboard.ts<br/>shortcuts]
  T --> S[services/warp.ts<br/>invoke/listen]
  T --> N[services/notify.ts<br/>notifications]
  S --> R[src-tauri/src/lib.rs<br/>thin commands + run]
  R --> CO[src-tauri/src/coordinator.rs<br/>run_transfer + parallel pool]
  R --> CT[src-tauri/src/control.rs<br/>TransferControl cooperative pause]
  R --> TY[src-tauri/src/types.rs<br/>WarpProgress/Summary]
  R --> LG[src-tauri/src/logging.rs<br/>warp.log]
  R --> RB[src-tauri/src/robocopy.rs<br/>cmd + exit codes]
  R --> FW[src-tauri/src/fs_walk.rs<br/>walk/dir_stats]
  R --> PF[src-tauri/src/platform.rs<br/>JobObject + Win32 seam]
  CO --> EN[src-tauri/src/engine_native.rs<br/>Win32 + ReFS clone]
  CO --> ES[src-tauri/src/engine_seq.rs<br/>robocopy pipeline]
  CO --> Pa[parser.rs<br/>RoboLine]
  CO --> Pr[progress.rs<br/>SpeedEwma + EmitThrottle]
  CO --> Sh[shards.rs<br/>partition]
  CO --> Po[pool.rs<br/>Tracker + resolve_workers_for]
  CO --> VE[verify.rs<br/>structural + hash]
  Po --> Sh
```

## File map

| Path                                | Role                                                                                                                             |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `src/routes/+page.svelte`           | Composition only; window/keyboard delegated to services                                                                          |
| `src/lib/stores/transfer.svelte.ts` | `TransferStore` job state; IPC via `services/warp`, notify via `services/notify`                                                 |
| `src/lib/stores/ui.svelte.ts`       | Theme/scale/modals; scaling via `--scale` + rem, no `zoom`                                                                       |
| `src/lib/services/window.ts`        | `setNormalWindow`                                                                                                                |
| `src/lib/services/keyboard.ts`      | `createKeyHandler` shortcuts                                                                                                     |
| `src/lib/services/notify.ts`        | `notifyTransferDone` Tauri notifications                                                                                         |
| `src/lib/services/validation.ts`    | `getOverlappingPath` etc., pure                                                                                                  |
| `src/lib/services/warp.ts`          | `warpFileOp` (incl. `verifyMode`) / `listenWarp*`                                                                                |
| `src-tauri/src/lib.rs`              | Thin orchestrator (~230 lines) + unit/integration tests: commands, `get_path_info`, `run()`                                      |
| `src-tauri/src/coordinator.rs`      | `run_transfer`, `transfer_parallel`, `run_shard`, two-phase sync; routes local non-USB/non-filtered copy/move to `engine_native` |
| `src-tauri/src/control.rs`          | `TransferControl` cooperative dispatch-gate pause (no SuspendThread)                                                             |
| `src-tauri/src/types.rs`            | `WarpProgress`/`WarpSummary` (+ `verifyMode`) / `PathMeta`                                                                       |
| `src-tauri/src/logging.rs`          | `hash_path`/`log_json` 5 MB rotate                                                                                               |
| `src-tauri/src/robocopy.rs`         | `robocopy_cmd`, `robocopy_exit_message`, `basename`                                                                              |
| `src-tauri/src/fs_walk.rs`          | `walk_dir` (Win32 fast path + read_dir fallback), `dir_stats`, `remove_empty_dirs`                                               |
| `src-tauri/src/platform.rs`         | JobObject kill-on-close + Win32 seam (non-Windows stubs)                                                                         |
| `src-tauri/src/parser.rs`           | `parse_line` tab-column locale robust (single source)                                                                            |
| `src-tauri/src/progress.rs`         | `overall_pct`/`fmt_speed` + `SpeedEwma`/`EmitThrottle` single source                                                             |
| `src-tauri/src/pool.rs`             | `Tracker` (uses `SpeedEwma`), `resolve_workers_for`, `consume_stream`                                                            |
| `src-tauri/src/engine_seq.rs`       | Sequential robocopy pipeline (uses shared progress)                                                                              |
| `src-tauri/src/engine_native.rs`    | Native Win32 + ReFS block-clone                                                                                                  |
| `src-tauri/src/verify.rs`           | `verify_transfer` structural + `verify_with_mode` hash (SHA-256)                                                                 |
| `src-tauri/src/shards.rs`           | `partition` disjoint shards                                                                                                      |

## Invariants

- `TransferControl` `kill_all` + JobObject `KILL_ON_JOB_CLOSE` — no orphan; pause is cooperative gate only
- `shards::partition` disjoint + `progress::SpeedEwma` shared by seq/parallel
- `check_overlap` canonicalizes to defeat `..\` and junctions
- `warp.log` JSON hashed paths, 5 MB rotate (`logging.rs`)
- Verify is Off / On in the UI; On requests SHA-256 content verification.

```

```
