// TransferControl — registry for every live robocopy child so cancel and
// window-close cleanup can reach them all. Extracted from lib.rs.
//
// Phase 3 (safe pause): SuspendThread/ResumeThread realtime-freeze removed.
// Pause is now a pure cooperative dispatch gate — active shards finish their
// current file, no new shards dispatch until resumed. Rationale: suspending a
// thread that holds the loader lock can deadlock the child; gate semantics are
// honest, testable, and already used by engine_native + parallel coordinator.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// Poison-safe generic mutex lock helper used across backend modules.
pub(crate) fn lock_unpoison<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Poison-safe map lock — a panic in another thread must not brick cancel.
pub(crate) fn lock_children(
    m: &Mutex<HashMap<u64, std::process::Child>>,
) -> std::sync::MutexGuard<'_, HashMap<u64, std::process::Child>> {
    lock_unpoison(m)
}

/// Tracks latest `get_path_info` scan generation per slot so superseded walks bail early.
#[derive(Default)]
pub struct ScanTokens {
    src: AtomicU64,
    dst: AtomicU64,
}

impl ScanTokens {
    pub fn bump(&self, slot: &str, scan_id: u64) -> &AtomicU64 {
        let target = if slot == "dest" { &self.dst } else { &self.src };
        target.store(scan_id, Ordering::Relaxed);
        target
    }
}

/// Shared transfer control: every live robocopy child (one for the sequential
/// engine, up to N for the parallel pool) registers here.
pub struct TransferControl {
    pub(crate) children: Mutex<HashMap<u64, std::process::Child>>,
    pub(crate) cancelled: AtomicBool,
    pub(crate) paused: AtomicBool,
}

impl Default for TransferControl {
    fn default() -> Self {
        Self {
            children: Mutex::new(HashMap::new()),
            cancelled: AtomicBool::new(false),
            paused: AtomicBool::new(false),
        }
    }
}

impl TransferControl {
    pub(crate) fn reset_job(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        // Drain any leftover children so a killed robocopy can never outlive its job.
        let mut children = lock_children(&self.children);
        for (_, mut child) in children.drain() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub(crate) fn register(&self, id: u64, child: std::process::Child) {
        #[cfg(windows)]
        {
            let _ = crate::platform::assign_to_job(&child);
        }
        lock_children(&self.children).insert(id, child);
    }

    /// Remove and return the child (ownership transfers back for `wait`).
    pub(crate) fn take(&self, id: u64) -> Option<std::process::Child> {
        lock_children(&self.children).remove(&id)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    /// Cooperative pause only — no thread suspension. Callers must honor
    /// `is_paused()` at dispatch boundaries and sleep ~80ms while paused.
    pub(crate) fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    /// Kill every live child and clear the registry. Marks the job cancelled
    /// so worker read-loops stop immediately. Used by cancel, and by window-
    /// destroy/app-exit handlers — no code path may orphan robocopy.
    pub(crate) fn kill_all(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut map = lock_children(&self.children);
        for (_, mut child) in map.drain() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Block cooperatively while paused (80ms slices). Returns false if cancelled.
    #[allow(dead_code)]
    pub(crate) fn wait_while_paused(&self) -> bool {
        while self.is_paused() && !self.is_cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        !self.is_cancelled()
    }
}
