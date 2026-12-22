// Filesystem walk + empty-dir cleanup. Extracted from lib.rs.
// Windows uses FindFirstFileExW via platform::walk_dir_impl; other OSes use read_dir.

use std::sync::atomic::AtomicU64;

use crate::logging::{hash_path, log_json};
use crate::preflight::to_long_path;

/// Single-pass source scan summary eliminating duplicate walks before transfer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScanStats {
    pub bytes: u64,
    pub files: u64,
    pub max_file_size: u64,
}

#[cfg(windows)]
pub(crate) fn walk_dir_full(dir: &str, cancel_token: Option<(&AtomicU64, u64)>) -> ScanStats {
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut max_file_size = 0u64;
    let long = to_long_path(dir).replace('/', "\\");
    crate::platform::walk_dir_impl(
        dir,
        &mut count,
        &mut bytes,
        &long,
        Some(&mut max_file_size),
        cancel_token,
    );
    ScanStats { bytes, files: count, max_file_size }
}

#[cfg(not(windows))]
pub(crate) fn walk_dir_full(dir: &str, cancel_token: Option<(&AtomicU64, u64)>) -> ScanStats {
    use std::sync::atomic::Ordering;
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut max_file_size = 0u64;
    let mut stack = vec![std::path::PathBuf::from(to_long_path(dir))];
    while let Some(current) = stack.pop() {
        if let Some((tok, expected)) = cancel_token {
            if tok.load(Ordering::Relaxed) != expected {
                break;
            }
        }
        let rd = match std::fs::read_dir(&current) {
            Ok(rd) => rd,
            Err(e) => {
                log_json(
                    "warn",
                    "walk_dir",
                    serde_json::json!({ "path_hash": hash_path(&current.display().to_string()), "error": e.to_string() }),
                );
                continue;
            }
        };
        for entry in rd.flatten() {
            if let Ok(ft) = entry.file_type() {
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    stack.push(entry.path());
                } else if ft.is_file() {
                    if let Ok(m) = entry.metadata() {
                        count += 1;
                        bytes += m.len();
                        if m.len() > max_file_size {
                            max_file_size = m.len();
                        }
                    }
                }
            }
        }
    }
    ScanStats { bytes, files: count, max_file_size }
}

#[allow(dead_code)]
pub(crate) fn walk_dir(dir: &str, count: &mut u64, bytes: &mut u64) {
    let stats = walk_dir_full(dir, None);
    *count += stats.files;
    *bytes += stats.bytes;
}

/// (bytes, files) under `dir` — shared with the shard partitioner and bench.
pub fn dir_stats(dir: &str) -> (u64, u64) {
    let stats = walk_dir_full(dir, None);
    (stats.bytes, stats.files)
}

/// Recursively remove empty directories starting from `dir`, bottom-up.
pub(crate) fn remove_empty_dirs(dir: &std::path::Path) -> bool {
    let dir_str = dir.to_string_lossy().to_string();
    let long = std::path::PathBuf::from(to_long_path(&dir_str));
    let dir = long.as_path();
    if !dir.is_dir() {
        return false;
    }

    let mut is_empty = true;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !remove_empty_dirs(&path) {
                    is_empty = false;
                }
            } else {
                is_empty = false;
            }
        }
    } else {
        log_json(
            "warn",
            "remove_empty_dirs",
            serde_json::json!({ "path_hash": hash_path(&dir.display().to_string()) }),
        );
        return false;
    }

    if is_empty {
        std::fs::remove_dir(dir).is_ok()
    } else {
        false
    }
}
