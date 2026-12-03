// Filesystem walk + empty-dir cleanup. Extracted from lib.rs.
// Windows uses FindFirstFileExW via platform::walk_dir_impl; other OSes use read_dir.

use crate::logging::{hash_path, log_json};
use crate::preflight::to_long_path;

#[cfg(windows)]
pub(crate) fn walk_dir(dir: &str, count: &mut u64, bytes: &mut u64) {
    crate::platform::walk_dir_impl(dir, count, bytes, &to_long_path(dir).replace('/', "\\"));
}

#[cfg(not(windows))]
pub(crate) fn walk_dir(dir: &str, count: &mut u64, bytes: &mut u64) {
    let mut stack = vec![std::path::PathBuf::from(to_long_path(dir))];
    while let Some(current) = stack.pop() {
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
                        *count += 1;
                        *bytes += m.len();
                    }
                }
            }
        }
    }
}

/// (bytes, files) under `dir` — shared with the shard partitioner.
pub fn dir_stats(dir: &str) -> (u64, u64) {
    let mut count = 0u64;
    let mut bytes = 0u64;
    walk_dir(dir, &mut count, &mut bytes);
    (bytes, count)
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
