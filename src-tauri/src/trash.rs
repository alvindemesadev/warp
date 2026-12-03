// Trash log for Move/Sync undo — 7-day JSON in %TEMP%\.warp-trash

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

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
    /// relative paths. Absent when no backup was made (e.g. sequential Sync).
    #[serde(default)]
    pub backup_dir: Option<String>,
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
            let ts_str = name
                .strip_prefix("warp-trash-")
                .and_then(|s| s.strip_suffix(".json").or_else(|| s.strip_suffix("-files")));
            if let Some(ts_str) = ts_str {
                if let Ok(ts) = ts_str.parse::<u64>() {
                    if now.saturating_sub(ts) > 7 * 24 * 3600 {
                        remove_trash_entry_and_backup(&path);
                    }
                }
            }
        }
    }
}

pub fn log_trash(mode: &str, src: &str, dst: &str, deleted: Vec<String>) {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    log_trash_at(ts, mode, src, dst, deleted, None);
}

/// Create the per-run directory that will hold copies of files a Sync deletes.
pub fn begin_sync_backup() -> (u64, PathBuf) {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let dir = trash_dir().join(format!("warp-trash-{}-files", ts));
    let _ = std::fs::create_dir_all(&dir);
    (ts, dir)
}

/// Copy one to-be-deleted file into the backup directory, preserving its path
/// relative to the sync destination. Returns the relative path for the log.
pub fn backup_file(backup_root: &Path, dest_root: &str, full_path: &str) -> Result<String, String> {
    let clean = crate::coordinator::clean_long_prefix(full_path);
    let root = crate::coordinator::clean_long_prefix(dest_root).trim_end_matches('\\').to_string();
    if !clean.to_lowercase().starts_with(&root.to_lowercase()) {
        return Err("file is outside the sync destination".into());
    }
    let rel = clean[root.len()..].trim_start_matches('\\').to_string();
    if rel.is_empty() || rel.starts_with("..") || rel.contains("..\\") {
        return Err("invalid relative path for backup".into());
    }
    let target = backup_root.join(&rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::copy(&clean, &target).map_err(|e| e.to_string())?;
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
    };
    let path = dir.join(format!("warp-trash-{}.json", ts));
    if let Ok(json) = serde_json::to_string_pretty(&entry) {
        let _ = std::fs::write(&path, json);
    }
    // Cap at 50 MB / 1000 entries: if dir >50MB, remove oldest
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<_> = rd
            .flatten()
            .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
            .collect();
        if files.len() > 1000 {
            files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            for f in files.iter().take(files.len() - 1000) {
                remove_trash_entry_and_backup(&f.path());
            }
        }
        let total: u64 = files.iter().map(|e| entry_total_bytes(&e.path())).sum();
        if total > 50 * 1024 * 1024 {
            files.sort_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            let mut to_remove = total - 50 * 1024 * 1024;
            for f in files {
                if to_remove == 0 {
                    break;
                }
                let p = f.path();
                let sz = entry_total_bytes(&p);
                remove_trash_entry_and_backup(&p);
                to_remove = to_remove.saturating_sub(sz);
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
    // Move: reverse with robocopy dst -> src /E /MOVE.
    // Sync: restore content from the per-run backup made before deletion.
    if entry.mode == "move" {
        let src = Path::new(&entry.src);
        let dst = Path::new(&entry.dst);
        // dst is effective dest (e.g., D:\Backup\Photos for "into", or D:\Archive for "merge"),
        // src is the original source folder (e.g., C:\Photos). Moving dst -> src reverses both modes.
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
        let _ = std::fs::remove_file(&path);
        return Ok(format!("Undid Move: {} -> {}", entry.dst, entry.src));
    } else if entry.mode == "sync" {
        return restore_sync(&entry, &path);
    }
    Err("Unknown mode".into())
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
        };
        let message = restore_sync(&entry, &log).unwrap();
        assert!(message.contains("restored 1"));
        assert_eq!(std::fs::read_to_string(dest.join("a.txt")).unwrap(), "A");
        assert!(!backup.exists());
        assert!(!log.exists());
        let _ = std::fs::remove_dir_all(&root);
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
        };
        let err = restore_sync(&entry, std::path::Path::new("unused.json")).unwrap_err();
        assert!(err.contains("no backup"));
    }
}
