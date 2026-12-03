// Shared IPC types — single source for progress/summary/path metadata.
// Extracted from lib.rs for Phase 1 (god-module split).
// Parity: field names must stay camelCase for the TS side in src/lib/types.ts.

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct WarpProgress {
    pub percentage: u32,
    pub current_file: String,
    pub speed: String,
    pub files_done: u32,
    pub files_total: u32,
    pub indeterminate: bool,
    pub bytes_per_sec: u64,
    pub bytes_done: u64,
    pub total_bytes: u64,
    /// Parallel engine only: live worker count (1 = sequential engine).
    #[serde(default)]
    pub active_workers: u32,
    #[serde(default)]
    pub shards_done: u32,
    #[serde(default)]
    pub shards_total: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct WarpSummary {
    pub total_files: u32,
    pub transferred: u32,
    pub skipped: u32,
    pub failed: u32,
    pub duration_ms: u64,
    pub bytes_transferred: u64,
    pub cancelled: bool,
    pub error_code: i32,
    pub error_message: String,
    pub verified: bool,
    pub verify_mismatches: u32,
    /// Parallel engine only: workers actually used (1 = sequential).
    #[serde(default)]
    pub workers_used: u32,
    /// Files recovered by the automatic retry pass.
    #[serde(default)]
    pub retried_ok: u32,
    /// How verification was performed: "structural" | "hash" | "" (none).
    #[serde(default)]
    pub verify_mode: String,
}

/// Result of the read-only Compare dry run.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CompareSummary {
    pub bytes: u64,
    pub files: u32,
    pub skipped: u32,
    pub extra: u32,
}

/// Bundled transfer parameters passed from `run_transfer` to engines.
#[derive(Clone, Debug)]
pub struct TransferRequest {
    pub source: String,
    pub destination: String,
    pub effective_dest: String,
    pub mode: String,
    pub conflict: String,
    pub throttle: u32,
    pub verify: bool,
    pub workers: Option<u8>,
    pub filter: Option<String>,
    pub verify_mode: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PathMeta {
    pub files: u64,
    pub bytes: u64,
    pub is_file: bool,
    pub drive: String,   // e.g. "C:" for cross-drive detection
    pub removable: bool, // true if the drive is a removable/USB drive
}
