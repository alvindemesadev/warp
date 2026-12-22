#![allow(clippy::too_many_arguments, clippy::lines_filter_map_ok)]
// Parallel transfer pool primitives — everything here is Tauri-free so it can
// be unit-tested in isolation.
//
//  - `Tracker`      : live display aggregation (bytes, %, speed EWMA, emit
//                     throttle). Faithful port of the sequential loop's math;
//                     the sequential engine keeps its own inline copy untouched
//                     so the shipped behavior can never silently drift.
//  - `shard_args`   : robocopy argument set for one shard.
//  - `choose_auto_workers_with_reason` : hardware- and workload-aware policy.
//  - `resolve_workers_for` : legacy/explicit compatibility wrapper.
//  - `consume_stream` : parses one child's stdout into local shard counters +
//                     optional shared tracker events.

use std::io::BufRead;
use std::sync::Mutex;
use std::time::Instant;

use crate::progress::{fmt_speed, overall_pct, EmitThrottle, SpeedEwma, LARGE_THRESHOLD};
use crate::{parse_line, RoboLine, WarpProgress};

// — Tracker -------------------------------------------------------------------

pub(crate) struct PendingLarge {
    size: u64,
    name: String,
    credited: u64,
}

/// Live aggregate state shared across workers. Counters here drive the real-
/// time UI only — the FINAL summary comes from per-shard `ShardOutcome`s.
pub(crate) struct Tracker {
    pub total_bytes: u64,
    pub files_total_scan: u32,
    pub indeterminate: bool,

    pub bytes_done: u64,
    pub transferred: u32,
    pub skipped: u32,
    pub failed: u32,
    pub files_seen: u32,

    /// Sequential mode defers >=10 MB files to per-file `%` lines for smooth
    /// single-file progress. Parallel mode disables deferral: several large
    /// files stream concurrently and a single pending-slot would misattribute.
    defer_large: bool,
    large_threshold: u64,
    pending_large: Option<PendingLarge>,

    indeterminate_tick: u32,

    pub(crate) speed: SpeedEwma,
    pub(crate) emit: EmitThrottle,
}

impl Tracker {
    pub(crate) fn new(
        total_bytes: u64,
        files_total_scan: u32,
        indeterminate: bool,
        defer_large: bool,
    ) -> Self {
        Self {
            total_bytes,
            files_total_scan,
            indeterminate,
            bytes_done: 0,
            transferred: 0,
            skipped: 0,
            failed: 0,
            files_seen: 0,
            defer_large,
            large_threshold: LARGE_THRESHOLD,
            pending_large: None,
            indeterminate_tick: 0,
            speed: SpeedEwma::new(),
            emit: EmitThrottle::new(),
        }
    }

    fn note_bytes(&mut self, n: u64, now: Instant) {
        self.bytes_done = self.bytes_done.saturating_add(n);
        // Drift fix: source changed between scan and copy — expand the total
        // instead of clamping forever below 100%.
        if self.bytes_done > self.total_bytes && self.total_bytes > 0 {
            self.total_bytes = self.bytes_done;
        }
        self.speed.note_bytes(n, now);
    }

    /// Compatibility accessors for tests/callers (single source lives in SpeedEwma).
    #[allow(dead_code)]
    pub(crate) fn last_bps(&self) -> u64 {
        self.speed.bps()
    }

    #[allow(dead_code)]
    pub(crate) fn last_speed_str(&self) -> &str {
        self.speed.speed_str()
    }

    /// Credit the remainder of a deferred large file.
    pub(crate) fn finalize_pending(&mut self) {
        if let Some(p) = self.pending_large.take() {
            let rest = p.size.saturating_sub(p.credited);
            if rest > 0 {
                self.note_bytes(rest, Instant::now());
            }
        }
    }

    fn current_pct(&mut self) -> u32 {
        if self.indeterminate {
            self.indeterminate_tick = (self.indeterminate_tick + 1) % 100;
            self.indeterminate_tick
        } else {
            overall_pct(self.bytes_done, self.total_bytes)
        }
    }

    fn maybe_emit(&mut self, name: String, pct: u32, now: Instant) -> Option<WarpProgress> {
        if self.emit.should_emit(pct, now) {
            Some(WarpProgress {
                percentage: pct,
                current_file: name,
                speed: self.speed.speed_str().to_string(),
                files_done: self.files_seen,
                files_total: self.files_total_scan,
                indeterminate: self.indeterminate,
                bytes_per_sec: self.speed.bps(),
                bytes_done: self.bytes_done,
                total_bytes: self.total_bytes,
                active_workers: 0, // coordinator stamps real values before emitting
                shards_done: 0,
                shards_total: 0,
            })
        } else {
            None
        }
    }

    pub(crate) fn ingest(&mut self, line: &RoboLine, now: Instant) -> Option<WarpProgress> {
        match line {
            RoboLine::FileHeader { is_same, is_error, size, name } => {
                if self.defer_large {
                    self.finalize_pending();
                }
                self.files_seen += 1;
                if *is_error {
                    self.failed += 1;
                } else if *is_same {
                    self.skipped += 1;
                } else {
                    self.transferred += 1;
                }

                // Parity with the sequential engine: "Same"/error rows also
                // advance byte progress (a Same file IS done — nothing left to
                // copy for it); only genuinely-deferred large copies wait.
                let is_deferred = self.defer_large
                    && !*is_same
                    && !*is_error
                    && !self.indeterminate
                    && *size >= self.large_threshold;
                if is_deferred {
                    self.pending_large =
                        Some(PendingLarge { size: *size, name: name.clone(), credited: 0 });
                    let pct = self.current_pct();
                    return self.maybe_emit(name.clone(), pct, now);
                }

                self.note_bytes(*size, now);
                let pct = self.current_pct();
                self.maybe_emit(name.clone(), pct, now)
            }

            RoboLine::Percent(p) => {
                if !self.defer_large {
                    return None;
                }
                let pend = self.pending_large.as_mut()?;
                let p_clamped = p.clamp(0.0, 100.0);
                let want = (pend.size as f64 * p_clamped / 100.0) as u64;
                if want <= pend.credited {
                    return None; // regression/no-op — ignore like the sequential engine
                }
                let delta = want - pend.credited;
                pend.credited = want;
                let name = pend.name.clone();
                self.note_bytes(delta, now);
                let pct = if self.indeterminate {
                    self.indeterminate_tick
                } else {
                    overall_pct(self.bytes_done, self.total_bytes)
                };
                self.maybe_emit(name, pct, now)
            }

            RoboLine::Extra { size, name } => {
                // Parallel engine never runs Sync (hard gate), but handle Extra
                // so future callers and tests see live progress for deletes.
                self.files_seen += 1;
                self.transferred += 1;
                self.note_bytes(*size, now);
                let pct = self.current_pct();
                self.maybe_emit(format!("Deleting {}", name), pct, now)
            }

            RoboLine::Speed(bps) => {
                if self.speed.speed_str().is_empty() {
                    // Seed EWMA display from robocopy's own Bytes/sec (first-second bootstrap).
                    self.speed.last_bps = *bps;
                    self.speed.last_speed_str = fmt_speed(*bps);
                }
                None
            }

            RoboLine::Skip => None,
        }
    }

    /// Undo a failed attempt's live accounting before a retry re-runs it.
    pub(crate) fn revert_outcome(&mut self, prev: &ShardOutcome) {
        self.bytes_done = self.bytes_done.saturating_sub(prev.counted_bytes);
        let seen = prev.transferred.saturating_add(prev.skipped).saturating_add(prev.failed);
        self.files_seen = self.files_seen.saturating_sub(seen);
        self.transferred = self.transferred.saturating_sub(prev.transferred);
        self.skipped = self.skipped.saturating_sub(prev.skipped);
        self.failed = self.failed.saturating_sub(prev.failed);
    }
}

// — Shard execution primitives ----------------------------------------------

#[derive(Clone, Debug, Default)]
pub(crate) struct LocalCounters {
    pub transferred: u32,
    pub skipped: u32,
    pub failed: u32,
    pub seen: u32,
    pub counted_bytes: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct ShardOutcome {
    pub id: u64,
    pub transferred: u32,
    pub skipped: u32,
    pub failed: u32,
    pub counted_bytes: u64,
    pub exit_code: i32,
    pub had_exit_code: bool,
}

impl ShardOutcome {
    pub(crate) fn from_local(
        id: u64,
        l: &LocalCounters,
        exit_code: i32,
        had_exit_code: bool,
    ) -> Self {
        Self {
            id,
            transferred: l.transferred,
            skipped: l.skipped,
            failed: l.failed,
            counted_bytes: l.counted_bytes,
            exit_code,
            had_exit_code,
        }
    }
}

/// Robocopy arguments for one shard. Mirrors the sequential flag set minus
/// mode/throttle branches the coordinator handles explicitly (`/MOVE`, `/LEV:1`).
#[allow(dead_code)]
pub(crate) fn shard_args(
    src: &str,
    dst: &str,
    skip_conflict: bool,
    root_only: bool,
    move_mode: bool,
    mt: u32,
) -> Vec<String> {
    shard_args_with_filter(src, dst, skip_conflict, root_only, move_mode, mt, None)
}

pub(crate) fn shard_args_with_filter(
    src: &str,
    dst: &str,
    skip_conflict: bool,
    root_only: bool,
    move_mode: bool,
    mt: u32,
    filter: Option<&str>,
) -> Vec<String> {
    let mut args = vec![src.to_string(), dst.to_string()];
    if move_mode {
        args.push("/MOVE".to_string());
    }
    if skip_conflict {
        args.push("/XO".to_string());
        args.push("/XN".to_string());
    }
    args.extend([
        "/E".to_string(),
        "/NP".to_string(),
        "/R:0".to_string(),
        "/W:0".to_string(),
        "/BYTES".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
        "/XJ".to_string(), // exclude junctions (matches walk_dir symlink skip)
        "/XJD".to_string(),
        "/COPY:DAT".to_string(),
    ]);
    if root_only {
        args.push("/LEV:1".to_string());
    }
    for t in crate::parse_filter(filter) {
        if args.len() > 60 {
            break;
        }
        args.push("/XF".to_string());
        args.push(t.clone());
        args.push("/XD".to_string());
        args.push(t);
    }
    args.push(format!("/MT:{mt}"));
    args
}

/// Inputs for the deterministic, hardware- and workload-aware worker policy.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorkerContext {
    pub total_files: u64,
    pub total_bytes: u64,
    pub throttle: u32,
    pub cpu_cores: usize,
    pub is_network: bool,
    pub is_removable: bool,
    pub is_usb_bus: bool,
    pub any_hdd: bool,
    pub same_disk: bool,
    pub slow_health: bool,
}

/// Deterministic 10-row worker selection matrix returning `(workers, reason)`.
pub(crate) fn choose_auto_workers_with_reason(ctx: &WorkerContext) -> (usize, &'static str) {
    // 1. Hard gate: `/IPG` throttling is per-process.
    if ctx.throttle > 0 {
        return (1, "throttle");
    }
    // 2. Empty or tiny job: thread/process startup outweighs gain.
    if ctx.total_files == 0 || (ctx.total_files < 200 && ctx.total_bytes < 64 * 1024 * 1024) {
        return (1, "small_job");
    }
    let avg_file_size = ctx.total_bytes / ctx.total_files;
    // 3. Large sequential files already saturate bandwidth on 1 worker.
    if avg_file_size >= 128 * 1024 * 1024 {
        return (1, "large_sequential");
    }
    // 4. Slow / seek-bound media caps safely at 2 workers.
    if ctx.is_removable {
        return (2, "removable");
    }
    if ctx.any_hdd {
        return (2, "hdd");
    }
    if ctx.slow_health {
        return (2, "slow_health");
    }
    // 5. Network (UNC/SMB): hide per-file latency on small trees without flooding 1GbE.
    if ctx.is_network {
        return if avg_file_size < 1024 * 1024 && ctx.total_files >= 500 {
            (4, "network_small")
        } else {
            (3, "network")
        };
    }
    // 6. External USB SSD (non-removable, non-HDD, USB bus).
    if ctx.is_usb_bus {
        return (4, "usb_ssd");
    }
    // 7. Same physical SSD/NVMe disk: avoid doubling contention on one controller.
    if ctx.same_disk {
        return if avg_file_size >= 16 * 1024 * 1024 {
            (2, "same_disk_large")
        } else {
            (4, "same_disk")
        };
    }
    let base = (ctx.cpu_cores / 2).max(2);
    // 8. Cross-drive SSD/NVMe, metadata-heavy small files on 8+ cores.
    if avg_file_size < 256 * 1024 && ctx.total_files >= 1_000 && ctx.cpu_cores >= 8 {
        return (8, "nvme_small");
    }
    // 9. Cross-drive SSD/NVMe, medium files (< 1 MB avg).
    if avg_file_size < 1024 * 1024 {
        return (6.min(base), "nvme_medium");
    }
    // 10. Cross-drive SSD/NVMe, larger files (1 MB .. < 128 MB avg).
    (4.min(base), "nvme_large")
}

#[cfg(test)]
pub(crate) fn choose_auto_workers(ctx: &WorkerContext) -> usize {
    choose_auto_workers_with_reason(ctx).0
}

/// Legacy/explicit compatibility wrapper delegating Auto (`requested == 0`)
/// to `choose_auto_workers_with_reason`.
#[cfg(test)]
pub(crate) fn resolve_workers_for(
    requested: u8,
    _mode: &str,
    throttle: u32,
    shards: usize,
    total_files: u64,
    total_bytes: u64,
    usb: bool,
    network: bool,
) -> usize {
    if throttle > 0 || shards < 2 {
        return 1;
    }
    if requested > 1 {
        return (requested as usize).min(8);
    }
    let cpu_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8);
    choose_auto_workers(&WorkerContext {
        total_files,
        total_bytes,
        throttle,
        cpu_cores,
        is_network: network,
        is_removable: usb,
        is_usb_bus: false,
        any_hdd: false,
        same_disk: false,
        slow_health: false,
    })
}

/// Files recovered by a retry attempt = previous failures minus remaining ones.
pub(crate) fn recovered_from_retry(prev_failed: u32, new_failed: u32) -> u32 {
    prev_failed.saturating_sub(new_failed)
}

// — Stream consumption --------------------------------------------------------

/// Parse one robocopy child's stdout. Updates the shard-local counters always,
/// and the shared display tracker when one is attached. Emission callbacks run
/// on the calling thread; keep them cheap (they do IPC).
pub(crate) fn consume_stream<R: BufRead>(
    reader: R,
    is_cancelled: &dyn Fn() -> bool,
    tracker: Option<&Mutex<Tracker>>,
    local: &mut LocalCounters,
    mut on_progress: impl FnMut(WarpProgress),
    mut on_error_line: impl FnMut(String),
) {
    for line in reader.lines().flatten() {
        if is_cancelled() {
            break;
        }
        match parse_line(&line) {
            RoboLine::FileHeader { is_same, is_error, size, name } => {
                local.seen += 1;
                if is_error {
                    local.failed += 1;
                    on_error_line(name.clone());
                } else if is_same {
                    local.skipped += 1;
                } else {
                    local.transferred += 1;
                }
                // Parallel mode counts every header's bytes immediately --
                // counted_bytes therefore equals what the tracker was fed and
                // is exactly what a retry must revert.
                local.counted_bytes = local.counted_bytes.saturating_add(size);
                if let Some(t) = tracker {
                    let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                    let parsed = RoboLine::FileHeader { is_same, is_error, size, name };
                    if let Some(p) = g.ingest(&parsed, Instant::now()) {
                        drop(g);
                        on_progress(p);
                    }
                }
            }
            RoboLine::Extra { size, name } => {
                local.seen += 1;
                local.transferred += 1;
                local.counted_bytes = local.counted_bytes.saturating_add(size);
                if let Some(t) = tracker {
                    let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                    let parsed = RoboLine::Extra { size, name: name.clone() };
                    if let Some(p) = g.ingest(&parsed, Instant::now()) {
                        drop(g);
                        on_progress(p);
                    }
                }
            }
            parsed @ (RoboLine::Percent(_) | RoboLine::Speed(_)) => {
                if let Some(t) = tracker {
                    let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(p) = g.ingest(&parsed, Instant::now()) {
                        drop(g);
                        on_progress(p);
                    }
                }
            }
            RoboLine::Skip => {}
        }
    }
}

// — Tests ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn t(offset_ms: u64) -> Instant {
        Instant::now().checked_add(Duration::from_millis(offset_ms)).unwrap()
    }

    fn hdr(size: u64) -> RoboLine {
        RoboLine::FileHeader { is_same: false, is_error: false, size, name: format!("f{size}.bin") }
    }

    #[test]
    fn small_files_count_bytes_and_emit_monotonically() {
        let mut tr = Tracker::new(1000, 10, false, false);
        assert!(tr.ingest(&hdr(300), t(0)).is_some(), "first event always emits");
        let p = tr.ingest(&hdr(300), t(10)).expect("pct changed 30->60");
        assert_eq!(p.percentage, 60);
        assert_eq!(tr.bytes_done, 600);
        assert_eq!(tr.transferred, 2);
        // No pct change and <150ms -> suppressed.
        assert!(tr.ingest(&hdr(1), t(20)).is_none());
    }

    #[test]
    fn same_and_error_rows_still_advance_bytes_like_sequential() {
        let mut tr = Tracker::new(1000, 10, false, false);
        tr.ingest(&hdr(500), t(0));
        let same =
            RoboLine::FileHeader { is_same: true, is_error: false, size: 250, name: "s".into() };
        tr.ingest(&same, t(5)).unwrap();
        assert_eq!(tr.skipped, 1);
        assert_eq!(tr.bytes_done, 750);
        let err =
            RoboLine::FileHeader { is_same: false, is_error: true, size: 0, name: "e".into() };
        tr.ingest(&err, t(10));
        assert_eq!(tr.failed, 1);
    }

    #[test]
    fn drift_expands_total_instead_of_clamping_forever() {
        let mut tr = Tracker::new(100, 1, false, false);
        tr.ingest(&hdr(200), t(0));
        assert_eq!(tr.total_bytes, 200, "total grows to observed bytes");
        assert!(tr.bytes_done <= tr.total_bytes);
    }

    #[test]
    fn indeterminate_mode_pulses_without_totals() {
        let mut tr = Tracker::new(0, 0, true, false);
        let p = tr.ingest(&hdr(0), t(0)).unwrap();
        assert!(p.indeterminate);
        assert!(p.bytes_per_sec == 0 || p.percentage < 100);
    }

    #[test]
    fn deferred_large_file_tracks_percent_then_finalizes_full_size() {
        let mut tr = Tracker::new(2000, 2, false, true);

        // 1500-byte "large" file — the gate is lowered to 1000 directly so the
        // state machine is exercised without synthetic gigabyte numbers.
        // (The follow-up 500-byte file then stays under the gate.)
        tr.large_threshold = 1000;
        let big = RoboLine::FileHeader {
            is_same: false,
            is_error: false,
            size: 1500,
            name: "big".into(),
        };
        let p0 = tr.ingest(&big, t(0)).unwrap();
        assert_eq!(tr.bytes_done, 0, "deferred: nothing counted yet");

        let half = tr.ingest(&RoboLine::Percent(50.0), t(50)).unwrap();
        assert_eq!(half.bytes_done, 750);

        // Regression (percent going down) must be ignored.
        assert!(tr.ingest(&RoboLine::Percent(10.0), t(60)).is_none());
        assert_eq!(tr.bytes_done, 750);

        tr.finalize_pending();
        assert_eq!(tr.bytes_done, 1500, "finalize credits the remainder");

        // Next file counts normally.
        tr.ingest(&hdr(500), t(100));
        assert_eq!(tr.bytes_done, 2000);
        assert_eq!(p0.files_total, 2);
    }

    #[test]
    fn parallel_mode_ignores_percent_lines() {
        let mut tr = Tracker::new(1000, 2, false, false);
        tr.ingest(&hdr(400), t(0));
        assert!(tr.ingest(&RoboLine::Percent(90.0), t(5)).is_none());
        assert_eq!(tr.bytes_done, 400);
    }

    #[test]
    fn speed_ewma_forms_after_first_window() {
        let mut tr = Tracker::new(u64::MAX / 2, 100, false, false);
        tr.ingest(&hdr(50_000_000), t(0)); // 50MB instantly -> ~huge bps after 400ms window closes
        let p = tr.ingest(&hdr(50_000_000), t(450));
        assert!(p.is_some());
        assert!(!tr.speed.speed_str().is_empty(), "speed string populated after window");
        assert!(tr.speed.bps() > 0);
    }

    #[test]
    fn resolve_workers_gates_sync_throttle_and_small_jobs() {
        let big_files = 10_000u64;
        let big_bytes = 4u64 * 1024 * 1024 * 1024;
        // Hard gates win regardless of request.
        // Sync now allows parallel via two-phase delete->copy (throttle still gates).
        assert_eq!(resolve_workers_for(8, "sync", 0, 5, big_files, big_bytes, false, false), 8);
        assert_eq!(resolve_workers_for(8, "copy", 25, 5, big_files, big_bytes, false, false), 1);
        assert_eq!(resolve_workers_for(8, "copy", 0, 1, big_files, big_bytes, false, false), 1);
        // Explicit request honored on eligible jobs.
        assert_eq!(resolve_workers_for(4, "copy", 0, 5, big_files, big_bytes, false, false), 4);
        assert_eq!(
            resolve_workers_for(99, "copy", 0, 5, big_files, big_bytes, false, false),
            8,
            "clamped"
        );
        // Auto: medium caps (big_bytes/big_files = ~400 KB avg -> medium).
        assert_eq!(resolve_workers_for(0, "copy", 0, 5, big_files, big_bytes, true, false), 2);
        assert_eq!(resolve_workers_for(0, "copy", 0, 5, big_files, big_bytes, false, true), 4);
        let w = resolve_workers_for(0, "copy", 0, 5, big_files, big_bytes, false, false);
        assert!((2..=6).contains(&w));
        // Auto skips small jobs entirely.
        assert_eq!(resolve_workers_for(0, "copy", 0, 5, 10, 1024, false, false), 1);
    }

    #[test]
    fn choose_auto_workers_covers_full_10_row_matrix() {
        let base = WorkerContext {
            total_files: 2_000,
            total_bytes: 100 * 1024 * 1024, // 50 KB avg
            throttle: 0,
            cpu_cores: 16,
            is_network: false,
            is_removable: false,
            is_usb_bus: false,
            any_hdd: false,
            same_disk: false,
            slow_health: false,
        };
        // Row 1: throttle
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { throttle: 5, ..base }),
            (1, "throttle")
        );
        // Row 2: empty (no div-by-zero) & tiny job
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 0,
                total_bytes: 0,
                ..base
            }),
            (1, "small_job")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 199,
                total_bytes: 63 * 1024 * 1024,
                ..base
            }),
            (1, "small_job")
        );
        // Row 3: large sequential avg >= 128 MB
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 4,
                total_bytes: 512 * 1024 * 1024,
                ..base
            }),
            (1, "large_sequential")
        );
        // Row 4: removable, HDD, slow health
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { is_removable: true, ..base }),
            (2, "removable")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { any_hdd: true, ..base }),
            (2, "hdd")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { slow_health: true, ..base }),
            (2, "slow_health")
        );
        // Row 5: network small vs larger
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { is_network: true, ..base }),
            (4, "network_small")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                is_network: true,
                total_files: 200,
                total_bytes: 400 * 1024 * 1024, // 2 MB avg
                ..base
            }),
            (3, "network")
        );
        // Row 6: external USB SSD
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { is_usb_bus: true, ..base }),
            (4, "usb_ssd")
        );
        // Row 7: same physical disk small vs large
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { same_disk: true, ..base }),
            (4, "same_disk")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                same_disk: true,
                total_files: 50,
                total_bytes: 1000 * 1024 * 1024, // 20 MB avg
                ..base
            }),
            (2, "same_disk_large")
        );
        // Row 8: cross-drive NVMe small files on 8+ vs 4 cores
        assert_eq!(choose_auto_workers_with_reason(&base), (8, "nvme_small"));
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext { cpu_cores: 4, ..base }),
            (2, "nvme_medium")
        );
        // Row 9: cross-drive NVMe medium files (256 KB .. < 1 MB avg)
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 1_000,
                total_bytes: 512 * 1024 * 1024, // 512 KB avg
                cpu_cores: 16,
                ..base
            }),
            (6, "nvme_medium")
        );
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 1_000,
                total_bytes: 512 * 1024 * 1024, // 512 KB avg
                cpu_cores: 8,
                ..base
            }),
            (4, "nvme_medium")
        );
        // Row 10: cross-drive NVMe larger files (1 MB .. < 128 MB avg)
        assert_eq!(
            choose_auto_workers_with_reason(&WorkerContext {
                total_files: 200,
                total_bytes: 1024 * 1024 * 1024, // ~5 MB avg
                cpu_cores: 16,
                ..base
            }),
            (4, "nvme_large")
        );
    }

    #[test]
    fn shard_args_match_sequential_flag_set() {
        let plain = shard_args("C:\\s", "C:\\d", false, false, false, 8);
        assert_eq!(plain[0], "C:\\s");
        assert_eq!(plain[1], "C:\\d");
        for f in ["/E", "/NP", "/R:0", "/W:0", "/BYTES", "/NJH", "/NJS", "/XJ", "/XJD", "/COPY:DAT"]
        {
            assert!(plain.iter().any(|a| a == f), "missing {f}");
        }
        assert!(plain.iter().any(|a| a == "/MT:8"));
        assert!(!plain.iter().any(|a| a == "/LEV:1"));
        assert!(!plain.iter().any(|a| a == "/MOVE"));

        let root = shard_args("C:\\s", "C:\\d", true, true, true, 4);
        assert!(root.iter().any(|a| a == "/LEV:1"));
        assert!(root.iter().any(|a| a == "/MOVE"));
        assert!(root.iter().any(|a| a == "/XO") && root.iter().any(|a| a == "/XN"));
    }

    #[test]
    fn retry_recovery_never_negative() {
        assert_eq!(recovered_from_retry(5, 2), 3);
        assert_eq!(recovered_from_retry(2, 5), 0);
        assert_eq!(recovered_from_retry(0, 0), 0);
    }
}
