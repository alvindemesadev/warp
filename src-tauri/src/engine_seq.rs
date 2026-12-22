use std::io::{BufRead, BufReader};
use std::time::Instant;
use tauri::{Emitter, Window};

use crate::parser::{parse_line, RoboLine};
use crate::pool::Tracker;
use crate::preflight::{ensure_free_space, is_path_on_usb};
use crate::progress::ipg_for_throttle;
use crate::{robocopy_cmd, TransferControl, TransferRequest, WarpSummary, SEQ_CHILD_ID};

pub fn parse_filter(filter: Option<&str>) -> Vec<String> {
    let Some(s) = filter else { return vec![] };
    let mut out = Vec::new();
    for part in s.split([';', ',', ' ']) {
        let t = part.trim();
        if t.is_empty() || t.len() > 100 || t.contains("..") || t.contains('\\') {
            continue;
        }
        out.push(t.to_string());
        if out.len() >= 20 {
            break;
        }
    }
    out
}

pub fn scan(source: &str, destination: &str, mode: &str) -> (u64, u32) {
    let is_sync = mode == "sync";
    let mut args = vec![
        crate::preflight::to_long_path(source),
        crate::preflight::to_long_path(destination),
        "/L".to_string(),
        "/E".to_string(),
        "/BYTES".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
        "/NP".to_string(),
    ];
    if is_sync {
        args.push("/MIR".to_string());
    }
    let mut child = match robocopy_cmd().args(&args).spawn() {
        Ok(c) => c,
        Err(_) => return (0, 0),
    };

    let mut total_bytes = 0u64;
    let mut total_files = 0u32;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().flatten() {
            match parse_line(&line) {
                RoboLine::FileHeader { size, is_error: false, .. } => {
                    total_bytes += size;
                    total_files += 1;
                }
                RoboLine::Extra { size, .. } if is_sync => {
                    total_bytes = total_bytes.saturating_add(size);
                    total_files += 1;
                }
                _ => {}
            }
        }
    }
    let _ = child.wait();
    (total_bytes, total_files)
}

/// Dry-run comparison: how many files would be copied / skipped / deleted.
/// No filesystem changes — this is the backend for the UI's Compare button.
pub fn compare(
    source: &str,
    effective_dest: &str,
    mode: &str,
    filter: Option<&str>,
) -> crate::CompareSummary {
    let mut args = vec![
        crate::preflight::to_long_path(source),
        crate::preflight::to_long_path(effective_dest),
        "/L".into(),
        "/E".into(),
        "/BYTES".into(),
        "/NJH".into(),
        "/NJS".into(),
        "/NP".into(),
    ];
    if mode == "sync" {
        args.push("/MIR".into());
    }
    for pat in parse_filter(filter) {
        args.push("/XF".into());
        args.push(pat.clone());
        args.push("/XD".into());
        args.push(pat);
    }
    let mut child = match robocopy_cmd().args(&args).spawn() {
        Ok(c) => c,
        Err(_) => return crate::CompareSummary { bytes: 0, files: 0, skipped: 0, extra: 0 },
    };
    let mut bytes = 0u64;
    let mut files = 0u32;
    let mut skipped = 0u32;
    let mut extra = 0u32;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().flatten() {
            match parse_line(&line) {
                RoboLine::FileHeader { size, is_same, is_error, .. } if !is_error => {
                    if is_same {
                        skipped += 1;
                    } else {
                        bytes += size;
                        files += 1;
                    }
                }
                RoboLine::Extra { .. } if mode == "sync" => extra += 1,
                _ => {}
            }
        }
    }
    let _ = child.wait();
    crate::CompareSummary { bytes, files, skipped, extra }
}

/// The sequential transfer pipeline (scan -> copy -> verify). Runs on the
/// blocking thread pool via `spawn_blocking`.
pub fn warp_file_op_sync(
    window: Window,
    control: &TransferControl,
    req: &TransferRequest,
    quick_bytes: u64,
    quick_files: u32,
) -> Result<WarpSummary, String> {
    let (total_bytes, total_files_scan) = if req.mode == "sync" {
        scan(&req.source, &req.effective_dest, &req.mode)
    } else {
        (quick_bytes, quick_files)
    };
    let indeterminate = total_bytes == 0;

    ensure_free_space(&req.destination, &req.effective_dest, total_bytes)?;

    let mut args = vec![req.source.clone(), req.effective_dest.clone()];

    match req.mode.as_str() {
        "move" => args.push("/MOVE".to_string()),
        "sync" => args.push("/MIR".to_string()),
        _ => {}
    }

    if req.conflict == "skip" {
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
        "/XJ".to_string(),
        "/XJD".to_string(),
        "/COPY:DAT".to_string(),
    ]);

    for pat in parse_filter(req.filter.as_deref()) {
        args.push("/XF".to_string());
        args.push(pat.clone());
        args.push("/XD".to_string());
        args.push(pat);
    }

    let is_usb_source = is_path_on_usb(&req.source);
    let is_usb_dest = is_path_on_usb(&req.effective_dest);
    let is_usb = is_usb_source || is_usb_dest;
    let is_large = total_bytes > 256 * 1024 * 1024;

    if let Some(ipg) = ipg_for_throttle(req.throttle) {
        if req.throttle >= 25 {
            let per_thread_ipg = (ipg / 2).max(1);
            args.push(format!("/IPG:{}", per_thread_ipg));
            args.push("/MT:4".to_string());
        } else {
            args.push(format!("/IPG:{ipg}"));
        }
        if is_large && req.throttle < 25 {
            args.push("/Z".to_string());
        }
    } else if is_usb {
        args.push("/MT:4".to_string());
        args.push("/Z".to_string());
    } else if is_large {
        let mt = match req.workers {
            Some(w) if w >= 8 => 128,
            Some(w) if w >= 4 => 64,
            Some(w) if w >= 2 => 32,
            _ => 32,
        };
        args.push(format!("/MT:{}", mt));
        args.push("/J".to_string());
    } else {
        let mt = match req.workers {
            Some(w) if w >= 8 => 128,
            Some(w) if w >= 4 => 64,
            Some(w) if w >= 2 => 32,
            _ => 64,
        };
        args.push(format!("/MT:{}", mt));
    }

    // Sequential Sync uses /MIR, so back up every destination-only file before
    // robocopy can delete it. A backup failure aborts the job before any delete.
    if req.mode == "sync" {
        let extras = crate::coordinator::collect_extra_files(
            &req.source,
            &req.effective_dest,
            req.filter.as_deref(),
        );
        if !extras.is_empty() {
            let (ts, root) = crate::trash::begin_sync_backup();
            let mut rels = Vec::new();
            for entry in &extras {
                match crate::trash::backup_file(&root, &req.effective_dest, &entry.full_path) {
                    Ok(rel) => rels.push(rel),
                    Err(e) => {
                        return Err(format!(
                            "Cannot safely run Sync: backup failed for {}: {e}",
                            entry.name
                        ));
                    }
                }
            }
            crate::trash::log_trash_at(
                ts,
                "sync",
                &req.source,
                &req.effective_dest,
                rels,
                Some(&root),
            );
        }
    }

    // For Move into an already-populated destination (e.g. merge mode), record
    // the exact source relative paths before moving so Undo never moves
    // unrelated pre-existing files out of the destination.
    let dest_had_files = req.mode == "move" && crate::trash::dir_has_entries(&req.effective_dest);
    let move_candidates =
        if dest_had_files { crate::trash::collect_relative_files(&req.source) } else { vec![] };

    let mut child =
        robocopy_cmd().args(&args).spawn().map_err(|e| format!("Failed to start robocopy: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    control.register(SEQ_CHILD_ID, child);

    if let Some(stderr) = stderr {
        let win2 = window.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().flatten() {
                let t = line.trim().to_string();
                if !t.is_empty() {
                    let _ = win2.emit("warp-error", t.clone());
                    crate::log_event(&format!("robocopy stderr: {}", t));
                }
            }
        });
    }

    let start = Instant::now();
    let mut tracker = Tracker::new(total_bytes, total_files_scan, indeterminate, true);
    tracker.emit = crate::progress::EmitThrottle::new_seq();

    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines().flatten() {
            if control.is_cancelled() {
                break;
            }
            let parsed = parse_line(&line);
            if let RoboLine::FileHeader { is_error: true, ref name, .. } = parsed {
                let _ = window.emit("warp-error", name.clone());
            }
            if let Some(mut p) = tracker.ingest(&parsed, Instant::now()) {
                p.active_workers = 1;
                let _ = window.emit("warp-progress", p);
            }
        }
    }

    tracker.finalize_pending();

    let (code, was_terminated_without_code) = match control.take(SEQ_CHILD_ID) {
        Some(ref mut child) => match child.wait() {
            Ok(status) => match status.code() {
                Some(v) => (v, false),
                None => (-1, true),
            },
            Err(_) => (-1, true),
        },
        None => (0, false),
    };

    let is_cancelled = control.is_cancelled();
    let mut summary = WarpSummary {
        total_files: tracker.files_seen,
        transferred: tracker.transferred,
        skipped: tracker.skipped,
        failed: tracker.failed,
        duration_ms: start.elapsed().as_millis() as u64,
        bytes_transferred: tracker.bytes_done,
        cancelled: is_cancelled,
        error_code: code,
        error_message: String::new(),
        verified: false,
        verify_mismatches: 0,
        workers_used: 1,
        retried_ok: 0,
        verify_mode: String::new(),
    };

    if summary.cancelled {
        crate::log_event(&format!(
            "cancelled after {} ms, {}/{} files, {} bytes",
            summary.duration_ms,
            summary.transferred,
            summary.total_files,
            summary.bytes_transferred
        ));
        return Ok(summary);
    }

    if was_terminated_without_code {
        summary.error_message =
            "Transfer terminated unexpectedly (no exit code — process was killed)".to_string();
        crate::log_event("terminated without exit code");
        return Ok(summary);
    }

    if code < 8 {
        crate::log_event(&format!(
            "success code={} transferred={} skipped={} failed={} bytes={} verified={}",
            code,
            summary.transferred,
            summary.skipped,
            summary.failed,
            summary.bytes_transferred,
            summary.verified
        ));

        if req.mode == "move" && summary.failed == 0 && !summary.cancelled {
            crate::trash::log_move_trash(
                &req.source,
                &req.effective_dest,
                dest_had_files,
                move_candidates,
            );
            crate::remove_empty_dirs(std::path::Path::new(&req.source));
        }
        // Sync trash is logged before /MIR runs, with the backup attached.

        if req.verify && req.mode != "move" && summary.failed == 0 {
            let _ = window.emit("warp-verifying", ());
            let (mismatches, used) =
                crate::verify::verify_with_mode(&req.source, &req.effective_dest, &req.verify_mode);
            summary.verify_mismatches = mismatches;
            summary.verified = true;
            summary.verify_mode = used;
            crate::log_event(&format!(
                "verify mismatches={} mode={}",
                summary.verify_mismatches, summary.verify_mode
            ));
        }

        Ok(summary)
    } else {
        summary.error_message = crate::robocopy_exit_message(code)
            .unwrap_or_else(|| format!("Transfer failed (exit code {})", code));
        crate::log_event(&format!("failed code={} msg={}", code, summary.error_message));
        Ok(summary)
    }
}
