// Portable mode: `Warp.exe --portable` (or WARP_PORTABLE=1) runs without an
// installer. App-managed files stay in %TEMP%; self-update is disabled because
// there is no installed copy to replace.

use std::path::PathBuf;
use std::sync::OnceLock;

static PORTABLE: OnceLock<bool> = OnceLock::new();

pub fn is_portable() -> bool {
    *PORTABLE.get_or_init(|| {
        is_portable_arg(std::env::args()) || std::env::var_os("WARP_PORTABLE").is_some()
    })
}

/// Pure form for tests: does an argument list request portable mode?
pub fn is_portable_arg(mut args: impl Iterator<Item = String>) -> bool {
    args.any(|a| a == "--portable" || a == "/portable")
}

/// Root for app-managed files in portable mode. Logs and the trash log use
/// %TEMP% either way; this keeps future portable-only files together.
pub fn data_dir() -> PathBuf {
    if is_portable() {
        std::env::temp_dir().join("warp-portable")
    } else {
        std::env::temp_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::is_portable_arg;

    #[test]
    fn detects_portable_flags() {
        assert!(is_portable_arg(["warp.exe", "--portable"].iter().map(|s| s.to_string())));
        assert!(is_portable_arg(["warp.exe", "/portable"].iter().map(|s| s.to_string())));
        assert!(!is_portable_arg(["warp.exe"].iter().map(|s| s.to_string())));
    }
}
