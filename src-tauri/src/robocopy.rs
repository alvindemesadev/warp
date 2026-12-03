// Robocopy command factory + exit-code classification. Extracted from lib.rs.
// Single source so seq/parallel/file-chunk shards share CREATE_NO_WINDOW,
// piped stdio, and human-readable error mapping.

use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x08000000;

pub(crate) fn basename(path: &str) -> String {
    path.replace('\\', "/").split('/').rfind(|s| !s.is_empty()).unwrap_or(path).to_string()
}

pub(crate) fn robocopy_cmd() -> Command {
    let mut c = Command::new("robocopy");
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// Translate robocopy exit codes to human-readable messages.
pub(crate) fn robocopy_exit_message(code: i32) -> Option<String> {
    match code {
        0..=7 => None, // success
        8 => Some(
            "Some files or directories could not be copied — check: files in use (close Outlook/Excel/DB), access denied (try admin), disk full, path too long, or network disconnect. See per-file errors below.".to_string(),
        ),
        16 => Some("Robocopy did not copy any files — serious error. Check source/destination paths, permissions, and that the drive is online.".to_string()),
        _ => {
            if code & 8 != 0 {
                if code & 16 != 0 {
                    Some(format!("Transfer failed (exit code {}: copy errors + serious error) — possible disk full, access denied, or share offline. Check per-file errors.", code))
                } else {
                    Some(format!("Transfer failed (exit code {}: some files failed) — check for locked files (0x20), access denied (0x5), or disk full (0x70).", code))
                }
            } else {
                Some(format!("Transfer failed with exit code {} (info bits 1/2/4 only, but treated as failure).", code))
            }
        }
    }
}
