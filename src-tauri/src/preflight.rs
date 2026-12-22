use std::time::{Duration, Instant};

/// Convert to `\\?\` long-path form for Windows MAX_PATH bypass.
/// `C:\very\long` -> `\\?\C:\very\long`, `\\server\share` -> `\\?\UNC\server\share`.
/// Normalizes slashes and ignores already-prefixed paths.
pub fn to_long_path(p: &str) -> String {
    if p.starts_with(r"\\?\") {
        return p.to_string();
    }
    let normalized = p.replace('/', "\\");
    if let Some(stripped) = normalized.strip_prefix(r"\\") {
        return format!(r"\\?\UNC\{}", stripped);
    }
    if normalized.len() > 240 && std::path::Path::new(&normalized).is_absolute() {
        return format!(r"\\?\{}", normalized);
    }
    normalized
}

/// Extract the drive letter (e.g. "C:") from a path, or empty string.
pub fn extract_drive(path: &str) -> String {
    std::path::Path::new(path)
        .components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Remove `\\?\` or `\\?\UNC\` long-path prefix back to standard Windows form.
pub(crate) fn clean_long_prefix(p: &str) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        p.to_string()
    }
}

/// If `path` is strictly inside `root` (respecting directory separator boundaries),
/// returns its Windows relative path without leading backslashes.
pub(crate) fn strip_relative_within(path: &str, root: &str) -> Option<String> {
    let clean_path = clean_long_prefix(path).replace('/', "\\");
    let clean_root = clean_long_prefix(root).replace('/', "\\");
    let clean_root = clean_root.trim_end_matches('\\');
    if clean_root.is_empty() {
        return None;
    }
    let path_p = std::path::Path::new(&clean_path);
    let root_p = std::path::Path::new(clean_root);
    let mut p_comps = path_p.components();
    for r_comp in root_p.components() {
        let p_comp = p_comps.next()?;
        if !p_comp
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&r_comp.as_os_str().to_string_lossy())
        {
            return None;
        }
    }
    let rel: std::path::PathBuf = p_comps.collect();
    let rel_str = rel.to_string_lossy().trim_start_matches('\\').to_string();
    if rel_str.is_empty() {
        None
    } else {
        Some(rel_str)
    }
}

/// Format a drive letter (e.g. `"C:"` or `"C"`) as a Win32 volume root `"C:\"`,
/// or a UNC share root (e.g. `\\server\share`) as `\\server\share\`.
pub(crate) fn drive_root(drive: &str) -> String {
    if drive.starts_with(r"\\") {
        format!(r"{}\", drive.trim_end_matches(['\\', '/']))
    } else {
        format!(r"{}:\", drive.trim_end_matches([':', '\\', '/']))
    }
}

#[cfg(windows)]
pub fn is_removable_drive(drive: &str) -> bool {
    if drive.starts_with(r"\\") {
        return false;
    }
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = drive_root(drive);
    let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
    const DRIVE_REMOVABLE: u32 = 2;
    unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) == DRIVE_REMOVABLE }
}

#[cfg(not(windows))]
pub fn is_removable_drive(_drive: &str) -> bool {
    false
}

#[allow(dead_code)]
#[cfg(windows)]
pub fn is_cloud_placeholder(path: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetFileAttributesW;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x00400000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x00040000;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x00001000;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs == u32::MAX {
        return false;
    }
    (attrs
        & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_OFFLINE))
        != 0
}

#[cfg(not(windows))]
pub fn is_cloud_placeholder(_: &str) -> bool {
    false
}

#[cfg(windows)]
pub fn is_fat32_volume(path: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    let drive = extract_drive(path);
    if drive.is_empty() || drive.starts_with(r"\\") {
        return false;
    }
    let root = drive_root(&drive);
    let wide_root: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
    let mut fs_buf = [0u16; 32];
    unsafe {
        let res = GetVolumeInformationW(
            PCWSTR(wide_root.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut fs_buf),
        );
        if res.is_err() {
            return false;
        }
        let len = fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len());
        let name = String::from_utf16_lossy(&fs_buf[..len]);
        name.eq_ignore_ascii_case("FAT32")
    }
}

#[cfg(not(windows))]
pub fn is_fat32_volume(_path: &str) -> bool {
    false
}

#[cfg(windows)]
pub fn free_bytes_available(path: &str) -> Option<u64> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    unsafe {
        let res =
            GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free as *mut u64), None, None);
        if res.is_ok() {
            Some(free)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn free_bytes_available(_path: &str) -> Option<u64> {
    None
}

pub fn health_mbps(dest: &str) -> Option<f64> {
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};

    // Skip UNC network shares — network paths already cap workers in choose_auto_workers.
    if dest.starts_with(r"\\") {
        return None;
    }

    type HealthCache = Mutex<HashMap<String, (Instant, Option<f64>)>>;
    static CACHE: OnceLock<HealthCache> = OnceLock::new();
    const TTL: Duration = Duration::from_secs(60);
    let key = extract_drive(dest).to_ascii_uppercase();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if !key.is_empty() {
        let g = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, val)) = g.get(&key) {
            if at.elapsed() < TTL {
                return *val;
            }
        }
    }

    // Prefer %TEMP% when probing the same drive so we never write a probe file
    // into the user's selected destination folder (e.g. watched/synced folders).
    let temp_dir = std::env::temp_dir();
    let temp_drive = extract_drive(&temp_dir.to_string_lossy()).to_ascii_uppercase();
    let probe_dir = if !key.is_empty() && key == temp_drive {
        temp_dir
    } else {
        std::path::PathBuf::from(dest)
    };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = probe_dir.join(format!(".warp-health-probe-{}-{nonce}", std::process::id()));
    struct ProbeGuard(std::path::PathBuf);
    impl Drop for ProbeGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _guard = ProbeGuard(probe.clone());

    let start = Instant::now();
    let data = vec![0u8; 64 * 1024];
    let res = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe)?;
        f.write_all(&data)?;
        f.sync_all()?;
        Ok::<_, std::io::Error>(())
    })();
    let elapsed = start.elapsed().as_secs_f64();
    let mbps = if res.is_err() || elapsed <= 0.0 {
        None
    } else {
        Some((64.0 * 1024.0) / elapsed / 1024.0 / 1024.0)
    };
    // Only cache successful probes so a single read-only subfolder doesn't poison
    // the entire drive for 60 seconds.
    if mbps.is_some() && !key.is_empty() {
        let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(key, (Instant::now(), mbps));
    }
    mbps
}

/// Hardware profile of a volume, queried once per drive letter via Win32 ioctls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriveProfile {
    pub is_removable: bool,
    /// `true` when the underlying storage bus is USB (`BusTypeUsb == 7`).
    pub is_usb_bus: bool,
    /// `Some(true)` if the device reports a seek penalty (rotational HDD),
    /// `Some(false)` for SSD/NVMe/flash, `None` if unknown/unsupported.
    pub is_hdd: Option<bool>,
    /// Physical disk index from `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`
    /// (only populated for single-extent volumes).
    pub disk_number: Option<u32>,
}

#[cfg(windows)]
fn query_drive_profile_uncached(drive: &str) -> DriveProfile {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
    const STORAGE_DEVICE_PROPERTY: u32 = 0;
    const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
    const PROPERTY_STANDARD_QUERY: u32 = 0;
    const BUS_TYPE_USB: u32 = 7;

    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 1],
    }

    #[repr(C)]
    struct DeviceSeekPenaltyDescriptor {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
    }

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a valid open handle returned by `CreateFileW`
            // and is closed exactly once when `HandleGuard` drops.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    let letter = drive.trim_end_matches([':', '\\', '/']);
    let mut profile =
        DriveProfile { is_removable: is_removable_drive(letter), ..DriveProfile::default() };
    if letter.len() != 1 || !letter.chars().all(|c| c.is_ascii_alphabetic()) {
        return profile;
    }

    // No trailing backslash: `\\.\C:` opens the volume device rather than root dir.
    // `dwDesiredAccess = 0` allows non-admin callers to issue metadata ioctls.
    let device_path = format!(r"\\.\{letter}:");
    let wide: Vec<u16> = device_path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a valid null-terminated UTF-16 string and `0` access
    // requests no read/write rights. Returned handle is checked and guarded.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    let Ok(handle) = handle else {
        return profile;
    };
    if handle == INVALID_HANDLE_VALUE {
        return profile;
    }
    let _guard = HandleGuard(handle);

    // 1. Seek penalty (primary HDD vs SSD/NVMe signal).
    let seek_query = StoragePropertyQuery {
        property_id: STORAGE_DEVICE_SEEK_PENALTY_PROPERTY,
        query_type: PROPERTY_STANDARD_QUERY,
        additional_parameters: [0],
    };
    let mut seek_desc = DeviceSeekPenaltyDescriptor { version: 0, size: 0, incurs_seek_penalty: 0 };
    let mut bytes_returned: u32 = 0;
    // SAFETY: input/output buffers match `StoragePropertyQuery` and
    // `DeviceSeekPenaltyDescriptor` sizes and remain valid for the call.
    let seek_ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&seek_query as *const _ as *const c_void),
            std::mem::size_of::<StoragePropertyQuery>() as u32,
            Some(&mut seek_desc as *mut _ as *mut c_void),
            std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    };
    if seek_ok.is_ok()
        && bytes_returned >= std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32
    {
        profile.is_hdd = Some(seek_desc.incurs_seek_penalty != 0);
    }

    // 2. Storage bus type (distinguishes external USB SSDs from internal drives).
    let dev_query = StoragePropertyQuery {
        property_id: STORAGE_DEVICE_PROPERTY,
        query_type: PROPERTY_STANDARD_QUERY,
        additional_parameters: [0],
    };
    let mut dev_buf = [0u8; 512];
    bytes_returned = 0;
    // SAFETY: `dev_query` and `dev_buf` are valid, aligned byte storage with
    // exact byte lengths passed to `DeviceIoControl`.
    let dev_ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&dev_query as *const _ as *const c_void),
            std::mem::size_of::<StoragePropertyQuery>() as u32,
            Some(dev_buf.as_mut_ptr() as *mut c_void),
            dev_buf.len() as u32,
            Some(&mut bytes_returned),
            None,
        )
    };
    // STORAGE_DEVICE_DESCRIPTOR.BusType is a 4-byte enum at fixed offset 28.
    if dev_ok.is_ok() && bytes_returned >= 32 {
        let bus_type = u32::from_ne_bytes([dev_buf[28], dev_buf[29], dev_buf[30], dev_buf[31]]);
        profile.is_usb_bus = bus_type == BUS_TYPE_USB;
    }

    // 3. Physical disk number (catches two partitions on the same physical disk).
    let mut ext_buf = [0u8; 256];
    bytes_returned = 0;
    // SAFETY: `ext_buf` is valid writable storage with its exact byte length.
    let ext_ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            None,
            0,
            Some(ext_buf.as_mut_ptr() as *mut c_void),
            ext_buf.len() as u32,
            Some(&mut bytes_returned),
            None,
        )
    };
    // VOLUME_DISK_EXTENTS: NumberOfDiskExtents (u32 @ 0), padding (4),
    // Extents[0].DiskNumber (u32 @ 8). Only record single-extent volumes.
    if ext_ok.is_ok() && bytes_returned >= 12 {
        let extent_count = u32::from_ne_bytes([ext_buf[0], ext_buf[1], ext_buf[2], ext_buf[3]]);
        if extent_count == 1 {
            let disk_num = u32::from_ne_bytes([ext_buf[8], ext_buf[9], ext_buf[10], ext_buf[11]]);
            profile.disk_number = Some(disk_num);
        }
    }

    profile
}

/// Returns the cached hardware profile for the volume containing `path`.
/// UNC paths return `DriveProfile::default()` without touching `\\.\` ioctls.
pub fn drive_profile(path: &str) -> DriveProfile {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    let clean = clean_long_prefix(path);
    if clean.starts_with(r"\\") {
        return DriveProfile::default();
    }
    let drive = extract_drive(&clean).to_ascii_uppercase();
    if drive.is_empty() || drive.starts_with(r"\\") {
        return DriveProfile::default();
    }

    static CACHE: OnceLock<Mutex<HashMap<String, DriveProfile>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(p) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&drive).copied() {
        return p;
    }

    #[cfg(windows)]
    let profile = query_drive_profile_uncached(&drive);
    #[cfg(not(windows))]
    let profile = DriveProfile::default();

    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(drive, profile);
    profile
}

/// Returns true when `src` and `dst` resolve to the same physical disk.
/// Compares `DiskNumber` when both volumes report a single extent; otherwise
/// falls back to case-insensitive drive-letter equality.
pub fn same_physical_disk(src: &str, dst: &str) -> bool {
    let src_clean = clean_long_prefix(src);
    let dst_clean = clean_long_prefix(dst);
    let src_p = drive_profile(&src_clean);
    let dst_p = drive_profile(&dst_clean);
    match (src_p.disk_number, dst_p.disk_number) {
        (Some(a), Some(b)) => a == b,
        _ => {
            let a = extract_drive(&src_clean);
            let b = extract_drive(&dst_clean);
            !a.is_empty() && a.eq_ignore_ascii_case(&b)
        }
    }
}

/// Returns true if the given path is on a removable (USB) drive.
pub fn is_path_on_usb(path: &str) -> bool {
    let drive = extract_drive(path);
    if drive.is_empty() || drive.starts_with(r"\\") {
        return false;
    }
    is_removable_drive(&drive)
}

/// Returns largest file size in `dir` (or 0 if none). Iterative, skips symlinks, caps early at >4GB for FAT32 preflight.
pub fn max_file_size(dir: &str) -> u64 {
    let mut max = 0u64;
    let mut stack = vec![std::path::PathBuf::from(to_long_path(dir))];
    while let Some(current) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&current) {
            for entry in rd.flatten() {
                if let Ok(ft) = entry.file_type() {
                    if ft.is_symlink() {
                        continue;
                    }
                }
                if let Ok(m) = entry.metadata() {
                    if m.is_file() {
                        let sz = m.len();
                        if sz > max {
                            max = sz;
                            if max > 4_294_967_295 {
                                return max;
                            }
                        }
                    } else if m.is_dir() {
                        stack.push(entry.path());
                    }
                }
            }
        }
    }
    max
}

/// Destination path resolution.
pub fn resolve_effective_dest(source: &str, destination: &str, folder_mode: &str) -> String {
    let source_name =
        std::path::Path::new(source).file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();

    if source_name.is_empty() || folder_mode == "merge" {
        destination.to_string()
    } else {
        let dest_clean = destination.trim_end_matches(['\\', '/']);
        let dest_last =
            std::path::Path::new(dest_clean).file_name().and_then(|n| n.to_str()).unwrap_or("");

        if dest_last.eq_ignore_ascii_case(&source_name) {
            destination.to_string()
        } else {
            format!("{}\\{}", dest_clean, source_name)
        }
    }
}

/// Overlapping path guard (prevent copying a folder into itself).
pub fn check_overlap(source: &str, effective_dest: &str) -> Result<(), String> {
    fn norm(p: &str) -> String {
        p.replace('\\', "/").trim_end_matches('/').to_lowercase()
    }
    fn canonical_norm(p: &str) -> String {
        let long = to_long_path(p);
        if let Ok(canon) = std::fs::canonicalize(&long) {
            let s = canon.to_string_lossy().to_string();
            let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
            let s = if let Some(stripped) = s.strip_prefix(r"UNC\") {
                format!(r"\\{}", stripped)
            } else {
                s.to_string()
            };
            return s.replace('\\', "/").trim_end_matches('/').to_lowercase();
        }
        if let Some(parent) = std::path::Path::new(p).parent().and_then(|p| p.to_str()) {
            if !parent.is_empty() {
                if let Ok(canon_parent) = std::fs::canonicalize(to_long_path(parent)) {
                    let parent_str = canon_parent.to_string_lossy().to_string();
                    let parent_str = parent_str.strip_prefix(r"\\?\").unwrap_or(&parent_str);
                    let parent_str = if let Some(stripped) = parent_str.strip_prefix(r"UNC\") {
                        format!(r"\\{}", stripped)
                    } else {
                        parent_str.to_string()
                    };
                    if let Some(name) = std::path::Path::new(p).file_name().and_then(|n| n.to_str())
                    {
                        let joined = format!(
                            "{}/{}",
                            parent_str.replace('\\', "/").trim_end_matches('/'),
                            name
                        );
                        return joined.to_lowercase();
                    }
                }
            }
        }
        norm(p)
    }
    let a = canonical_norm(source);
    let b = canonical_norm(effective_dest);
    if !a.is_empty() && !b.is_empty() {
        if a == b {
            crate::log_event("blocked: same folder");
            return Err(
                "Source and destination are the same folder — choose a different destination."
                    .to_string(),
            );
        }
        if b.starts_with(&format!("{}/", a)) {
            crate::log_event("blocked: dest inside source");
            return Err(
                "Destination is inside the source — copying would recurse into itself.".to_string()
            );
        }
        if a.starts_with(&format!("{}/", b)) {
            crate::log_event("blocked: source inside dest");
            return Err(
                "Source is inside the destination — this may cause infinite recursion.".to_string()
            );
        }
    }
    Ok(())
}

/// Network share reachability preflight with timeout to prevent hanging on unreachable UNC paths.
pub fn check_network_dest(effective_dest: &str) -> Result<(), String> {
    if effective_dest.starts_with(r"\\") {
        let parts: Vec<&str> = effective_dest.split('\\').filter(|s| !s.is_empty()).collect();
        let target_path = if parts.len() >= 2 {
            format!(r"\\{}\{}", parts[0], parts[1])
        } else {
            effective_dest.to_string()
        };

        let check_path = target_path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = std::fs::metadata(to_long_path(&check_path)).is_ok();
            let _ = tx.send(res);
        });

        // Bound reachability check to 3 seconds max
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(true) => Ok(()),
            Ok(false) => {
                crate::log_event(&format!("blocked: network unreachable {}", target_path));
                Err(format!(
                    "Network path not reachable: {} — check connection, VPN, and credentials. The share may be offline.",
                    target_path
                ))
            }
            Err(_) => {
                crate::log_event(&format!("blocked: network timeout {}", target_path));
                Err(format!(
                    "Network path timed out after 3s: {} — server is unreachable or offline.",
                    target_path
                ))
            }
        }
    } else {
        Ok(())
    }
}

/// FAT32 per-file limit preflight (4 GiB - 1) using a precomputed max file size.
pub fn check_fat32_max_size(max: u64, effective_dest: &str) -> Result<(), String> {
    if is_fat32_volume(effective_dest) && max > 4_294_967_295 {
        crate::log_event(&format!("blocked: FAT32 limit max={}", max));
        return Err(format!(
            "Destination is FAT32 — cannot store files larger than 4 GB (found {}). Reformat the drive to NTFS or exFAT or choose another destination.",
            crate::progress::fmt_bytes_pretty(max)
        ));
    }
    Ok(())
}

/// FAT32 per-file limit preflight (4 GiB - 1).
#[allow(dead_code)]
pub fn check_fat32_source(source: &str, effective_dest: &str) -> Result<(), String> {
    if is_fat32_volume(effective_dest) {
        return check_fat32_max_size(max_file_size(source), effective_dest);
    }
    Ok(())
}

/// Free space preflight — requires `total_bytes` plus 100 MB headroom.
pub fn ensure_free_space(
    destination: &str,
    effective_dest: &str,
    total_bytes: u64,
) -> Result<(), String> {
    if total_bytes == 0 {
        return Ok(());
    }
    if let Some(free) = free_bytes_available(effective_dest)
        .or_else(|| free_bytes_available(destination))
        .or_else(|| {
            let d = extract_drive(effective_dest);
            if d.is_empty() {
                None
            } else {
                free_bytes_available(&drive_root(&d))
            }
        })
    {
        let need = total_bytes.saturating_add(100 * 1024 * 1024);
        if free < need {
            crate::log_event(&format!("blocked: no space need={} free={}", need, free));
            return Err(format!(
                "Not enough free space on destination: need {} but only {} available. Free up space or choose another drive.",
                crate::progress::fmt_bytes_pretty(need),
                crate::progress::fmt_bytes_pretty(free)
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_root_includes_colon_and_backslash() {
        assert_eq!(drive_root("C:"), r"C:\");
        assert_eq!(drive_root("C"), r"C:\");
        assert_eq!(drive_root(r"D:\"), r"D:\");
        assert_eq!(drive_root(r"\\server\share"), r"\\server\share\");
    }

    #[test]
    fn strip_relative_within_enforces_boundary() {
        assert_eq!(
            strip_relative_within(r"\\?\C:\foo\sub\a.txt", r"C:\foo").as_deref(),
            Some(r"sub\a.txt")
        );
        assert_eq!(strip_relative_within(r"C:\foobar\a.txt", r"C:\foo"), None);
        assert_eq!(strip_relative_within(r"C:\foo", r"C:\foo"), None);
        assert_eq!(
            strip_relative_within(r"\\?\UNC\srv\share\a\b.txt", r"\\srv\share").as_deref(),
            Some(r"a\b.txt")
        );
    }

    #[test]
    fn fixed_internal_drives_not_classified_as_usb_by_letter() {
        // C: is always fixed; D: without removable hardware must not be forced true by letter.
        assert!(!is_path_on_usb(r"C:\Users"));
    }

    #[test]
    fn drive_profile_handles_system_and_unc_paths() {
        let unc = drive_profile(r"\\server\share\folder");
        assert_eq!(unc, DriveProfile::default());
        assert!(!same_physical_disk(r"\\srv1\a", r"\\srv2\b"));

        let c = drive_profile(r"C:\");
        assert!(!c.is_removable);
        assert!(same_physical_disk(r"C:\a", r"c:\b"));
    }
}
