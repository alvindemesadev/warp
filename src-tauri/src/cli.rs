// CLI launch argument parser supporting:
// - `--warp-list <listfile> <target>` (external Copy & Paste popup, #7)
// - `--paste-clipboard <target>`      (Explorer "Paste with Warp", #1)
// - `--source <path1> [path2 ...]`    (Explorer "Open in Warp" / "Send to", #2 & #3)
// Optional modifiers: `--mode copy|move|sync` and `--auto-start` (blocked for sync).

use std::path::Path;
use std::sync::Mutex;

#[derive(serde::Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CliLaunchPayload {
    pub sources: Vec<String>,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default)]
    pub auto_start: bool,
    /// True for File Explorer paste / `--warp-list` launches: open ONLY the
    /// compact progress card and never the full Warp app or Queue drawer.
    #[serde(default)]
    pub compact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Default)]
pub struct StartupArgs(pub Mutex<Option<CliLaunchPayload>>);

impl StartupArgs {
    pub fn set(&self, payload: CliLaunchPayload) {
        *crate::control::lock_unpoison(&self.0) = Some(payload);
    }

    pub fn take(&self) -> Option<CliLaunchPayload> {
        crate::control::lock_unpoison(&self.0).take()
    }
}

/// Decode text bytes from a list file, handling UTF-8 BOM and UTF-16LE BOM.
fn decode_list_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> =
            bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Parse lines from a `--warp-list` file, stripping optional surrounding quotes
/// and ignoring blank/whitespace-only entries.
pub fn parse_list_text(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().trim_matches('"').trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect()
}

fn parse_mode_flag(items: &[String]) -> Option<String> {
    let pos = items.iter().position(|a| a == "--mode")?;
    let val = items.get(pos + 1)?.trim().to_ascii_lowercase();
    match val.as_str() {
        "copy" | "move" | "sync" => Some(val),
        _ => None,
    }
}

fn clean_arg(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

fn is_flag(s: &str) -> bool {
    matches!(
        s,
        "--warp-list"
            | "--paste-clipboard"
            | "--source"
            | "--mode"
            | "--auto-start"
            | "--portable"
            | "/portable"
    )
}

fn filter_existing(sources: Vec<String>) -> (Vec<String>, usize) {
    let mut existing = Vec::with_capacity(sources.len());
    let mut missing = 0usize;
    for p in sources {
        if Path::new(&p).exists() {
            existing.push(p);
        } else {
            missing += 1;
        }
    }
    (existing, missing)
}

fn missing_notice(loaded: usize, missing: usize) -> Option<String> {
    if missing == 0 {
        return None;
    }
    if loaded == 0 {
        Some(format!("All {missing} item{} no longer exist", if missing == 1 { "" } else { "s" }))
    } else {
        Some(format!("Loaded {loaded} · skipped {missing} missing"))
    }
}

/// Pure parser that accepts an optional clipboard provider for testability.
pub fn parse_args_with_clipboard<I, F>(args: I, read_clipboard: F) -> Option<CliLaunchPayload>
where
    I: IntoIterator<Item = String>,
    F: FnOnce() -> (Vec<String>, bool),
{
    let mut items: Vec<String> = args.into_iter().collect();
    // TeraCopy places --move between --warp-list and the list path.
    let teracopy_move = items.iter().any(|arg| arg == "--move");
    items.retain(|arg| arg != "--move");
    let explicit_mode =
        parse_mode_flag(&items).or_else(|| teracopy_move.then(|| "move".to_string()));

    // #7: --warp-list <listfile> <target>
    if let Some(pos) = items.iter().position(|a| a == "--warp-list") {
        let list_file = clean_arg(items.get(pos + 1)?);
        let target =
            items.get(pos + 2).filter(|s| !is_flag(s)).map(|s| clean_arg(s)).unwrap_or_default();
        if list_file.is_empty() {
            return None;
        }
        let bytes = std::fs::read(crate::preflight::to_long_path(&list_file)).ok()?;
        let text = decode_list_bytes(&bytes);
        let abs: Vec<String> =
            parse_list_text(&text).into_iter().filter(|p| Path::new(p).is_absolute()).collect();
        if abs.is_empty() {
            return None;
        }
        let (sources, missing) = filter_existing(abs);
        let notice = missing_notice(sources.len(), missing);
        if sources.is_empty() {
            return Some(CliLaunchPayload {
                sources: Vec::new(),
                target,
                mode: None,
                auto_start: false,
                compact: true,
                notice,
            });
        }
        let mode = explicit_mode.or_else(|| Some("copy".to_string()));
        let compact = !target.is_empty();
        let auto_start = compact && mode.as_deref() != Some("sync");
        return Some(CliLaunchPayload { sources, target, mode, auto_start, compact, notice });
    }

    // #1: --paste-clipboard <target>
    if let Some(pos) = items.iter().position(|a| a == "--paste-clipboard") {
        let target =
            items.get(pos + 1).filter(|s| !is_flag(s)).map(|s| clean_arg(s)).unwrap_or_default();
        let (raw_paths, is_move) = read_clipboard();
        let abs: Vec<String> =
            raw_paths.into_iter().filter(|p| Path::new(p).is_absolute()).collect();
        if abs.is_empty() {
            return Some(CliLaunchPayload {
                sources: Vec::new(),
                target,
                mode: None,
                auto_start: false,
                compact: true,
                notice: Some("No files in clipboard".to_string()),
            });
        }
        let (sources, missing) = filter_existing(abs);
        let notice = missing_notice(sources.len(), missing);
        if sources.is_empty() {
            return Some(CliLaunchPayload {
                sources: Vec::new(),
                target,
                mode: None,
                auto_start: false,
                compact: true,
                notice,
            });
        }
        let mode =
            explicit_mode.or_else(|| Some(if is_move { "move" } else { "copy" }.to_string()));
        let compact = !target.is_empty();
        let auto_start = compact && mode.as_deref() != Some("sync");
        return Some(CliLaunchPayload { sources, target, mode, auto_start, compact, notice });
    }

    // #2 & #3: --source <path1> [path2 ...]
    if let Some(pos) = items.iter().position(|a| a == "--source") {
        let abs: Vec<String> = items[pos + 1..]
            .iter()
            .take_while(|a| !is_flag(a))
            .map(|a| clean_arg(a))
            .filter(|p| !p.is_empty() && Path::new(p).is_absolute())
            .collect();
        if abs.is_empty() {
            return None;
        }
        let (sources, missing) = filter_existing(abs);
        let notice = missing_notice(sources.len(), missing);
        if sources.is_empty() {
            return Some(CliLaunchPayload {
                sources: Vec::new(),
                target: String::new(),
                mode: None,
                auto_start: false,
                compact: false,
                notice,
            });
        }
        return Some(CliLaunchPayload {
            sources,
            target: String::new(),
            mode: explicit_mode,
            auto_start: false,
            compact: false,
            notice,
        });
    }

    None
}

/// Parse launch arguments using the native Windows clipboard when needed.
pub fn parse_args<I>(args: I) -> Option<CliLaunchPayload>
where
    I: IntoIterator<Item = String>,
{
    parse_args_with_clipboard(args, crate::explorer::read_clipboard_files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_and_quotes() {
        let lines = parse_list_text("  \"C:\\Alpha\\a.txt\"\r\n\r\nC:\\Beta\n");
        assert_eq!(lines, vec![r"C:\Alpha\a.txt", r"C:\Beta"]);
    }

    #[test]
    fn decodes_utf16le_bom_and_utf8_bom() {
        let utf8 = [0xEF, 0xBB, 0xBF, b'C', b':', b'\\', b'x'];
        assert_eq!(decode_list_bytes(&utf8), r"C:\x");

        let mut utf16 = vec![0xFF, 0xFE];
        for ch in r"C:\y".encode_utf16() {
            utf16.extend_from_slice(&ch.to_le_bytes());
        }
        assert_eq!(decode_list_bytes(&utf16), r"C:\y");
    }

    #[test]
    fn parses_warp_list_with_mode_auto_start_and_missing_notice() {
        let tmp_dir = std::env::temp_dir().join(format!("warp_cli_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let one = tmp_dir.join("One.txt");
        let two = tmp_dir.join("Two.txt");
        let missing = tmp_dir.join("Missing.txt");
        std::fs::write(&one, "1").unwrap();
        std::fs::write(&two, "2").unwrap();

        let tmp = tmp_dir.join("list.txt");
        let content = format!(
            "\"{}\"\n{}\n{}\nrelative\\skip.txt\n",
            one.display(),
            two.display(),
            missing.display()
        );
        std::fs::write(&tmp, content).unwrap();
        let parsed = parse_args([
            "warp.exe".to_string(),
            "--warp-list".to_string(),
            tmp.to_string_lossy().to_string(),
            r"D:\Target".to_string(),
            "--mode".to_string(),
            "move".to_string(),
            "--auto-start".to_string(),
        ])
        .expect("should parse");
        assert_eq!(parsed.target, r"D:\Target");
        assert_eq!(parsed.sources.len(), 2);
        assert_eq!(parsed.mode.as_deref(), Some("move"));
        assert!(parsed.auto_start);
        assert_eq!(parsed.notice.as_deref(), Some("Loaded 2 · skipped 1 missing"));

        let teracopy_move = parse_args([
            "warp.exe".to_string(),
            "--warp-list".to_string(),
            "--move".to_string(),
            tmp.to_string_lossy().to_string(),
            r"D:\Target".to_string(),
        ])
        .expect("TeraCopy move arguments should parse");
        assert_eq!(teracopy_move.mode.as_deref(), Some("move"));
        assert_eq!(teracopy_move.sources.len(), 2);
        assert!(teracopy_move.auto_start);

        let sync_parsed = parse_args([
            "warp.exe".to_string(),
            "--warp-list".to_string(),
            tmp.to_string_lossy().to_string(),
            r"D:\Target".to_string(),
            "--mode".to_string(),
            "sync".to_string(),
            "--auto-start".to_string(),
        ])
        .expect("should parse");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert_eq!(sync_parsed.mode.as_deref(), Some("sync"));
        assert!(!sync_parsed.auto_start);
    }

    #[test]
    fn parses_paste_clipboard_copy_move_and_empty() {
        let tmp_file = std::env::temp_dir().join(format!("warp_clip_{}.txt", std::process::id()));
        std::fs::write(&tmp_file, "ok").unwrap();
        let fstr = tmp_file.to_string_lossy().to_string();

        let copied = parse_args_with_clipboard(
            ["warp.exe".to_string(), "--paste-clipboard".to_string(), r"D:\Out".to_string()],
            || (vec![fstr.clone()], false),
        )
        .unwrap();
        assert_eq!(copied.mode.as_deref(), Some("copy"));
        assert_eq!(copied.sources, vec![fstr.clone()]);

        let moved = parse_args_with_clipboard(
            ["warp.exe".to_string(), "--paste-clipboard".to_string(), r"D:\Out".to_string()],
            || (vec![fstr.clone()], true),
        )
        .unwrap();
        assert_eq!(moved.mode.as_deref(), Some("move"));

        let _ = std::fs::remove_file(&tmp_file);

        let empty = parse_args_with_clipboard(
            ["warp.exe".to_string(), "--paste-clipboard".to_string(), r"D:\Out".to_string()],
            || (Vec::new(), false),
        )
        .unwrap();
        assert!(empty.sources.is_empty());
        assert_eq!(empty.notice.as_deref(), Some("No files in clipboard"));
    }

    #[test]
    fn parses_multi_select_source_flag() {
        let tmp_dir = std::env::temp_dir().join(format!("warp_src_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let one = tmp_dir.join("One");
        let two = tmp_dir.join("Two");
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let parsed = parse_args([
            "warp.exe".to_string(),
            "--source".to_string(),
            one.to_string_lossy().to_string(),
            two.to_string_lossy().to_string(),
            "--mode".to_string(),
            "copy".to_string(),
        ])
        .unwrap();
        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert_eq!(parsed.sources.len(), 2);
        assert_eq!(parsed.mode.as_deref(), Some("copy"));
        assert!(!parsed.auto_start);
    }

    #[test]
    fn returns_none_without_flag_or_missing_file() {
        assert!(parse_args(["warp.exe".to_string(), "--portable".to_string()]).is_none());
        assert!(parse_args([
            "warp.exe".to_string(),
            "--warp-list".to_string(),
            r"C:\definitely_missing_warp_list.txt".to_string(),
            r"D:\Dest".to_string(),
        ])
        .is_none());
    }
}
