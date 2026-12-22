// Native Direct File Transfer Engine (Phase 3.0)
//
// Bypasses subprocess pipes and string formatting to achieve direct Win32
// kernel saturation on SSDs/NVMes and sub-millisecond Copy-on-Write (Block Cloning)
// on ReFS and Windows 11 Dev Drives.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::to_long_path;

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    CopyFileExW, CreateFileW, GetVolumeInformationW, CREATE_ALWAYS, CREATE_NEW,
    FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
#[cfg(windows)]
use windows::Win32::System::Ioctl::FSCTL_DUPLICATE_EXTENTS_TO_FILE;
#[cfg(windows)]
use windows::Win32::System::IO::DeviceIoControl;

#[cfg(windows)]
const COPY_FILE_FAIL_IF_EXISTS: u32 = 0x00000001;
#[cfg(windows)]
const COPY_FILE_NO_BUFFERING: u32 = 0x00001000;

#[repr(C)]
struct DuplicateExtentsData {
    file_handle: HANDLE,
    source_file_offset: i64,
    target_file_offset: i64,
    byte_count: i64,
}

/// Checks if the target volume supports Block Cloning (CoW / ReFS / Dev Drive).
pub fn supports_block_cloning(path: &str) -> bool {
    #[cfg(windows)]
    {
        let drive = crate::preflight::extract_drive(path);
        if drive.is_empty() || drive.starts_with(r"\\") {
            return false;
        }
        let root = crate::preflight::drive_root(&drive);
        let wide_root: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut flags: u32 = 0;
        unsafe {
            let res = GetVolumeInformationW(
                PCWSTR(wide_root.as_ptr()),
                None,
                None,
                None,
                Some(&mut flags),
                None,
            );
            if res.is_ok() {
                // FILE_SUPPORTS_BLOCK_REFCOUNTING = 0x08000000
                const FILE_SUPPORTS_BLOCK_REFCOUNTING: u32 = 0x08000000;
                return (flags & FILE_SUPPORTS_BLOCK_REFCOUNTING) != 0;
            }
        }
    }
    false
}

/// Attempts block cloning (instant metadata extent duplication) on ReFS / Dev Drive.
/// Returns `Ok(true)` if cloned, `Ok(false)` if skipped because `skip_existing` and target exists.
/// Cleans up any partially created empty destination file if `DeviceIoControl` fails.
#[cfg(windows)]
pub fn clone_file_cow(src: &Path, dst: &Path, skip_existing: bool) -> Result<bool, std::io::Error> {
    let src_long = to_long_path(&src.to_string_lossy());
    let dst_long = to_long_path(&dst.to_string_lossy());
    let src_wide: Vec<u16> = src_long.encode_utf16().chain(std::iter::once(0)).collect();
    let dst_wide: Vec<u16> = dst_long.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let src_handle = CreateFileW(
            PCWSTR(src_wide.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )?;

        if src_handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }

        let disposition = if skip_existing { CREATE_NEW } else { CREATE_ALWAYS };
        let dst_handle = match CreateFileW(
            PCWSTR(dst_wide.as_ptr()),
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            FILE_SHARE_READ,
            None,
            disposition,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) {
            Ok(h) if h != INVALID_HANDLE_VALUE => h,
            _ => {
                let err = std::io::Error::last_os_error();
                let _ = CloseHandle(src_handle);
                // ERROR_FILE_EXISTS (80) with CREATE_NEW means atomically skipped.
                if skip_existing && err.raw_os_error() == Some(80) {
                    return Ok(false);
                }
                return Err(err);
            }
        };

        let meta = match fs::metadata(&src_long) {
            Ok(m) => m,
            Err(e) => {
                let _ = CloseHandle(src_handle);
                let _ = CloseHandle(dst_handle);
                let _ = fs::remove_file(&dst_long);
                return Err(e);
            }
        };
        let file_size = meta.len() as i64;

        let mut data = DuplicateExtentsData {
            file_handle: src_handle,
            source_file_offset: 0,
            target_file_offset: 0,
            byte_count: file_size,
        };

        let mut bytes_returned: u32 = 0;
        let success = DeviceIoControl(
            dst_handle,
            FSCTL_DUPLICATE_EXTENTS_TO_FILE,
            Some(&mut data as *mut _ as *const _),
            std::mem::size_of::<DuplicateExtentsData>() as u32,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        );

        let _ = CloseHandle(src_handle);
        let _ = CloseHandle(dst_handle);

        if success.is_err() {
            let err = std::io::Error::last_os_error();
            // Never leave a 0-byte stub behind or fallback with skip_existing will
            // mistake it for an existing file and silently skip the real copy.
            let _ = fs::remove_file(&dst_long);
            return Err(err);
        }
    }
    Ok(true)
}

#[cfg(not(windows))]
pub fn clone_file_cow(
    _src: &Path,
    _dst: &Path,
    _skip_existing: bool,
) -> Result<bool, std::io::Error> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "CoW only on Windows ReFS"))
}

/// High-speed native copy of a single file using Win32 CopyFileExW with unbuffered fallback.
/// Returns `Ok(Some(bytes))` when copied (including 0-byte files) and `Ok(None)` when skipped.
#[allow(dead_code)]
pub fn copy_file_direct(
    src: &Path,
    dst: &Path,
    skip_existing: bool,
) -> Result<Option<u64>, std::io::Error> {
    copy_file_direct_cancellable(src, dst, skip_existing, None, None)
}

#[cfg(windows)]
unsafe extern "system" fn cancel_progress_routine(
    _total_file_size: i64,
    _total_bytes_transferred: i64,
    _stream_size: i64,
    _stream_bytes_transferred: i64,
    _dw_stream_number: u32,
    _dw_callback_reason: windows::Win32::Storage::FileSystem::LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _h_source_file: HANDLE,
    _h_destination_file: HANDLE,
    lp_data: *const std::ffi::c_void,
) -> u32 {
    if !lp_data.is_null() {
        let cancelled = &*(lp_data as *const AtomicBool);
        if cancelled.load(Ordering::Relaxed) {
            return 1; // PROGRESS_CANCEL
        }
    }
    0 // PROGRESS_CONTINUE
}

fn copy_file_direct_cancellable(
    src: &Path,
    dst: &Path,
    skip_existing: bool,
    cancel_flag: Option<&AtomicBool>,
    known_size: Option<u64>,
) -> Result<Option<u64>, std::io::Error> {
    let src_long = to_long_path(&src.to_string_lossy());
    let dst_long = to_long_path(&dst.to_string_lossy());
    let size = match known_size {
        Some(s) => s,
        None => fs::metadata(&src_long)?.len(),
    };

    #[cfg(windows)]
    {
        let src_wide: Vec<u16> = src_long.encode_utf16().chain(std::iter::once(0)).collect();
        let dst_wide: Vec<u16> = dst_long.encode_utf16().chain(std::iter::once(0)).collect();

        let mut flags = 0u32;
        if skip_existing {
            flags |= COPY_FILE_FAIL_IF_EXISTS;
        }
        if size >= 256 * 1024 * 1024 {
            flags |= COPY_FILE_NO_BUFFERING;
        }

        // Only attach the per-chunk Win32 cancel callback for >= 1 MB files so
        // tiny-file trees avoid 100k+ unnecessary callback transitions.
        let use_cb = cancel_flag.is_some() && size >= 1024 * 1024;
        let progress_cb: windows::Win32::Storage::FileSystem::LPPROGRESS_ROUTINE =
            if use_cb { Some(cancel_progress_routine) } else { None };
        let progress_data = cancel_flag
            .map(|f| f as *const AtomicBool as *const std::ffi::c_void)
            .unwrap_or(std::ptr::null());

        let mut cancel = BOOL(0);
        let res = unsafe {
            CopyFileExW(
                PCWSTR(src_wide.as_ptr()),
                PCWSTR(dst_wide.as_ptr()),
                progress_cb,
                Some(progress_data),
                Some(&mut cancel as *mut BOOL),
                flags,
            )
        };

        if res.is_err() {
            let err = std::io::Error::last_os_error();
            if skip_existing && err.raw_os_error() == Some(80) {
                return Ok(None);
            }
            if flags & COPY_FILE_NO_BUFFERING != 0 {
                let retry_flags = flags & !COPY_FILE_NO_BUFFERING;
                let retry_res = unsafe {
                    CopyFileExW(
                        PCWSTR(src_wide.as_ptr()),
                        PCWSTR(dst_wide.as_ptr()),
                        progress_cb,
                        Some(progress_data),
                        Some(&mut cancel as *mut BOOL),
                        retry_flags,
                    )
                };
                if retry_res.is_err() {
                    return Err(std::io::Error::last_os_error());
                }
            } else {
                return Err(err);
            }
        }
        Ok(Some(size))
    }

    #[cfg(not(windows))]
    {
        let _ = cancel_flag;
        if skip_existing && dst.exists() {
            return Ok(None);
        }
        fs::copy(src, dst).map(Some)
    }
}

/// Recursively discovers and pre-creates destination directory skeleton,
/// returning `(src, dst, size)` sorted largest-first for balanced work-stealing.
fn precreate_directories_sized(
    src_root: &Path,
    dst_root: &Path,
) -> Result<Vec<(PathBuf, PathBuf, u64)>, std::io::Error> {
    let mut file_pairs = Vec::new();
    let src_long = PathBuf::from(to_long_path(&src_root.to_string_lossy()));
    let dst_long = PathBuf::from(to_long_path(&dst_root.to_string_lossy()));
    let mut dir_stack = vec![(src_long, dst_long)];

    while let Some((src_dir, dst_dir)) = dir_stack.pop() {
        let dst_dir_long = to_long_path(&dst_dir.to_string_lossy());
        if !Path::new(&dst_dir_long).exists() {
            fs::create_dir_all(&dst_dir_long)?;
        }

        let src_dir_long = to_long_path(&src_dir.to_string_lossy());
        if let Ok(entries) = fs::read_dir(&src_dir_long) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let target = PathBuf::from(&dst_dir_long).join(&name);

                if let Ok(ft) = entry.file_type() {
                    if ft.is_symlink() {
                        continue;
                    }
                    if ft.is_dir() {
                        dir_stack.push((path, target));
                    } else if ft.is_file() {
                        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        file_pairs.push((path, target, sz));
                    }
                }
            }
        }
    }

    file_pairs.sort_unstable_by_key(|b| std::cmp::Reverse(b.2));
    Ok(file_pairs)
}

/// Recursively discovers and pre-creates destination directory skeleton in bulk.
#[allow(dead_code)]
pub fn precreate_directories(
    src_root: &Path,
    dst_root: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, std::io::Error> {
    Ok(precreate_directories_sized(src_root, dst_root)?
        .into_iter()
        .map(|(s, d, _)| (s, d))
        .collect())
}

/// Statistics outcome of a native direct transfer.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct NativeTransferSummary {
    pub total_files: u32,
    pub transferred: u32,
    pub skipped: u32,
    pub failed: u32,
    pub bytes_transferred: u64,
    pub duration_ms: u64,
}

/// Executes parallel direct transfer across OS threads.
#[cfg(test)]
pub fn run_native_transfer(
    src_dir: &str,
    dst_dir: &str,
    workers: usize,
    skip_existing: bool,
    is_cancelled: Arc<AtomicBool>,
) -> Result<NativeTransferSummary, std::io::Error> {
    let start = Instant::now();
    let src_path = Path::new(src_dir);
    let dst_path = Path::new(dst_dir);

    // Check for Block Cloning support. Require an exact case-insensitive drive match.
    let src_drive = crate::preflight::extract_drive(src_dir);
    let use_cow = supports_block_cloning(dst_dir)
        && !src_drive.is_empty()
        && src_drive.eq_ignore_ascii_case(&crate::preflight::extract_drive(dst_dir));

    let file_pairs = Arc::new(precreate_directories_sized(src_path, dst_path)?);
    let total_files = file_pairs.len() as u32;

    let transferred = Arc::new(AtomicU32::new(0));
    let skipped = Arc::new(AtomicU32::new(0));
    let failed = Arc::new(AtomicU32::new(0));
    let bytes_done = Arc::new(AtomicU64::new(0));
    let cursor = Arc::new(AtomicUsize::new(0));

    let num_threads = workers.clamp(2, 16).min(file_pairs.len().max(1));
    let mut handles = Vec::new();

    for _ in 0..num_threads {
        let pairs = Arc::clone(&file_pairs);
        let next_idx = Arc::clone(&cursor);
        let is_cancel = Arc::clone(&is_cancelled);
        let t_count = Arc::clone(&transferred);
        let s_count = Arc::clone(&skipped);
        let f_count = Arc::clone(&failed);
        let b_done = Arc::clone(&bytes_done);

        let handle = std::thread::spawn(move || loop {
            if is_cancel.load(Ordering::Relaxed) {
                break;
            }
            let idx = next_idx.fetch_add(1, Ordering::Relaxed);
            let Some((src, dst, sz_hint)) = pairs.get(idx) else { break };

            if use_cow {
                match clone_file_cow(src, dst, skip_existing) {
                    Ok(true) => {
                        t_count.fetch_add(1, Ordering::Relaxed);
                        b_done.fetch_add(*sz_hint, Ordering::Relaxed);
                        continue;
                    }
                    Ok(false) => {
                        s_count.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Err(_) => {
                        // Fall through to standard copy (partial stub already removed).
                    }
                }
            }

            match copy_file_direct_cancellable(
                src,
                dst,
                skip_existing,
                Some(&is_cancel),
                Some(*sz_hint),
            ) {
                Ok(Some(sz)) => {
                    t_count.fetch_add(1, Ordering::Relaxed);
                    b_done.fetch_add(sz, Ordering::Relaxed);
                }
                Ok(None) => {
                    s_count.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    f_count.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        handles.push(handle);
    }

    for h in handles {
        let _ = h.join();
    }

    Ok(NativeTransferSummary {
        total_files,
        transferred: transferred.load(Ordering::Relaxed),
        skipped: skipped.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        bytes_transferred: bytes_done.load(Ordering::Relaxed),
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

/// Orchestrates a high-speed native transfer with live Tauri progress event streaming.
pub fn warp_file_op_native(
    window: tauri::Window,
    control: &crate::TransferControl,
    req: &crate::TransferRequest,
    workers: usize,
    total_bytes: u64,
) -> Result<crate::WarpSummary, String> {
    use tauri::Emitter;

    let start = Instant::now();
    let skip_existing = req.conflict == "skip";
    let is_move = req.mode == "move";

    // Same free-space gate as the sequential/parallel engines — the native
    // path must not be a way around it.
    crate::preflight::ensure_free_space(&req.destination, &req.effective_dest, total_bytes)?;

    let src_path = Path::new(&req.source);
    let dst_path = Path::new(&req.effective_dest);

    let src_drive = crate::preflight::extract_drive(&req.source);
    let same_volume = !src_drive.is_empty()
        && src_drive.eq_ignore_ascii_case(&crate::preflight::extract_drive(&req.effective_dest));
    let cross_drive_move = is_move && !same_volume;
    let use_cow = same_volume && supports_block_cloning(&req.effective_dest);
    let dest_had_files = is_move && crate::trash::dir_has_entries(&req.effective_dest);
    let moved_rels = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let pending_deletes = Arc::new(std::sync::Mutex::new(Vec::<(String, Option<String>)>::new()));

    let file_pairs = Arc::new(
        precreate_directories_sized(src_path, dst_path)
            .map_err(|e| format!("Failed to create directories: {e}"))?,
    );
    let total_discovered = file_pairs.len() as u32;
    let indeterminate = total_bytes == 0;

    let transferred = Arc::new(AtomicU32::new(0));
    let skipped = Arc::new(AtomicU32::new(0));
    let failed = Arc::new(AtomicU32::new(0));
    let bytes_done = Arc::new(AtomicU64::new(0));
    let last_file = Arc::new(std::sync::Mutex::new(String::new()));
    let cursor = Arc::new(AtomicUsize::new(0));

    let num_threads = workers.clamp(2, 16).min(file_pairs.len().max(1));
    let is_done = Arc::new(AtomicBool::new(false));

    // Scoped threads so the workers read `control` directly: cancel and pause
    // are honoured mid-transfer, exactly like the robocopy engines.
    std::thread::scope(|scope| {
        let reporter = {
            let win_progress = window.clone();
            let b_done_p = Arc::clone(&bytes_done);
            let t_count_p = Arc::clone(&transferred);
            let l_file_p = Arc::clone(&last_file);
            let is_done_reporter = Arc::clone(&is_done);
            scope.spawn(move || {
                let mut last_bytes = 0u64;
                let mut last_files = 0u32;
                let mut speed = crate::progress::SpeedEwma::new();
                let mut throttle = crate::progress::EmitThrottle::new();
                while !is_done_reporter.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let cur_bytes = b_done_p.load(Ordering::Relaxed);
                    let cur_files = t_count_p.load(Ordering::Relaxed);
                    if cur_bytes == last_bytes && cur_files == last_files {
                        continue;
                    }
                    let now = Instant::now();
                    let delta = cur_bytes.saturating_sub(last_bytes);
                    speed.note_bytes(delta, now);
                    last_bytes = cur_bytes;
                    last_files = cur_files;
                    let pct = if total_bytes > 0 {
                        crate::overall_pct(cur_bytes, total_bytes)
                    } else {
                        crate::overall_pct(cur_files as u64, total_discovered as u64)
                    };
                    if !throttle.should_emit(pct, now) {
                        continue;
                    }
                    let cur_name = l_file_p.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let speed_bps = speed.bps();
                    let speed_str = if speed.speed_str().is_empty() {
                        crate::fmt_speed(speed_bps)
                    } else {
                        speed.speed_str().to_string()
                    };

                    let _ = win_progress.emit(
                        "warp-progress",
                        crate::WarpProgress {
                            percentage: pct,
                            current_file: cur_name,
                            speed: speed_str,
                            files_done: cur_files,
                            files_total: total_discovered,
                            indeterminate,
                            bytes_per_sec: speed_bps,
                            bytes_done: cur_bytes,
                            total_bytes,
                            active_workers: num_threads as u32,
                            shards_done: 0,
                            shards_total: 0,
                        },
                    );
                }
            })
        };

        let mut handles = Vec::new();
        for _ in 0..num_threads {
            let pairs = Arc::clone(&file_pairs);
            let next_idx = Arc::clone(&cursor);
            let t_count = Arc::clone(&transferred);
            let s_count = Arc::clone(&skipped);
            let f_count = Arc::clone(&failed);
            let b_done = Arc::clone(&bytes_done);
            let l_file = Arc::clone(&last_file);
            let moved_rels_w = Arc::clone(&moved_rels);
            let pending_del_w = Arc::clone(&pending_deletes);
            let win_err = window.clone();

            handles.push(scope.spawn(move || loop {
                // Cancel/pause live on TransferControl — the same state the
                // Cancel and Pause buttons mutate.
                if control.is_cancelled() {
                    break;
                }
                while control.is_paused() && !control.is_cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if control.is_cancelled() {
                    break;
                }
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                let Some((src, dst, sz_hint)) = pairs.get(idx) else { break };

                let fname =
                    src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if let Ok(mut g) = l_file.try_lock() {
                    *g = fname.clone();
                }

                let finish_move = |src_p: &Path, moved_ok: u64| {
                    let src_long = to_long_path(&src_p.to_string_lossy());
                    if is_move {
                        let rel_opt = if dest_had_files {
                            crate::preflight::strip_relative_within(
                                &src_p.to_string_lossy(),
                                &req.source,
                            )
                        } else {
                            None
                        };
                        if cross_drive_move {
                            // Two-phase cross-drive move: defer deleting source files
                            // until after the copy phase completes so failed files stay safe.
                            pending_del_w
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push((src_long, rel_opt));
                        } else {
                            if let Err(e) = fs::remove_file(&src_long) {
                                f_count.fetch_add(1, Ordering::Relaxed);
                                let msg =
                                    format!("{fname} — copied, but failed to remove source: {e}");
                                let _ = win_err.emit("warp-error", msg.clone());
                                let _ = win_err
                                    .emit("warp-failed-file", src_p.to_string_lossy().to_string());
                                crate::log_event(&format!("native move remove failed: {msg}"));
                                return;
                            }
                            if let Some(rel) = rel_opt {
                                moved_rels_w.lock().unwrap_or_else(|e| e.into_inner()).push(rel);
                            }
                        }
                    }
                    t_count.fetch_add(1, Ordering::Relaxed);
                    b_done.fetch_add(moved_ok, Ordering::Relaxed);
                };

                if use_cow {
                    match clone_file_cow(src, dst, skip_existing) {
                        Ok(true) => {
                            finish_move(src, *sz_hint);
                            continue;
                        }
                        Ok(false) => {
                            s_count.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        Err(_) => {
                            // Fall through to CopyFileExW (0-byte stub already cleaned up).
                        }
                    }
                }

                match copy_file_direct_cancellable(
                    src,
                    dst,
                    skip_existing,
                    Some(&control.cancelled),
                    Some(*sz_hint),
                ) {
                    Ok(Some(sz)) => {
                        finish_move(src, sz);
                    }
                    Ok(None) => {
                        s_count.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => {
                        f_count.fetch_add(1, Ordering::Relaxed);
                        let msg = format!("{fname} — {e}");
                        let _ = win_err.emit("warp-error", msg.clone());
                        let _ = win_err.emit("warp-failed-file", src.to_string_lossy().to_string());
                        crate::log_event(&format!("native copy failed: {msg}"));
                    }
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }

        is_done.store(true, Ordering::Relaxed);
        let _ = reporter.join();
    });

    // Two-phase cross-drive move delete pass: only delete source files that
    // copied cleanly. Any failed file stays untouched in source.
    let mut final_failed = failed.load(Ordering::Relaxed);
    let final_transferred = transferred.load(Ordering::Relaxed);
    let final_skipped = skipped.load(Ordering::Relaxed);
    let final_bytes = bytes_done.load(Ordering::Relaxed);
    let is_cancel = control.is_cancelled();

    if cross_drive_move && !is_cancel {
        let to_delete = pending_deletes.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for (src_long, rel_opt) in to_delete {
            if control.is_cancelled() {
                break;
            }
            if let Err(e) = fs::remove_file(&src_long) {
                final_failed += 1;
                let msg = format!("{src_long} — copied, but failed to remove source: {e}");
                let _ = window.emit("warp-error", msg.clone());
                let _ =
                    window.emit("warp-failed-file", crate::preflight::clean_long_prefix(&src_long));
                crate::log_event(&format!("native cross-drive move remove failed: {msg}"));
                continue;
            }
            if let Some(rel) = rel_opt {
                moved_rels.lock().unwrap_or_else(|e| e.into_inner()).push(rel);
            }
        }
    }

    // Move cleanup records trash for Undo and removes only directories left fully empty.
    // Unlike remove_dir_all this can never delete a source file that was skipped,
    // locked, or failed to copy.
    if is_move && !is_cancel {
        let rels = moved_rels.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !rels.is_empty() || final_failed == 0 {
            crate::trash::log_move_trash(&req.source, &req.effective_dest, dest_had_files, rels);
        }
        if final_failed == 0 {
            crate::remove_empty_dirs(Path::new(&req.source));
        }
    }

    let mut verified = false;
    let mut verify_mismatches = 0u32;
    let mut verify_mode_used = String::new();
    if req.verify && !is_move && final_failed == 0 && !is_cancel {
        let _ = window.emit("warp-verifying", ());
        let (mismatches, used) =
            crate::verify::verify_with_mode(&req.source, &req.effective_dest, &req.verify_mode);
        verify_mismatches = mismatches;
        verify_mode_used = used;
        verified = true;
    }

    let dur_ms = start.elapsed().as_millis() as u64;
    let exit_code = if is_cancel {
        -1
    } else if final_failed > 0 {
        8
    } else if final_transferred > 0 {
        1
    } else {
        0
    };

    Ok(crate::WarpSummary {
        total_files: total_discovered,
        transferred: final_transferred,
        skipped: final_skipped,
        failed: final_failed,
        duration_ms: dur_ms,
        bytes_transferred: final_bytes,
        cancelled: is_cancel,
        error_code: exit_code,
        error_message: if exit_code == 8 {
            crate::robocopy_exit_message(8).unwrap_or_default()
        } else {
            String::new()
        },
        verified,
        verify_mismatches,
        workers_used: num_threads as u32,
        retried_ok: 0,
        verify_mode: verify_mode_used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_test_dir(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("warp_native_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn test_precreate_and_native_copy() {
        let root = temp_test_dir("copy_test");
        let src = root.join("src");
        let dst = root.join("dst");

        fs::create_dir_all(src.join("sub1/sub2")).unwrap();
        fs::write(src.join("a.txt"), "hello native").unwrap();
        fs::write(src.join("sub1/b.txt"), "hello sub").unwrap();
        fs::write(src.join("sub1/sub2/c.txt"), "hello sub2").unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let res =
            run_native_transfer(src.to_str().unwrap(), dst.to_str().unwrap(), 4, false, cancel)
                .unwrap();

        assert_eq!(res.total_files, 3);
        assert_eq!(res.transferred, 3);
        assert_eq!(res.failed, 0);

        assert!(dst.join("a.txt").exists());
        assert!(dst.join("sub1/b.txt").exists());
        assert!(dst.join("sub1/sub2/c.txt").exists());

        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "hello native");
        assert_eq!(fs::read_to_string(dst.join("sub1/b.txt")).unwrap(), "hello sub");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_zero_byte_file_counts_as_transferred_not_skipped() {
        let root = temp_test_dir("zero_byte");
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("empty.txt"), b"").unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let res =
            run_native_transfer(src.to_str().unwrap(), dst.to_str().unwrap(), 2, true, cancel)
                .unwrap();

        assert_eq!(res.transferred, 1);
        assert_eq!(res.skipped, 0);
        assert!(dst.join("empty.txt").exists());

        // Second run with skip_existing=true should skip the existing 0-byte file.
        let cancel2 = Arc::new(AtomicBool::new(false));
        let res2 =
            run_native_transfer(src.to_str().unwrap(), dst.to_str().unwrap(), 2, true, cancel2)
                .unwrap();
        assert_eq!(res2.transferred, 0);
        assert_eq!(res2.skipped, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_supports_block_cloning_never_panics() {
        let _ = supports_block_cloning("C:\\");
        let _ = supports_block_cloning("Z:\\nonexistent");
    }
}
