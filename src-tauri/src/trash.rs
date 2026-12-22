// Trash log for Move/Sync undo — 7-day JSON in %TEMP%\.warp-trash

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::preflight::{strip_relative_within, to_long_path};

static LAST_TRASH_TS: AtomicU64 = AtomicU64::new(0);

/// Strictly increasing millisecond timestamp so concurrent/back-to-back Sync
/// runs within the same second never collide on the same backup directory.
fn next_trash_id() -> u64 {
    let now_ms =
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut prev = LAST_TRASH_TS.load(Ordering::Relaxed);
    loop {
        let next = now_ms.max(prev.saturating_add(1));
        match LAST_TRASH_TS.compare_exchange_weak(prev, next, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => return next,
            Err(actual) => prev = actual,
        }
    }
}

/// Convert either a legacy second timestamp or a new millisecond timestamp to seconds.
fn ts_to_secs(ts: u64) -> u64 {
    if ts >= 10_000_000_000 {
        ts / 1000
    } else {
        ts
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct TrashEntry {
    pub ts: u64,
    pub mode: String,
    pub src: String,
    pub dst: String,
    /// Relative paths of files deleted by a Sync. Empty for Move.
    #[serde(default)]
    pub deleted: Vec<String>,
    /// Directory holding copies of deleted Sync files, keyed by the same
    /// relative paths. Absent when no backup was made.
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// For Move: true if destination already contained entries before the move.
    /// When true, Undo only moves back the exact files listed in `moved_files`.
    #[serde(default)]
    pub dest_had_files: bool,
    /// For Move into a non-empty destination: relative paths of moved files.
    #[serde(default)]
    pub moved_files: Vec<String>,
}

/// True if `path` exists as a directory and contains at least one entry.
pub fn dir_has_entries(path: &str) -> bool {
    let long = to_long_path(path);
    std::fs::read_dir(&long).map(|mut rd| rd.next().is_some()).unwrap_or(false)
}

/// Collect relative paths of all regular files under `root` (skipping symlinks).
pub fn collect_relative_files(root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let long = to_long_path(root);
    let mut stack = vec![PathBuf::from(&long)];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else { continue };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = entry.path();
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() {
                if let Some(rel) = strip_relative_within(&p.to_string_lossy(), root) {
                    out.push(rel);
                }
            }
        }
    }
    out
}

fn trash_dir() -> PathBuf {
    std::env::temp_dir().join(".warp-trash")
}

fn remove_trash_entry_and_backup(path: &Path) {
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(path);
        return;
    }
    if let Ok(content) = std::fs::read_to_string(path) {
        if let Ok(entry) = serde_json::from_str::<TrashEntry>(&content) {
            if let Some(backup) = entry.backup_dir {
                let _ = std::fs::remove_dir_all(backup);
            }
        }
    }
    let _ = std::fs::remove_file(path);
}

pub fn prune_old() {
    let dir = trash_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    for entry in rd.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = modified.duration_since(UNIX_EPOCH) {
                    let secs = now.saturating_sub(age.as_secs());
                    if secs > 7 * 24 * 3600 {
                        remove_trash_entry_and_backup(&path);
                        continue;
                    }
                }
            }
        }
        // Also prune by filename timestamp if metadata fails
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let stem = name
                .strip_prefix("warp-trash-")
                .and_then(|s| s.strip_suffix(".json").or_else(|| s.strip_suffix("-files")));
            if let Some(ts_str) = stem.and_then(|s| s.split('-').next()) {
                if let Ok(ts) = ts_str.parse::<u64>() {
                    if now.saturating_sub(ts_to_secs(ts)) > 7 * 24 * 3600 {
                        remove_trash_entry_and_backup(&path);
                    }
                }
            }
        }
    }
}

/// Log a Move operation, recording whether the destination already held files
/// so Undo never moves unrelated pre-existing files back to the source.
pub fn log_move_trash(src: &str, dst: &str, dest_had_files: bool, moved_files: Vec<String>) {
    let ts = next_trash_id();
    let dir = trash_dir();
    let _ = std::fs::create_dir_all(&dir);
    prune_old();
    let entry = TrashEntry {
        ts,
        mode: "move".to_string(),
        src: src.to_string(),
        dst: dst.to_string(),
        deleted: vec![],
        backup_dir: None,
        dest_had_files,
        moved_files,
    };
    let path = dir.join(format!("warp-trash-{}-{}.json", ts, std::process::id()));
    if let Ok(json) = serde_json::to_string_pretty(&entry) {
        let _ = std::fs::write(&path, json);
    }
    enforce_caps(&path);
}

/// Create the per-run directory that will hold copies of files a Sync deletes.
pub fn begin_sync_backup() -> (u64, PathBuf) {
    let ts = next_trash_id();
    let dir = trash_dir().join(format!("warp-trash-{}-{}-files", ts, std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    (ts, dir)
}

/// Copy one to-be-deleted file into the backup directory, preserving its path
/// relative to the sync destination. Returns the relative path for the log.
pub fn backup_file(backup_root: &Path, dest_root: &str, full_path: &str) -> Result<String, String> {
    let rel = strip_relative_within(full_path, dest_root)
        .ok_or_else(|| "file is outside the sync destination".to_string())?;
    if rel.starts_with("..") || rel.contains("..\\") {
        return Err("invalid relative path for backup".into());
    }
    let target = backup_root.join(&rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(to_long_path(&parent.to_string_lossy()))
            .map_err(|e| e.to_string())?;
    }
    std::fs::copy(to_long_path(full_path), to_long_path(&target.to_string_lossy()))
        .map_err(|e| e.to_string())?;
    Ok(rel)
}

fn dir_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else { continue };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                if let Ok(m) = entry.metadata() {
                    total = total.saturating_add(m.len());
                }
            }
        }
    }
    total
}

fn entry_total_bytes(json_path: &Path) -> u64 {
    let mut bytes = json_path.metadata().map(|m| m.len()).unwrap_or(0);
    if let Ok(content) = std::fs::read_to_string(json_path) {
        if let Ok(entry) = serde_json::from_str::<TrashEntry>(&content) {
            if let Some(backup) = entry.backup_dir {
                bytes = bytes.saturating_add(dir_bytes(Path::new(&backup)));
            }
        }
    }
    bytes
}

pub fn log_trash_at(
    ts: u64,
    mode: &str,
    src: &str,
    dst: &str,
    deleted: Vec<String>,
    backup_dir: Option<&Path>,
) {
    if deleted.is_empty() && mode != "move" {
        return;
    }
    let dir = trash_dir();
    let _ = std::fs::create_dir_all(&dir);
    prune_old();
    let entry = TrashEntry {
        ts,
        mode: mode.to_string(),
        src: src.to_string(),
        dst: dst.to_string(),
        deleted,
        backup_dir: backup_dir.map(|p| p.to_string_lossy().to_string()),
        dest_had_files: false,
        moved_files: vec![],
    };
    let path = dir.join(format!("warp-trash-{}-{}.json", ts, std::process::id()));
    if let Ok(json) = serde_json::to_string_pretty(&entry) {
        let _ = std::fs::write(&path, json);
    }
    enforce_caps(&path);
}

/// Cap old trash entries at 50 MB / 1000 entries without deleting `keep_path`
/// (the entry that was just written).
fn enforce_caps(keep_path: &Path) {
    let dir = trash_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<_> = rd
            .flatten()
            .filter(|e| {
                let p = e.path();
                p.extension().map(|x| x == "json").unwrap_or(false) && p != keep_path
            })
            .collect();
        if files.len() >= 1000 {
            files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            let remove_n = files.len() - 999;
            for f in files.drain(..remove_n) {
                remove_trash_entry_and_backup(&f.path());
            }
        }
        let keep_bytes = entry_total_bytes(keep_path);
        let mut total: u64 = keep_bytes
            .saturating_add(files.iter().map(|e| entry_total_bytes(&e.path())).sum::<u64>());
        if total > 50 * 1024 * 1024 {
            files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            for f in files {
                if total <= 50 * 1024 * 1024 {
                    break;
                }
                let p = f.path();
                let sz = entry_total_bytes(&p);
                remove_trash_entry_and_backup(&p);
                total = total.saturating_sub(sz);
            }
        }
    }
}

pub fn latest_trash() -> Option<(PathBuf, TrashEntry)> {
    let dir = trash_dir();
    let rd = std::fs::read_dir(&dir).ok()?;
    let mut latest: Option<(PathBuf, TrashEntry, u64)> = None;
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().map(|x| x != "json").unwrap_or(true) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else { continue };
        let Ok(entry) = serde_json::from_str::<TrashEntry>(&content) else { continue };
        let ts = entry.ts;
        if latest.as_ref().map(|(_, _, old_ts)| ts > *old_ts).unwrap_or(true) {
            latest = Some((path, entry, ts));
        }
    }
    latest.map(|(p, e, _)| (p, e))
}

pub fn undo_last() -> Result<String, String> {
    let Some((path, entry)) = latest_trash() else {
        return Err("No undo history — no Move/Sync in the last 7 days".into());
    };
    // Move: reverse only tracked files if destination already had files (merge /
    // non-empty into), otherwise reverse the entire folder with robocopy.
    // Sync: restore content from the per-run backup made before deletion.
    if entry.mode == "move" {
        return restore_move(&entry, &path);
    } else if entry.mode == "sync" {
        return restore_sync(&entry, &path);
    }
    Err("Unknown mode".into())
}

fn restore_move(entry: &TrashEntry, log_path: &Path) -> Result<String, String> {
    let src = Path::new(&entry.src);
    let dst = Path::new(&entry.dst);
    if entry.dest_had_files {
        if entry.moved_files.is_empty() {
            return Err(
                "Cannot safely undo this Merge move — destination already contained unrelated files"
                    .into(),
            );
        }
        let mut restored = 0usize;
        for rel in &entry.moved_files {
            if rel.is_empty() || rel.starts_with("..") || rel.contains("..\\") {
                continue;
            }
            let from = to_long_path(&dst.join(rel).to_string_lossy());
            let to = to_long_path(&src.join(rel).to_string_lossy());
            if !Path::new(&from).exists() {
                continue;
            }
            if let Some(parent) = Path::new(&to).parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if std::fs::rename(&from, &to).is_err() {
                std::fs::copy(&from, &to).map_err(|e| format!("Could not restore {rel}: {e}"))?;
                std::fs::remove_file(&from).map_err(|e| format!("Could not remove {rel}: {e}"))?;
            }
            restored += 1;
        }
        let _ = std::fs::remove_file(log_path);
        return Ok(format!("Undid Move: restored {restored} file(s) to {}", entry.src));
    }

    let mut cmd = crate::robocopy_cmd();
    let out = cmd
        .args([
            dst.to_string_lossy().to_string(),
            src.to_string_lossy().to_string(),
            "/E".into(),
            "/MOVE".into(),
            "/R:3".into(),
            "/W:5".into(),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let code = out.status.code().unwrap_or(-1);
    if code >= 8 {
        return Err(format!("Undo failed (robocopy exit {})", code));
    }
    let _ = std::fs::remove_file(log_path);
    Ok(format!("Undid Move: {} -> {}", entry.dst, entry.src))
}

fn restore_sync(entry: &TrashEntry, log_path: &Path) -> Result<String, String> {
    let backup = entry.backup_dir.as_ref().ok_or_else(|| {
        "This Sync has no backup — only parallel Sync jobs with a backup can be undone".to_string()
    })?;
    let backup_root = Path::new(backup);
    let dest_root = Path::new(&entry.dst);
    if !backup_root.is_dir() {
        return Err("Sync backup files are missing — nothing to restore".into());
    }
    let mut restored = 0usize;
    for rel in &entry.deleted {
        let from = backup_root.join(rel);
        let to = dest_root.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&from, &to).map_err(|e| format!("Could not restore {rel}: {e}"))?;
        restored += 1;
    }
    let _ = std::fs::remove_dir_all(backup_root);
    let _ = std::fs::remove_file(log_path);
    Ok(format!("Undid Sync: restored {restored} deleted file(s)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "warp-trash-test-{}-{}-{}",
            std::process::id(),
            name,
            std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let _ = std::fs::create_dir_all(&p);
        p
    }

    #[test]
    fn backup_file_preserves_relative_path_and_rejects_outside_files() {
        let root = temp("backup");
        let dest = root.join("dest");
        let backup = root.join("backup");
        std::fs::create_dir_all(dest.join("sub")).unwrap();
        std::fs::create_dir_all(&backup).unwrap();
        let file = dest.join("sub\\note.txt");
        std::fs::write(&file, "hello").unwrap();

        let rel = backup_file(&backup, dest.to_str().unwrap(), file.to_str().unwrap()).unwrap();
        assert_eq!(rel, "sub\\note.txt");
        assert_eq!(std::fs::read_to_string(backup.join(&rel)).unwrap(), "hello");

        let outside = root.join("elsewhere.txt");
        std::fs::write(&outside, "no").unwrap();
        assert!(backup_file(&backup, dest.to_str().unwrap(), outside.to_str().unwrap()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_sync_puts_files_back_and_clears_the_backup() {
        let root = temp("restore");
        let dest = root.join("dest");
        let backup = root.join("backup");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("a.txt"), "A").unwrap();
        let log = root.join("entry.json");
        std::fs::write(&log, "{}").unwrap();

        let entry = TrashEntry {
            ts: 1,
            mode: "sync".into(),
            src: root.join("src").to_string_lossy().to_string(),
            dst: dest.to_string_lossy().to_string(),
            deleted: vec!["a.txt".into()],
            backup_dir: Some(backup.to_string_lossy().to_string()),
            dest_had_files: false,
            moved_files: vec![],
        };
        let message = restore_sync(&entry, &log).unwrap();
        assert!(message.contains("restored 1"));
        assert_eq!(std::fs::read_to_string(dest.join("a.txt")).unwrap(), "A");
        assert!(!backup.exists());
        assert!(!log.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_move_into_nonempty_dest_preserves_unrelated_files() {
        let root = temp("restore-move");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(dst.join("moved.txt"), "M").unwrap();
        std::fs::write(dst.join("existing.txt"), "KEEP").unwrap();
        let log = root.join("entry.json");
        std::fs::write(&log, "{}").unwrap();

        let entry = TrashEntry {
            ts: 2,
            mode: "move".into(),
            src: src.to_string_lossy().to_string(),
            dst: dst.to_string_lossy().to_string(),
            deleted: vec![],
            backup_dir: None,
            dest_had_files: true,
            moved_files: vec!["moved.txt".into()],
        };
        let message = restore_move(&entry, &log).unwrap();
        assert!(message.contains("restored 1"));
        assert_eq!(std::fs::read_to_string(src.join("moved.txt")).unwrap(), "M");
        assert!(!dst.join("moved.txt").exists());
        assert_eq!(std::fs::read_to_string(dst.join("existing.txt")).unwrap(), "KEEP");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn next_trash_id_is_strictly_increasing() {
        let a = next_trash_id();
        let b = next_trash_id();
        assert!(b > a);
    }

    #[test]
    fn sync_without_backup_reports_a_clear_error() {
        let entry = TrashEntry {
            ts: 1,
            mode: "sync".into(),
            src: "C:\\src".into(),
            dst: "D:\\dst".into(),
            deleted: vec!["a.txt".into()],
            backup_dir: None,
            dest_had_files: false,
            moved_files: vec![],
        };
        let err = restore_sync(&entry, std::path::Path::new("unused.json")).unwrap_err();
        assert!(err.contains("no backup"));
    }
}
