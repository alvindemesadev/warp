#![allow(clippy::lines_filter_map_ok)]
// Coordinator — engine selection + parallel shard pool. Extracted from lib.rs Phase 1.
// Safety model preserved: disjoint shards, TransferControl registry, two-phase sync.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{Emitter, Window};

use crate::{engine_native, engine_seq, pool, preflight, shards, trash, verify};
use crate::{
    hash_path, log_event, log_json, parse_filter, remove_empty_dirs, robocopy_cmd,
    robocopy_exit_message, to_long_path, RoboLine, TransferControl, TransferRequest, WarpProgress,
    WarpSummary,
};
use tauri::Manager;

// — Engine selection ----------------------------------------------------------

/// Cheap pre-partition gate. Explicit worker requests (>1) bypass the job-size
/// heuristics but never the correctness gates.
/// Sync now uses two-phase parallel (delete *EXTRA in parallel -> then copy
/// in parallel, strictly sequential — 8 delete -> 8 copy). Only throttle
/// remains a hard single-process gate (IPG per-process).
pub(crate) fn should_attempt_parallel(
    requested: Option<u8>,
    throttle: u32,
    total_files: u64,
    total_bytes: u64,
    top_dirs: usize,
) -> bool {
    // Sync is safe in parallel: transfer_parallel deletes *EXTRA in a distinct
    // phase before any copy starts (see collect_extra_files / phase 1). Only
    // throttle (/IPG is per-process) and single-dir jobs stay sequential.
    if throttle > 0 || top_dirs < 2 {
        return false;
    }
    match requested {
        Some(1) => false,
        Some(w) if w > 1 => true,
        _ => total_files >= 400 || total_bytes >= 64 * 1024 * 1024,
    }
}

/// Orchestrator: shared preflights, then dispatch to the sequential engine or
/// the parallel shard pool. Runs on a blocking thread (see `warp_file_op`).
pub(crate) fn run_transfer(
    window: Window,
    app: tauri::AppHandle,
    req: TransferRequest,
) -> Result<WarpSummary, String> {
    let control = app.state::<TransferControl>();
    control.reset_job();

    log_json(
        "info",
        "start",
        serde_json::json!({
            "src_hash": hash_path(&req.source),
            "dst_hash": hash_path(&req.effective_dest),
            "mode": req.mode,
            "conflict": req.conflict,
            "throttle": req.throttle,
            "verify": req.verify,
            "workers": req.workers
        }),
    );

    preflight::check_overlap(&req.source, &req.effective_dest)?;
    preflight::check_network_dest(&req.effective_dest)?;
    preflight::check_fat32_source(&req.source, &req.effective_dest)?;

    let (quick_bytes, quick_files) = crate::fs_walk::dir_stats(&req.source);
    let top_dirs = shards::top_level_dir_count(&req.source);

    let is_network = req.source.starts_with(r"\\") || req.effective_dest.starts_with(r"\\");
    let is_usb =
        preflight::is_path_on_usb(&req.source) || preflight::is_path_on_usb(&req.effective_dest);

    let mut engine_workers =
        if should_attempt_parallel(req.workers, req.throttle, quick_files, quick_bytes, top_dirs) {
            pool::resolve_workers_for(
                req.workers.unwrap_or(0),
                &req.mode,
                req.throttle,
                usize::MAX, // shard count unknown pre-partition; hard gates re-checked inside
                quick_files,
                quick_bytes,
                is_usb,
                is_network,
            )
        } else {
            1
        };

    // Disk health: if dest is a slow SD/SMR (<10 MB/s) and Auto, cap at 2 lanes
    if let Some(mbps) = preflight::health_mbps(&req.effective_dest) {
        if mbps < 10.0 && req.workers.unwrap_or(0) == 0 && engine_workers > 2 {
            log_json(
                "info",
                "slow_drive",
                serde_json::json!({ "dst_hash": hash_path(&req.effective_dest), "mbps": mbps, "workers": 2 }),
            );
            let _ = window
                .emit("warp-health-warning", serde_json::json!({ "slow": true, "mbps": mbps }));
            engine_workers = 2;
        }
    }

    let summary = if engine_workers > 1
        && req.filter.is_none()
        && req.mode != "sync"
        && req.throttle == 0
        && !is_network
    {
        engine_native::warp_file_op_native(window, &control, &req, engine_workers, quick_bytes)?
    } else if engine_workers > 1 {
        transfer_parallel(window, &control, &req, engine_workers, quick_bytes, quick_files)?
    } else {
        engine_seq::warp_file_op_sync(window, &control, &req, quick_bytes, quick_files as u32)?
    };

    control.reset_job(); // leave flags clean for the next job
    Ok(summary)
}

// — Parallel engine -----------------------------------------------------------
//
// Coordinator + worker pool over disjoint directory shards (see shards.rs).
// Safety model:
//   - every shard owns a disjoint source subtree and therefore a disjoint
//     destination subtree — file conflicts between workers are impossible by
//     construction, no path-level locking needed
//   - every robocopy child registers in TransferControl, so cancel / pause /
//     window-close reach all workers exactly like the sequential engine
//   - sync (/MIR) and throttled transfers never enter this engine (hard gates
//     in `should_attempt_parallel` / `resolve_workers_for`)

/// Event sink so shard execution stays testable without a Tauri Window.
pub(crate) trait ShardSink: Send + Sync {
    fn progress(&self, p: &WarpProgress);
    fn error_line(&self, s: &str);
}

struct WindowSink {
    window: Window,
    shards_total: u32,
    /// Workers currently running a shard — decays as the queue drains.
    live_workers: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Shards fully completed.
    done_shards: std::sync::Arc<std::sync::atomic::AtomicU32>,
}
impl ShardSink for WindowSink {
    fn progress(&self, p: &WarpProgress) {
        use std::sync::atomic::Ordering;
        let mut p = p.clone();
        p.active_workers = self.live_workers.load(Ordering::SeqCst);
        p.shards_total = self.shards_total;
        p.shards_done = self.done_shards.load(Ordering::SeqCst);
        let _ = self.window.emit("warp-progress", p);
    }
    fn error_line(&self, s: &str) {
        let _ = self.window.emit("warp-error", s.to_string());
    }
}

/// Poison-safe lock helper shared by the coordinator's structures.
pub(crate) fn lock_ok<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Spawn one robocopy for `args`, register it under `id`, stream its output
/// into the optional shared tracker + local counters, wait for exit.
pub(crate) fn run_shard(
    control: &TransferControl,
    id: u64,
    args: &[String],
    tracker: Option<&Mutex<pool::Tracker>>,
    sink: std::sync::Arc<dyn ShardSink>,
) -> Result<pool::ShardOutcome, String> {
    let mut child =
        robocopy_cmd().args(args).spawn().map_err(|e| format!("Failed to start robocopy: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    control.register(id, child);

    // Stderr reader — surface lines like the sequential engine does.
    if let Some(stderr) = stderr {
        let snk = sink.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().flatten() {
                let t = line.trim().to_string();
                if !t.is_empty() {
                    snk.error_line(&t);
                    log_event(&format!("robocopy stderr: {}", t));
                }
            }
        });
    }

    let mut local = pool::LocalCounters::default();
    if let Some(out) = stdout {
        let snk_p = sink.clone();
        let snk_e = sink.clone();
        pool::consume_stream(
            BufReader::new(out),
            &|| control.is_cancelled(),
            tracker,
            &mut local,
            move |p| snk_p.progress(&p),
            move |e| snk_e.error_line(&e),
        );
    }

    let (exit_code, had_exit_code) = match control.take(id) {
        Some(ref mut c) => match c.wait() {
            Ok(status) => match status.code() {
                Some(v) => (v, true),
                None => (-1, false), // killed without exit code (cancel/close)
            },
            Err(_) => (-1, false),
        },
        // Removed from the registry by cancel/kill_all before we took it back.
        None => (-1, false),
    };

    Ok(pool::ShardOutcome::from_local(id, &local, exit_code, had_exit_code))
}

/// File-chunk shard via robocopy (Plan B) — keeps robocopy's /MT and buffering.
/// Uses `robocopy src dst file1 file2 ...` so we stay on the Windows engine for all
/// COPY/MOVE/SYNC. Falls back to direct copy only if arg list would overflow.
fn run_file_chunk_shard(
    control: &TransferControl,
    shard: &shards::Shard,
    tracker: Option<&Mutex<pool::Tracker>>,
    sink: std::sync::Arc<dyn ShardSink>,
    skip_conflict: bool,
    move_mode: bool,
) -> Result<pool::ShardOutcome, String> {
    let files = shard.chunk_files.as_ref().ok_or("not a file chunk")?;
    // Windows cmd limit 8191 — estimate 20 chars per file + overhead. If too many, fallback to direct.
    let est_len: usize =
        shard.src.len() + shard.dst.len() + files.iter().map(|f| f.len() + 1).sum::<usize>() + 200;
    if est_len > 7000 {
        // Fallback: direct copy chunk-by-chunk (rare, only for >~300 files per chunk)
        let mut local = pool::LocalCounters::default();
        let src_dir = std::path::Path::new(&shard.src);
        let dst_dir = std::path::Path::new(&shard.dst);
        let _ = std::fs::create_dir_all(to_long_path(&shard.dst));
        for name in files {
            while control.is_paused() && !control.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            if control.is_cancelled() {
                break;
            }
            let src_path = src_dir.join(name);
            let dst_path = dst_dir.join(name);
            let src_long = to_long_path(&src_path.to_string_lossy());
            let dst_long = to_long_path(&dst_path.to_string_lossy());
            if skip_conflict && std::fs::metadata(&dst_long).is_ok() {
                local.skipped += 1;
                local.seen += 1;
                if let Some(t) = tracker.as_ref() {
                    let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                    let line = RoboLine::FileHeader {
                        is_same: true,
                        is_error: false,
                        size: 0,
                        name: name.clone(),
                    };
                    if let Some(p) = g.ingest(&line, Instant::now()) {
                        drop(g);
                        sink.progress(&p);
                    }
                }
                continue;
            }
            let meta = match std::fs::metadata(&src_long) {
                Ok(m) => m,
                Err(e) => {
                    local.failed += 1;
                    local.seen += 1;
                    sink.error_line(&format!("{} — file not found: {}", name, e));
                    if let Some(t) = tracker.as_ref() {
                        let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                        let line = RoboLine::FileHeader {
                            is_same: false,
                            is_error: true,
                            size: 0,
                            name: name.clone(),
                        };
                        if let Some(p) = g.ingest(&line, Instant::now()) {
                            drop(g);
                            sink.progress(&p);
                        }
                    }
                    continue;
                }
            };
            let size = meta.len();
            match std::fs::copy(&src_long, &dst_long) {
                Ok(_) => {
                    if move_mode {
                        let _ = std::fs::remove_file(&src_long);
                    }
                    local.transferred += 1;
                    local.seen += 1;
                    local.counted_bytes += size;
                    if let Some(t) = tracker.as_ref() {
                        let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                        let line = RoboLine::FileHeader {
                            is_same: false,
                            is_error: false,
                            size,
                            name: name.clone(),
                        };
                        if let Some(p) = g.ingest(&line, Instant::now()) {
                            drop(g);
                            sink.progress(&p);
                        }
                    }
                }
                Err(e) => {
                    local.failed += 1;
                    local.seen += 1;
                    sink.error_line(&format!("{} — copy failed: {}", name, e));
                    if let Some(t) = tracker.as_ref() {
                        let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                        let line = RoboLine::FileHeader {
                            is_same: false,
                            is_error: true,
                            size: 0,
                            name: name.clone(),
                        };
                        if let Some(p) = g.ingest(&line, Instant::now()) {
                            drop(g);
                            sink.progress(&p);
                        }
                    }
                }
            }
        }
        let exit_code = if local.failed > 0 { 8 } else { 0 };
        return Ok(pool::ShardOutcome::from_local(shard.id, &local, exit_code, true));
    }
    // Fast path: robocopy with file list + /MT:8 (keeps Windows buffering, COPY:DAT, retries)
    let mut args = vec![shard.src.clone(), shard.dst.clone()];
    // Add file names (robocopy source destination [file ...])
    for f in files {
        if f.contains('\\') || f.contains('/') {
            continue;
        }
        args.push(f.clone());
    }
    if move_mode {
        args.push("/MOVE".to_string());
    }
    if skip_conflict {
        args.push("/XO".to_string());
        args.push("/XN".to_string());
    }
    args.extend([
        "/NP".to_string(),
        "/R:3".to_string(),
        "/W:5".to_string(),
        "/BYTES".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
        "/XJ".to_string(),
        "/XJD".to_string(),
        "/COPY:DAT".to_string(),
        "/MT:8".to_string(),
    ]);
    run_shard(control, shard.id, &args, tracker, sink)
}

// — Sync two-phase helpers (delete -> copy, same workers reused) -------------

pub(crate) struct ExtraFile {
    pub full_path: String,
    pub size: u64,
    pub name: String,
}

fn matches_filter(name: &str, lower_patterns: &[String]) -> bool {
    let lower = name.to_lowercase();
    for p in lower_patterns {
        if p.contains('*') {
            let stripped = p.replace('*', "");
            if stripped.is_empty() {
                return true;
            }
            if p.starts_with('*') && p.ends_with('*') {
                if lower.contains(&stripped) {
                    return true;
                }
            } else if p.starts_with('*') {
                if lower.ends_with(&stripped) {
                    return true;
                }
            } else if p.ends_with('*') {
                if lower.starts_with(&stripped) {
                    return true;
                }
            } else if lower.contains(&stripped) {
                return true;
            }
        } else if lower == *p {
            return true;
        }
    }
    false
}

pub(crate) fn clean_long_prefix(p: &str) -> String {
    let mut s = p.to_string();
    if s.starts_with(r"\\?\") {
        s = s[4..].to_string();
        if s.starts_with(r"UNC\") {
            s = format!(r"\\{}", &s[4..]);
        }
    }
    s
}

pub(crate) fn collect_extra_files(
    source: &str,
    effective_dest: &str,
    filter: Option<&str>,
) -> Vec<ExtraFile> {
    let patterns: Vec<String> =
        parse_filter(filter).into_iter().map(|p| p.to_lowercase()).collect();
    if std::fs::metadata(to_long_path(effective_dest)).is_err() {
        return Vec::new();
    }
    let src_root = std::path::Path::new(source);
    let dest_clean = effective_dest.trim_end_matches('\\').to_lowercase();
    let mut out = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(to_long_path(effective_dest))];
    while let Some(current) = stack.pop() {
        let rd = match std::fs::read_dir(&current) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            let path_str = clean_long_prefix(&path.to_string_lossy());
            let name = entry.file_name().to_string_lossy().to_string();
            if !patterns.is_empty() && matches_filter(&name, &patterns) {
                continue;
            }
            if ft.is_file() {
                let rel_str = if path_str.to_lowercase().starts_with(&dest_clean) {
                    path_str[effective_dest.trim_end_matches('\\').len()..]
                        .trim_start_matches('\\')
                        .to_string()
                } else {
                    // Fallback to Path strip_prefix
                    match path.strip_prefix(std::path::Path::new(effective_dest)) {
                        Ok(r) => r.to_string_lossy().to_string(),
                        Err(_) => continue,
                    }
                };
                if rel_str.is_empty() {
                    continue;
                }
                let src_counterpart = src_root.join(&rel_str);
                let src_long = to_long_path(&src_counterpart.to_string_lossy());
                if std::fs::metadata(&src_long).is_err() {
                    let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push(ExtraFile {
                        full_path: path.to_string_lossy().to_string(),
                        size: sz,
                        name,
                    });
                }
            } else if ft.is_dir() {
                stack.push(path);
            }
        }
    }
    out
}

fn cleanup_extra_empty_dirs_dfs(
    dir: &std::path::Path,
    src_root: &std::path::Path,
    effective_dest: &str,
    dest_root_clean: &str,
    lower_patterns: &[String],
    removed: &mut u32,
) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let sub = entry.path();
        cleanup_extra_empty_dirs_dfs(
            &sub,
            src_root,
            effective_dest,
            dest_root_clean,
            lower_patterns,
            removed,
        );

        let name = entry.file_name().to_string_lossy().to_string();
        if !lower_patterns.is_empty() && matches_filter(&name, lower_patterns) {
            continue;
        }
        let dir_str_clean = clean_long_prefix(&sub.to_string_lossy());
        let rel_str = if dir_str_clean.to_lowercase().starts_with(dest_root_clean) {
            dir_str_clean[effective_dest.trim_end_matches('\\').len()..]
                .trim_start_matches('\\')
                .to_string()
        } else {
            match sub.strip_prefix(std::path::Path::new(effective_dest)) {
                Ok(r) => r.to_string_lossy().to_string(),
                Err(_) => continue,
            }
        };
        if rel_str.is_empty() {
            continue;
        }
        let src_long = to_long_path(&src_root.join(&rel_str).to_string_lossy());
        if std::fs::metadata(&src_long).is_ok() {
            continue;
        }
        let is_empty = std::fs::read_dir(&sub).map(|mut r| r.next().is_none()).unwrap_or(false);
        if is_empty && std::fs::remove_dir(&sub).is_ok() {
            *removed += 1;
        }
    }
}

pub(crate) fn cleanup_extra_empty_dirs(
    source: &str,
    effective_dest: &str,
    filter: Option<&str>,
) -> u32 {
    if std::fs::metadata(to_long_path(effective_dest)).is_err() {
        return 0;
    }
    let lower_patterns: Vec<String> =
        parse_filter(filter).into_iter().map(|p| p.to_lowercase()).collect();
    let dest_root_clean = effective_dest.trim_end_matches('\\').to_lowercase();
    let src_root = std::path::Path::new(source);
    let mut removed = 0u32;
    cleanup_extra_empty_dirs_dfs(
        std::path::Path::new(&to_long_path(effective_dest)),
        src_root,
        effective_dest,
        &dest_root_clean,
        &lower_patterns,
        &mut removed,
    );
    removed
}

fn build_cancelled_summary(
    outcomes: &Mutex<Vec<pool::ShardOutcome>>,
    tracker: &Mutex<pool::Tracker>,
    start: Instant,
    workers: usize,
    retried_ok: u32,
    sync_deletes: Option<(u32, u32)>,
) -> WarpSummary {
    let mut s = WarpSummary {
        total_files: 0,
        transferred: 0,
        skipped: 0,
        failed: 0,
        duration_ms: start.elapsed().as_millis() as u64,
        bytes_transferred: lock_ok(tracker).bytes_done,
        cancelled: true,
        error_code: 0,
        error_message: String::new(),
        verified: false,
        verify_mismatches: 0,
        workers_used: workers as u32,
        retried_ok,
        verify_mode: String::new(),
    };
    for o in lock_ok(outcomes).iter() {
        s.total_files += o.transferred + o.skipped + o.failed;
        s.transferred += o.transferred;
        s.skipped += o.skipped;
        s.failed += o.failed;
    }
    if let Some((sync_delete_transferred, sync_delete_failed)) = sync_deletes {
        s.total_files += sync_delete_transferred + sync_delete_failed;
        s.transferred += sync_delete_transferred;
        s.failed += sync_delete_failed;
    }
    s
}

fn transfer_parallel(
    window: Window,
    control: &TransferControl,
    req: &TransferRequest,
    workers_requested: usize,
    total_bytes: u64,
    total_files: u64,
) -> Result<WarpSummary, String> {
    let source = req.source.as_str();
    let destination = req.destination.as_str();
    let effective_dest = req.effective_dest.as_str();
    let mode = req.mode.as_str();
    let conflict = req.conflict.as_str();
    let verify = req.verify;
    let filter = req.filter.as_deref();
    let verify_mode = &req.verify_mode;

    let start = Instant::now();

    let shard_list = shards::partition_balanced_with_stats(
        source,
        effective_dest,
        workers_requested,
        total_bytes,
    );
    if shard_list.len() < 2 && !shard_list.iter().any(|s| s.chunk_files.is_some()) {
        return engine_seq::warp_file_op_sync(
            window,
            control,
            req,
            total_bytes,
            total_files as u32,
        );
    }

    let workers = workers_requested.min(shard_list.len()).max(1);

    // — Two-phase Sync: collect *EXTRA (dest-only) for delete phase ---------
    let is_sync = mode == "sync";
    let source_bytes: u64 = shard_list.iter().map(|s| s.est_bytes).sum();
    let source_files: u32 =
        shard_list.iter().map(|s| s.est_files.min(u32::MAX as u64) as u32).sum();
    let mut extra_files_vec: Vec<ExtraFile> = Vec::new();
    let mut extra_bytes: u64 = 0;
    let mut extra_count: u32 = 0;
    if is_sync {
        extra_files_vec = collect_extra_files(source, effective_dest, filter);
        extra_bytes = extra_files_vec.iter().map(|e| e.size).sum();
        extra_count = extra_files_vec.len() as u32;
        if extra_count > 0 {
            log_event(&format!(
                "sync delete phase: {} extra files, {} bytes",
                extra_count, extra_bytes
            ));
        }
    }
    let total_bytes = source_bytes.saturating_add(extra_bytes);
    let total_files_scan = source_files.saturating_add(extra_count);
    // Free-space needs only source bytes (deletes free space); using total would over-block
    preflight::ensure_free_space(destination, effective_dest, source_bytes)?;

    let shards_total = shard_list.len() as u32;
    let usb = preflight::is_path_on_usb(source) || preflight::is_path_on_usb(effective_dest);
    let move_mode = mode == "move";
    let skip_conflict = conflict == "skip";

    log_event(&format!(
        "parallel: {} shards, {} workers, {} bytes est (source {} + extra {}), mode={}",
        shards_total, workers, total_bytes, source_bytes, extra_bytes, mode
    ));

    // Metadata kept aside BEFORE the queue consumes the shards — retries need
    // each failed shard's src/dst/root_only/chunk_files back.
    type ShardMeta = (String, String, bool, Option<Vec<String>>);
    let shard_meta: HashMap<u64, ShardMeta> = shard_list
        .iter()
        .map(|s| (s.id, (s.src.clone(), s.dst.clone(), s.root_only, s.chunk_files.clone())))
        .collect();

    let tracker =
        Mutex::new(pool::Tracker::new(total_bytes, total_files_scan, total_bytes == 0, false));
    let queue: Mutex<VecDeque<shards::Shard>> = Mutex::new(shard_list.into_iter().collect());
    let outcomes: Mutex<Vec<pool::ShardOutcome>> = Mutex::new(Vec::new());
    use std::sync::atomic::AtomicU32;
    let live_workers = std::sync::Arc::new(AtomicU32::new(0));
    let done_shards = std::sync::Arc::new(AtomicU32::new(0));

    let sink: std::sync::Arc<dyn ShardSink> = std::sync::Arc::new(WindowSink {
        window: window.clone(),
        shards_total,
        live_workers: live_workers.clone(),
        done_shards: done_shards.clone(),
    });

    let mt_per_worker: u32 = if usb { 4 } else { 8 };

    // — Sync Phase 1: parallel delete of *EXTRA (strictly before any copy) ---
    // Reuses the same worker count (8 delete -> 8 copy, never 4+4 concurrent).
    // Tracker is shared so progress is continuous; live_workers shows 8 during
    // both phases, done_shards only tracks copy shards.
    let mut sync_delete_transferred: u32 = 0;
    let mut sync_delete_failed: u32 = 0;
    // Back up every extra file before deleting it so Sync can be undone.
    let sync_backup = if is_sync && !extra_files_vec.is_empty() {
        Some(trash::begin_sync_backup())
    } else {
        None
    };
    let deleted_rel: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if is_sync && !extra_files_vec.is_empty() {
        use std::sync::atomic::Ordering;
        let dq: Mutex<VecDeque<ExtraFile>> = Mutex::new(extra_files_vec.into_iter().collect());
        let failed = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let transferred = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let bytes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        log_event(&format!(
            "sync phase 1: deleting {} extra files with {} workers",
            extra_count, workers
        ));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    live_workers.fetch_add(1, Ordering::SeqCst);
                    loop {
                        while control.is_paused() && !control.is_cancelled() {
                            std::thread::sleep(std::time::Duration::from_millis(80));
                        }
                        if control.is_cancelled() {
                            break;
                        }
                        let entry = lock_ok(&dq).pop_front();
                        let Some(entry) = entry else { break };
                        // Safety: never delete a file we could not back up.
                        if let Some((_, backup_root)) = &sync_backup {
                            match trash::backup_file(backup_root, effective_dest, &entry.full_path)
                            {
                                Ok(rel) => lock_ok(&deleted_rel).push(rel),
                                Err(e) => {
                                    failed.fetch_add(1, Ordering::SeqCst);
                                    sink.error_line(&format!(
                                        "Backup failed {}: {}",
                                        entry.full_path, e
                                    ));
                                    log_event(&format!(
                                        "sync backup failed {}: {}",
                                        hash_path(&entry.full_path),
                                        e
                                    ));
                                    continue;
                                }
                            }
                        }
                        let long = to_long_path(&entry.full_path);
                        let res =
                            std::fs::remove_file(&long).or_else(|_| std::fs::remove_dir_all(&long));
                        match res {
                            Ok(()) => {
                                transferred.fetch_add(1, Ordering::SeqCst);
                                bytes.fetch_add(entry.size, Ordering::SeqCst);
                                let mut g = lock_ok(&tracker);
                                if let Some(p) = g.ingest(
                                    &RoboLine::Extra { size: entry.size, name: entry.name.clone() },
                                    Instant::now(),
                                ) {
                                    drop(g);
                                    sink.progress(&p);
                                }
                            }
                            Err(e) => {
                                if e.kind() != std::io::ErrorKind::NotFound {
                                    failed.fetch_add(1, Ordering::SeqCst);
                                    sink.error_line(&format!(
                                        "Delete failed {}: {}",
                                        entry.full_path, e
                                    ));
                                    log_event(&format!(
                                        "sync delete failed {}: {}",
                                        hash_path(&entry.full_path),
                                        e
                                    ));
                                } else {
                                    transferred.fetch_add(1, Ordering::SeqCst);
                                    bytes.fetch_add(entry.size, Ordering::SeqCst);
                                    let mut g = lock_ok(&tracker);
                                    if let Some(p) = g.ingest(
                                        &RoboLine::Extra {
                                            size: entry.size,
                                            name: entry.name.clone(),
                                        },
                                        Instant::now(),
                                    ) {
                                        drop(g);
                                        sink.progress(&p);
                                    }
                                }
                            }
                        }
                    }
                    live_workers.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        // Record the backup even on partial failure/cancel so it can be undone.
        if let Some((ts, backup_root)) = &sync_backup {
            let rels = lock_ok(&deleted_rel).clone();
            if !rels.is_empty() {
                trash::log_trash_at(*ts, "sync", source, effective_dest, rels, Some(backup_root));
            }
        }
        sync_delete_transferred = transferred.load(Ordering::SeqCst);
        sync_delete_failed = failed.load(Ordering::SeqCst);
        let sync_delete_bytes = bytes.load(Ordering::SeqCst);
        // Cleanup empty extra dirs after files are gone (sequential, bottom-up)
        let dirs_removed = cleanup_extra_empty_dirs(source, effective_dest, filter);
        if dirs_removed > 0 {
            log_event(&format!("sync phase 1: removed {} empty extra dirs", dirs_removed));
        }
        if control.is_cancelled() {
            let s = WarpSummary {
                total_files: sync_delete_transferred + sync_delete_failed,
                transferred: sync_delete_transferred,
                skipped: 0,
                failed: sync_delete_failed,
                duration_ms: start.elapsed().as_millis() as u64,
                bytes_transferred: lock_ok(&tracker).bytes_done,
                cancelled: true,
                error_code: 0,
                error_message: String::new(),
                verified: false,
                verify_mismatches: 0,
                workers_used: workers as u32,
                retried_ok: 0,
                verify_mode: String::new(),
            };
            log_event(&format!(
                "sync parallel cancelled during delete phase after {} ms",
                s.duration_ms
            ));
            return Ok(s);
        }
        if sync_delete_failed > 0 {
            // Strict gate: if any delete failed, abort before copy touches dest
            let s = WarpSummary {
                total_files: total_files_scan,
                transferred: sync_delete_transferred,
                skipped: 0,
                failed: sync_delete_failed,
                duration_ms: start.elapsed().as_millis() as u64,
                bytes_transferred: sync_delete_bytes,
                cancelled: false,
                error_code: 8,
                error_message: format!("Sync delete phase failed: {} extra file(s) could not be deleted — check permissions or locked files.", sync_delete_failed),
                verified: false,
                verify_mismatches: 0,
                workers_used: workers as u32,
                retried_ok: 0,
            verify_mode: String::new(),
            };
            log_event(&format!(
                "sync delete phase failed: {} files, aborting copy",
                sync_delete_failed
            ));
            return Ok(s);
        }
        log_event(&format!(
            "sync phase 1 complete: {} files deleted, {} bytes",
            sync_delete_transferred, sync_delete_bytes
        ));
        // Reset live_workers decay already done; done_shards remains 0 for copy phase
    }

    // — Phase 2: parallel copy (or sole phase for non-sync) ------------------
    // For sync, copy runs with /E only (deletes already done). For copy/move same as before.
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                // Pause gate: finish nothing new while paused. In-flight
                // shards run to completion (honest semantics surfaced in UI).
                while control.is_paused() && !control.is_cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                }
                if control.is_cancelled() {
                    break;
                }
                let shard = lock_ok(&queue).pop_front();
                let Some(shard) = shard else { break };
                // File-chunk shards (Plan B flat-dir) use direct copy, not robocopy
                let is_chunk = shard.chunk_files.is_some();
                log_json(
                    "info",
                    "shard_start",
                    serde_json::json!({ "id": shard.id, "src_hash": hash_path(&shard.src), "chunk": is_chunk }),
                );
                live_workers.fetch_add(1, Ordering::SeqCst);
                let outcome = if is_chunk {
                    run_file_chunk_shard(
                        control,
                        &shard,
                        Some(&tracker),
                        sink.clone(),
                        skip_conflict,
                        move_mode,
                    )
                } else {
                    let args = pool::shard_args_with_filter(
                        &shard.src,
                        &shard.dst,
                        skip_conflict,
                        shard.root_only,
                        move_mode,
                        mt_per_worker,
                        filter,
                    );
                    run_shard(control, shard.id, &args, Some(&tracker), sink.clone())
                };
                live_workers.fetch_sub(1, Ordering::SeqCst);
                match outcome {
                    Ok(outcome) => {
                        done_shards.fetch_add(1, Ordering::SeqCst);
                        lock_ok(&outcomes).push(outcome);
                    }
                    Err(e) => log_event(&format!("shard {} spawn failed: {}", shard.id, e)),
                }
            });
        }
    });

    // — Cancelled? Report partials and stop. --------------------------------
    if control.is_cancelled() {
        let s = build_cancelled_summary(
            &outcomes,
            &tracker,
            start,
            workers,
            0,
            is_sync.then_some((sync_delete_transferred, sync_delete_failed)),
        );
        log_event(&format!(
            "parallel cancelled after {} ms, {}/{} files",
            s.duration_ms, s.transferred, s.total_files
        ));
        return Ok(s);
    }

    // — Retry pass — sequential, max 2 attempts per failed shard ------------
    // robocopy skips already-copied files ("Same"), so re-running a failed
    // shard only copies what is missing or was locked. Deliberately single-
    // threaded: failures cluster around file locks/network hiccups, and
    // hammering them in parallel makes them worse.
    const MAX_RETRY_ATTEMPTS: u32 = 2;
    let mut retried_ok = 0u32;
    let mut retry_ids: Vec<u64> = lock_ok(&outcomes)
        .iter()
        .filter(|o| o.exit_code >= 8 || o.failed > 0)
        .map(|o| o.id)
        .collect();
    retry_ids.sort_unstable();

    for id in retry_ids {
        for attempt in 0..MAX_RETRY_ATTEMPTS {
            if control.is_cancelled() {
                break;
            }
            let Some(prev) = lock_ok(&outcomes).iter().find(|o| o.id == id).cloned() else { break };
            if prev.failed == 0 && prev.exit_code < 8 {
                break;
            }
            let Some((src, dst, root_only, chunk_files)) = shard_meta.get(&id).cloned() else {
                break;
            };
            log_event(&format!(
                "retry shard {} attempt {}/{} ({} failed files)",
                id,
                attempt + 1,
                MAX_RETRY_ATTEMPTS,
                prev.failed
            ));
            // Roll back the failed attempt's byte contribution so the tracker
            // reflects exactly one completed pass over this shard afterwards.
            lock_ok(&tracker).revert_bytes(prev.counted_bytes);
            live_workers.fetch_add(1, Ordering::SeqCst);
            let retried = if let Some(files) = chunk_files {
                let shard = shards::Shard {
                    id,
                    src: src.clone(),
                    dst: dst.clone(),
                    est_bytes: 0,
                    est_files: files.len() as u64,
                    root_only,
                    chunk_files: Some(files),
                };
                run_file_chunk_shard(
                    control,
                    &shard,
                    Some(&tracker),
                    sink.clone(),
                    skip_conflict,
                    move_mode,
                )
            } else {
                let args = pool::shard_args_with_filter(
                    &src,
                    &dst,
                    skip_conflict,
                    root_only,
                    move_mode,
                    mt_per_worker,
                    filter,
                );
                run_shard(control, id, &args, Some(&tracker), sink.clone())
            };
            live_workers.fetch_sub(1, Ordering::SeqCst);
            match retried {
                Ok(fresh) => {
                    if fresh.failed == 0 {
                        done_shards.fetch_add(1, Ordering::SeqCst);
                    }
                    retried_ok += pool::recovered_from_retry(prev.failed, fresh.failed);
                    let mut outs = lock_ok(&outcomes);
                    if let Some(slot) = outs.iter_mut().find(|o| o.id == id) {
                        *slot = fresh;
                    } else {
                        outs.push(fresh);
                    }
                }
                Err(e) => {
                    log_event(&format!("retry shard {} spawn failed: {}", id, e));
                    break;
                }
            }
        }
    }
    if control.is_cancelled() {
        return Ok(build_cancelled_summary(
            &outcomes,
            &tracker,
            start,
            workers,
            retried_ok,
            is_sync.then_some((sync_delete_transferred, sync_delete_failed)),
        ));
    }

    // — Assemble summary from final per-shard outcomes -----------------------
    let mut s = WarpSummary {
        total_files: 0,
        transferred: 0,
        skipped: 0,
        failed: 0,
        duration_ms: 0,
        bytes_transferred: 0,
        cancelled: false,
        error_code: 0,
        error_message: String::new(),
        verified: false,
        verify_mismatches: 0,
        workers_used: workers as u32,
        retried_ok,
        verify_mode: String::new(),
    };
    {
        let outs = lock_ok(&outcomes);
        for o in outs.iter() {
            s.total_files += o.transferred + o.skipped + o.failed;
            s.transferred += o.transferred;
            s.skipped += o.skipped;
            s.failed += o.failed;
        }
        let codes: Vec<i32> =
            outs.iter().filter(|o| o.had_exit_code).map(|o| o.exit_code).collect();
        let worst = codes.iter().copied().max().unwrap_or(0);
        s.error_code = worst;
        if worst >= 8 {
            s.error_message = robocopy_exit_message(worst)
                .unwrap_or_else(|| format!("Transfer failed (exit code {})", worst));
        } else if outs.iter().any(|o| !o.had_exit_code) {
            s.error_message =
                "Transfer terminated unexpectedly (no exit code — process was killed)".to_string();
            s.error_code = -1;
        }
    }
    if is_sync {
        s.total_files += sync_delete_transferred + sync_delete_failed;
        s.transferred += sync_delete_transferred;
        s.failed += sync_delete_failed;
        // bytes_transferred already includes delete bytes via tracker, so just keep it
        if sync_delete_failed > 0 && s.error_code < 8 {
            s.error_code = 8;
            s.error_message = format!("Sync delete phase had {} failure(s)", sync_delete_failed);
        }
    }
    {
        let t = lock_ok(&tracker);
        s.bytes_transferred = t.bytes_done;
    }
    s.duration_ms = start.elapsed().as_millis() as u64;

    // — Post-transfer tail — mirrors the sequential engine -------------------
    if s.error_code >= 8 || s.error_code < 0 && !s.error_message.is_empty() && s.error_code == -1 {
        log_event(&format!(
            "parallel failed code={} transferred={} skipped={} failed={} msg={}",
            s.error_code, s.transferred, s.skipped, s.failed, s.error_message
        ));
        return Ok(s); // same contract as sequential: Ok(summary) carrying the error
    }

    log_event(&format!(
        "parallel success code={} transferred={} skipped={} failed={} bytes={} retried_ok={}",
        s.error_code, s.transferred, s.skipped, s.failed, s.bytes_transferred, s.retried_ok
    ));

    if move_mode && s.failed == 0 {
        trash::log_trash(mode, source, effective_dest, vec![]);
        remove_empty_dirs(std::path::Path::new(source));
    }
    // Parallel Sync logs its trash entry in phase 1, where the backup exists.

    if verify && mode != "move" && s.failed == 0 {
        let _ = window.emit("warp-verifying", ());
        let (mismatches, used) = verify::verify_with_mode(source, effective_dest, verify_mode);
        s.verify_mismatches = mismatches;
        s.verified = true;
        s.verify_mode = used;
        log_event(&format!("verify mismatches={} mode={}", s.verify_mismatches, s.verify_mode));
    }

    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::should_attempt_parallel;

    #[test]
    fn sync_is_allowed_in_parallel_when_not_throttled() {
        assert!(should_attempt_parallel(Some(4), 0, 500, 300 << 20, 3));
    }

    #[test]
    fn throttle_and_single_dir_stay_sequential() {
        assert!(!should_attempt_parallel(Some(4), 5, 500, 300 << 20, 3));
        assert!(!should_attempt_parallel(Some(4), 0, 500, 300 << 20, 1));
        assert!(!should_attempt_parallel(Some(1), 0, 500, 300 << 20, 3));
    }
}
