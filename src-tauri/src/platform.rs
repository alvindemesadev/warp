// Platform seam — Windows JobObject kill-on-close + drive helpers.
// Phase 5 (portability): all Win32 specifics live behind this module so
// non-Windows builds compile against safe stubs. Windows behavior unchanged.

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
    unsafe impl Send for SendHandle {}
    unsafe impl Sync for SendHandle {}
    static JOB: OnceLock<Option<SendHandle>> = OnceLock::new();
    JOB.get_or_init(|| unsafe {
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
    })
    .as_ref()
    .map(|sh| sh.0)
}

#[cfg(windows)]
pub(crate) fn assign_to_job(child: &std::process::Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    if let Some(job) = job_handle() {
        let handle = HANDLE(child.as_raw_handle() as *mut _);
        unsafe { windows::Win32::System::JobObjects::AssignProcessToJobObject(job, handle).is_ok() }
    } else {
        false
    }
}

#[cfg(not(windows))]
pub(crate) fn assign_to_job(_child: &std::process::Child) -> bool {
    false
}

/// Filesystem walker abstraction — Windows uses FindFirstFileExW (fast, skips
/// reparse points); other platforms use std::fs::read_dir.
#[cfg(windows)]
pub(crate) fn walk_dir_impl(dir: &str, count: &mut u64, bytes: &mut u64, long_path: &str) {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        WIN32_FIND_DATAW,
    };

    let mut stack = vec![long_path.to_string().replace('/', "\\")];
    let _ = dir;
    while let Some(current) = stack.pop() {
        let current_clean = current.trim_end_matches('\\');
        let pattern = format!("{current_clean}\\*");
        let pattern_utf16: Vec<u16> = pattern.encode_utf16().chain(std::iter::once(0)).collect();
        let mut find_data = WIN32_FIND_DATAW::default();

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
            _ => continue,
        };

        loop {
            let len = find_data
                .cFileName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(find_data.cFileName.len());
            let name_slice = &find_data.cFileName[..len];

            let is_dot = len == 1 && name_slice[0] == 0x2E;
            let is_dotdot = len == 2 && name_slice[0] == 0x2E && name_slice[1] == 0x2E;

            if !is_dot && !is_dotdot {
                let attrs = find_data.dwFileAttributes;
                let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;

                if !is_reparse {
                    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                    if is_dir {
                        let name_os = OsString::from_wide(name_slice);
                        let name_str = name_os.to_string_lossy();
                        let sub_path = format!("{current_clean}\\{name_str}");
                        stack.push(sub_path);
                    } else {
                        *count += 1;
                        let file_size = ((find_data.nFileSizeHigh as u64) << 32)
                            | (find_data.nFileSizeLow as u64);
                        *bytes += file_size;
                    }
                }
            }

            if unsafe { FindNextFileW(handle, &mut find_data).is_err() } {
                break;
            }
        }

        let _ = unsafe { FindClose(handle) };
    }
}

#[cfg(not(windows))]
pub(crate) fn walk_dir_impl(_dir: &str, _count: &mut u64, _bytes: &mut u64, _long_path: &str) {
    // Non-Windows stub — real walk lives in fs_walk.rs read_dir fallback.
}
