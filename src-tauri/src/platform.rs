// Platform seam — Windows JobObject kill-on-close + drive/directory helpers.
// Phase 5 (portability): all Win32 specifics live behind this module so
// non-Windows builds compile against safe stubs. Windows behavior unchanged.

#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::OnceLock;
#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;

/// Windows Job Object — kill-on-close: if Warp is `taskkill /F`'d, every robocopy
/// child dies even if Tauri's Destroyed/Exit handlers never ran. Created once per process.
#[cfg(windows)]
fn job_handle() -> Option<HANDLE> {
    use windows::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    struct SendHandle(HANDLE);
    // SAFETY: Windows JobObject handles are thread-safe kernel objects and are
    // held for the lifetime of the process (never closed while shared).
    unsafe impl Send for SendHandle {}
    // SAFETY: See above.
    unsafe impl Sync for SendHandle {}
    static JOB: OnceLock<Option<SendHandle>> = OnceLock::new();
    JOB.get_or_init(|| {
        // SAFETY: Null security attributes/name creates an anonymous job object;
        // `info` is zero-initialized and sized by `size_of_val(&info)`.
        unsafe {
            let h = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            );
            if ok.is_err() {
                let _ = windows::Win32::Foundation::CloseHandle(h);
                return None;
            }
            Some(SendHandle(h))
        }
    })
    .as_ref()
    .map(|sh| sh.0)
}

#[cfg(windows)]
pub(crate) fn assign_to_job(child: &std::process::Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    if let Some(job) = job_handle() {
        let handle = HANDLE(child.as_raw_handle() as *mut _);
        // SAFETY: Both `job` and `handle` are valid open process/job handles.
        unsafe { windows::Win32::System::JobObjects::AssignProcessToJobObject(job, handle).is_ok() }
    } else {
        false
    }
}

#[cfg(not(windows))]
pub(crate) fn assign_to_job(_child: &std::process::Child) -> bool {
    false
}

/// Shared Win32 FindFirstFileExW directory enumerator skipping `.`, `..`, and reparse points.
#[cfg(windows)]
pub(crate) fn for_each_child(
    current_clean: &str,
    mut on_entry: impl FnMut(&str, bool, u64),
) -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        WIN32_FIND_DATAW,
    };

    let pattern = format!("{current_clean}\\*");
    let pattern_utf16: Vec<u16> = pattern.encode_utf16().chain(std::iter::once(0)).collect();
    let mut find_data = WIN32_FIND_DATAW::default();

    // SAFETY: `pattern_utf16` is NUL-terminated for the duration of the call,
    // and `find_data` is a valid initialized `WIN32_FIND_DATAW`.
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern_utf16.as_ptr()),
            FindExInfoBasic,
            &mut find_data as *mut _ as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };

    let handle = match handle {
        Ok(h) if !h.is_invalid() => h,
        _ => return false,
    };

    loop {
        let len =
            find_data.cFileName.iter().position(|&c| c == 0).unwrap_or(find_data.cFileName.len());
        let name_slice = &find_data.cFileName[..len];
        let is_dot = len == 1 && name_slice[0] == 0x2E;
        let is_dotdot = len == 2 && name_slice[0] == 0x2E && name_slice[1] == 0x2E;

        if !is_dot && !is_dotdot {
            let attrs = find_data.dwFileAttributes;
            let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            if !is_reparse {
                let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                let file_size =
                    ((find_data.nFileSizeHigh as u64) << 32) | (find_data.nFileSizeLow as u64);
                let name = OsString::from_wide(name_slice).to_string_lossy().into_owned();
                on_entry(&name, is_dir, file_size);
            }
        }

        // SAFETY: `handle` is valid and `find_data` is valid mutable storage.
        if unsafe { FindNextFileW(handle, &mut find_data).is_err() } {
            break;
        }
    }

    // SAFETY: `handle` was returned valid by `FindFirstFileExW` and is closed once.
    let _ = unsafe { FindClose(handle) };
    true
}

/// Filesystem walker using FindFirstFileExW with optional cancellation token and
/// single-pass max-file-size tracking.
#[cfg(windows)]
pub(crate) fn walk_dir_impl(
    _dir: &str,
    count: &mut u64,
    bytes: &mut u64,
    long_path: &str,
    max_file_size: Option<&mut u64>,
    cancel_token: Option<(&AtomicU64, u64)>,
) {
    let mut stack = vec![long_path.replace('/', "\\")];
    let mut max_seen = 0u64;
    let mut visited = 0u64;
    while let Some(current) = stack.pop() {
        if let Some((tok, expected)) = cancel_token {
            if tok.load(Ordering::Relaxed) != expected {
                return;
            }
        }
        let current_clean = current.trim_end_matches('\\');
        for_each_child(current_clean, |name, is_dir, file_size| {
            visited += 1;
            if is_dir {
                stack.push(format!("{current_clean}\\{name}"));
            } else {
                *count += 1;
                *bytes += file_size;
                if file_size > max_seen {
                    max_seen = file_size;
                }
            }
        });
        if visited.is_multiple_of(256) {
            if let Some((tok, expected)) = cancel_token {
                if tok.load(Ordering::Relaxed) != expected {
                    return;
                }
            }
        }
    }
    if let Some(out) = max_file_size {
        *out = max_seen;
    }
}
