// Structured JSON logging to %TEMP%\warp.log — extracted from lib.rs.
// Single source for hash_path/log_json/log_event so engines share rotation logic.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

struct LogState {
    writer: Option<BufWriter<File>>,
    bytes_written: u64,
}

static LOG_STATE: OnceLock<Mutex<LogState>> = OnceLock::new();

fn log_state() -> &'static Mutex<LogState> {
    LOG_STATE.get_or_init(|| Mutex::new(LogState { writer: None, bytes_written: 0 }))
}

pub(crate) fn hash_path(p: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(p.as_bytes());
    let result = hasher.finalize();
    format!("{:02x}{:02x}{:02x}{:02x}", result[0], result[1], result[2], result[3])
}

pub(crate) fn log_json(level: &str, event: &str, fields: serde_json::Value) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut obj = serde_json::json!({
        "ts": ts,
        "level": level,
        "event": event,
    });
    if let serde_json::Value::Object(map) = &mut obj {
        if let serde_json::Value::Object(extra) = fields {
            for (k, v) in extra {
                map.insert(k, v);
            }
        }
    }
    let line = format!("{obj}\n");

    let mut state = log_state().lock().unwrap_or_else(|e| e.into_inner());
    let path = std::env::temp_dir().join("warp.log");

    if state.writer.is_none() {
        let initial_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if let Ok(f) = OpenOptions::new().create(true).append(true).open(&path) {
            state.writer = Some(BufWriter::new(f));
            state.bytes_written = initial_len;
        }
    }

    if state.bytes_written >= MAX_LOG_BYTES {
        if let Some(mut w) = state.writer.take() {
            let _ = w.flush();
        }
        let rotated = std::env::temp_dir().join("warp.log.1");
        let _ = std::fs::remove_file(&rotated);
        let _ = std::fs::rename(&path, &rotated);
        if let Ok(f) = OpenOptions::new().create(true).append(true).open(&path) {
            state.writer = Some(BufWriter::new(f));
            state.bytes_written = 0;
        }
    }

    if let Some(w) = state.writer.as_mut() {
        if w.write_all(line.as_bytes()).is_ok() {
            let _ = w.flush();
            state.bytes_written = state.bytes_written.saturating_add(line.len() as u64);
        } else {
            state.writer = None;
        }
    }
}

pub(crate) fn log_event(msg: &str) {
    log_json("info", "event", serde_json::json!({ "msg": msg }));
}
