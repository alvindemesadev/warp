// Progress helpers — SINGLE SOURCE for %/speed/emit math.
// Parity with TypeScript `src/lib/format.ts` — keep thresholds/rounding identical.
// Phase 2 (unified pipeline): both engine_seq and pool::Tracker consume these;
// no engine keeps its own inline copy of EWMA/emit constants.

use std::time::Instant;

/// Emit at most every 150ms unless percentage changed.
pub const EMIT_MIN_INTERVAL_MS: u128 = 150;
/// EWMA window for live speed.
pub const SPEED_WINDOW_MS: u128 = 400;
/// EWMA weights: 0.7 old + 0.3 new.
pub const EWMA_OLD: f64 = 0.7;
pub const EWMA_NEW: f64 = 0.3;
/// Files >= this defer to per-file % lines in sequential mode.
pub const LARGE_THRESHOLD: u64 = 10 * 1024 * 1024;

/// `0..99` clamp, never 100 mid-transfer.
pub fn overall_pct(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    ((done as f64 / total as f64) * 100.0).clamp(0.0, 99.0) as u32
}

/// Keep in sync with `src/lib/format.ts` — same thresholds, same `toFixed`.
pub fn fmt_speed(bps: u64) -> String {
    if bps >= 1_073_741_824 {
        format!("{:.1} GB/s", bps as f64 / 1_073_741_824.0)
    } else if bps >= 1_048_576 {
        format!("{:.0} MB/s", bps as f64 / 1_048_576.0)
    } else if bps >= 1_024 {
        format!("{:.0} KB/s", bps as f64 / 1_024.0)
    } else {
        format!("{} B/s", bps)
    }
}

/// Parity with `src/lib/format.ts` — `fmtBytes`.
pub fn fmt_bytes_pretty(b: u64) -> String {
    if b >= 1_073_741_824 {
        format!("{:.1} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1_024 {
        format!("{:.0} KB", b as f64 / 1_024.0)
    } else {
        format!("{} B", b)
    }
}

/// `N MB/s` -> `/IPG` ms. `None` = unlimited.
pub fn ipg_for_throttle(mb_per_sec: u32) -> Option<u64> {
    if mb_per_sec == 0 {
        None
    } else {
        Some(((62.5 / mb_per_sec as f64).round() as u64).max(1))
    }
}

/// EWMA speed accumulator shared by seq + parallel engines.
#[derive(Debug, Clone)]
pub struct SpeedEwma {
    pub last_bps: u64,
    pub last_speed_str: String,
    pub window_bytes: u64,
    pub window_start: Instant,
}

impl SpeedEwma {
    pub fn new() -> Self {
        Self {
            last_bps: 0,
            last_speed_str: String::new(),
            window_bytes: 0,
            window_start: Instant::now(),
        }
    }

    /// Feed `n` bytes observed at `now`. Returns Some(new bps) when the window closed.
    pub fn note_bytes(&mut self, n: u64, now: Instant) -> Option<u64> {
        self.window_bytes = self.window_bytes.saturating_add(n);
        let window_ms = now.saturating_duration_since(self.window_start).as_millis();
        if window_ms >= SPEED_WINDOW_MS {
            let instant_bps = (self.window_bytes as f64 / window_ms as f64 * 1000.0) as u64;
            if instant_bps > 0 {
                self.last_bps = if self.last_bps == 0 {
                    instant_bps
                } else {
                    (self.last_bps as f64 * EWMA_OLD + instant_bps as f64 * EWMA_NEW) as u64
                };
                self.last_speed_str = fmt_speed(self.last_bps);
            }
            self.window_bytes = 0;
            self.window_start = now;
            return Some(self.last_bps);
        }
        None
    }

    pub fn bps(&self) -> u64 {
        self.last_bps
    }

    pub fn speed_str(&self) -> &str {
        &self.last_speed_str
    }
}

impl Default for SpeedEwma {
    fn default() -> Self {
        Self::new()
    }
}

/// Emit throttle shared by seq + parallel engines.
#[derive(Debug, Clone)]
pub struct EmitThrottle {
    pub last_emitted_pct: u32,
    pub last_emit_time: Instant,
}

impl EmitThrottle {
    pub fn new() -> Self {
        Self { last_emitted_pct: u32::MAX, last_emit_time: Instant::now() }
    }

    /// Sequential default starts at 0 (first 0% suppressed); parallel forces first emit.
    pub fn new_seq() -> Self {
        Self { last_emitted_pct: 0, last_emit_time: Instant::now() }
    }

    pub fn should_emit(&mut self, pct: u32, now: Instant) -> bool {
        if pct != self.last_emitted_pct
            || now.saturating_duration_since(self.last_emit_time).as_millis()
                >= EMIT_MIN_INTERVAL_MS
        {
            self.last_emitted_pct = pct;
            self.last_emit_time = now;
            true
        } else {
            false
        }
    }
}

impl Default for EmitThrottle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pct_never_hits_100_mid_transfer() {
        assert_eq!(overall_pct(99, 100), 99);
        assert_eq!(overall_pct(100, 100), 99);
        assert_eq!(overall_pct(0, 0), 0);
    }

    #[test]
    fn ewma_converges_toward_instant() {
        let mut e = SpeedEwma::new();
        let t0 = Instant::now();
        // Force window close by backdating start
        e.window_start = t0 - std::time::Duration::from_millis(500);
        e.note_bytes(1_000_000, t0);
        let first = e.bps();
        assert!(first > 0);
        let t1 = t0 + std::time::Duration::from_millis(500);
        e.window_start = t1 - std::time::Duration::from_millis(500);
        e.note_bytes(1_000_000, t1);
        assert!(e.bps() > 0);
    }

    #[test]
    fn emit_throttle_suppresses_duplicates() {
        let mut th = EmitThrottle::new_seq();
        let now = Instant::now();
        assert!(th.should_emit(10, now));
        assert!(!th.should_emit(10, now));
        assert!(th.should_emit(11, now));
    }
}
