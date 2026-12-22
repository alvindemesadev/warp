// Independent Windows File Explorer integration:
// - #1: Directory\Background\shell\WarpPaste ("Paste with Warp" via --paste-clipboard "%V")
// - #2: Directory\shell\WarpOpen & *\shell\WarpOpen ("Open in Warp" via --source "%1")
// - #3: %APPDATA%\Microsoft\Windows\SendTo\Warp.lnk (multi-select via --source)
//
// Strictly per-user (HKCU) — no admin elevation required, zero background daemon,
// and cleanly removable from Appearance settings or on uninstall (hooks.nsh).

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::Command;

#[cfg(windows)]
use crate::robocopy::CREATE_NO_WINDOW;

#[cfg(windows)]
const KEY_PASTE: &str = r"HKCU\Software\Classes\Directory\Background\shell\WarpPaste";
#[cfg(windows)]
const KEY_DIR_OPEN: &str = r"HKCU\Software\Classes\Directory\shell\WarpOpen";
#[cfg(windows)]
const KEY_FILE_OPEN: &str = r"HKCU\Software\Classes\*\shell\WarpOpen";

#[cfg(windows)]
fn send_to_link_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        std::path::PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("SendTo")
            .join("Warp.lnk"),
    )
}

#[cfg(windows)]
fn reg_ok(args: &[&str]) -> bool {
    Command::new("reg.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(args)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(windows)]
fn reg_add_verb(key: &str, label: &str, icon: &str, command: &str) -> Result<(), String> {
    if !reg_ok(&["add", key, "/ve", "/d", label, "/f"]) {
        return Err(format!("Failed to write Explorer key: {key}"));
    }
    if !reg_ok(&["add", key, "/v", "Icon", "/d", icon, "/f"]) {
        return Err(format!("Failed to write Explorer icon: {key}"));
    }
    let cmd_key = format!(r"{key}\command");
    if !reg_ok(&["add", &cmd_key, "/ve", "/d", command, "/f"]) {
        return Err(format!("Failed to write Explorer command: {cmd_key}"));
    }
    Ok(())
}

#[cfg(windows)]
fn create_sendto_shortcut(exe_path: &str) -> Result<(), String> {
    let Some(link_path) = send_to_link_path() else {
        return Ok(());
    };
    let link_esc = link_path.to_string_lossy().replace('\'', "''");
    let exe_esc = exe_path.replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{link_esc}');\
         $s.TargetPath='{exe_esc}';\
         $s.Arguments='--source';\
         $s.IconLocation='{exe_esc},0';\
         $s.Description='Send selected items to Warp';\
         $s.Save()"
    );
    let status = Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .map_err(|e| format!("Failed to create Send To shortcut: {e}"))?;
    if !status.success() {
        return Err("Failed to create Send To shortcut".to_string());
    }
    Ok(())
}

pub fn is_enabled() -> bool {
    #[cfg(windows)]
    {
        reg_ok(&["query", KEY_PASTE])
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ensure per-user Explorer integration is registered for installed builds
/// (handles MSI installs and self-heals moved executables on startup).
pub fn ensure_registered() {
    #[cfg(windows)]
    {
        let _ = set_enabled(true);
    }
}

pub fn set_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !enabled {
            let _ = reg_ok(&["delete", KEY_PASTE, "/f"]);
            let _ = reg_ok(&["delete", KEY_DIR_OPEN, "/f"]);
            let _ = reg_ok(&["delete", KEY_FILE_OPEN, "/f"]);
            if let Some(link) = send_to_link_path() {
                let _ = std::fs::remove_file(link);
            }
            return Ok(false);
        }

        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve Warp executable path: {e}"))?;
        let exe_str = exe.to_string_lossy().to_string();
        let icon = format!("{exe_str},0");

        reg_add_verb(
            KEY_PASTE,
            "Paste with Warp",
            &icon,
            &format!("\"{exe_str}\" --paste-clipboard \"%V\""),
        )?;
        reg_add_verb(
            KEY_DIR_OPEN,
            "Open in Warp",
            &icon,
            &format!("\"{exe_str}\" --source \"%1\""),
        )?;
        reg_add_verb(
            KEY_FILE_OPEN,
            "Open in Warp",
            &icon,
            &format!("\"{exe_str}\" --source \"%1\""),
        )?;
        create_sendto_shortcut(&exe_str)?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(false)
    }
}

/// Read copied/cut files from the Windows Clipboard (`CF_HDROP` + `Preferred DropEffect`).
/// Returns `(paths, is_move)`. Returns empty vec when clipboard holds no files.
#[cfg(windows)]
pub fn read_clipboard_files() -> (Vec<String>, bool) {
    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_MOVE: u32 = 2;

    // SAFETY: OpenClipboard with null HWND associates with current task and is
    // matched unconditionally with CloseClipboard below.
    if unsafe { OpenClipboard(HWND::default()) }.is_err() {
        return (Vec::new(), false);
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: OpenClipboard succeeded before constructing ClipboardGuard.
            let _ = unsafe { CloseClipboard() };
        }
    }
    let _guard = ClipboardGuard;

    let mut is_move = false;
    // SAFETY: Literal UTF-16 string is valid and NUL-terminated.
    let drop_effect_fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if drop_effect_fmt != 0 {
        // SAFETY: Clipboard is open; handle (if any) is only read while locked.
        if let Ok(handle) = unsafe { GetClipboardData(drop_effect_fmt) } {
            let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
            // SAFETY: `hmem` comes from GetClipboardData while clipboard is open.
            let ptr = unsafe { GlobalLock(hmem) } as *const u32;
            if !ptr.is_null() {
                // SAFETY: Preferred DropEffect stores a 4-byte DWORD flag.
                let effect = unsafe { *ptr };
                is_move = (effect & DROPEFFECT_MOVE) != 0;
                // SAFETY: Matches GlobalLock above.
                let _ = unsafe { GlobalUnlock(hmem) };
            }
        }
    }

    // SAFETY: Clipboard is open; CF_HDROP returns an HDROP handle if files exist.
    let Ok(hdrop_raw) = (unsafe { GetClipboardData(CF_HDROP) }) else {
        return (Vec::new(), is_move);
    };
    let hdrop = HDROP(hdrop_raw.0);

    // SAFETY: `hdrop` is a valid CF_HDROP handle from the open clipboard.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFFFFFF, None) };
    let mut paths = Vec::with_capacity(count as usize);
    for i in 0..count {
        // SAFETY: Passing None queries required character length excluding NUL.
        let len = unsafe { DragQueryFileW(hdrop, i, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        // SAFETY: `buf` holds `len + 1` UTF-16 code units.
        let copied = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
        if copied > 0 {
            paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
        }
    }

    (paths, is_move)
}

#[cfg(not(windows))]
pub fn read_clipboard_files() -> (Vec<String>, bool) {
    (Vec::new(), false)
}
