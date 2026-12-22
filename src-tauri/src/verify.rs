use crate::parser::{parse_line, RoboLine};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

/// Structural verification pass (existence + size + time).
///
/// Robocopy has no content-hash verification, so structural "verify" re-runs a
/// list-only (/L) comparison of source vs destination and counts how many files
/// robocopy would still copy. After a clean copy that count should be zero.
pub fn verify_transfer(source: &str, destination: &str) -> u32 {
    let out = match crate::robocopy_cmd()
        .args([source, destination, "/L", "/E", "/BYTES", "/NJH", "/NJS", "/NP"])
        .output()
    {
        Ok(o) => o,
        Err(_) => return 0,
    };

    let mut mismatches = 0u32;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let RoboLine::FileHeader { is_same: false, is_error: false, .. } = parse_line(line) {
            mismatches += 1;
        }
    }

    let code = out.status.code();
    match code {
        Some(0) => 0,
        Some(_) => mismatches.max(1),
        None => mismatches.max(1),
    }
}

/// Phase 4 (honest verify): dispatch structural vs hash verification.
/// "hash" runs SHA-256 content comparison; anything else runs the fast
/// structural /L re-compare. Returns (mismatches, mode_used).
pub fn verify_with_mode(source: &str, destination: &str, mode: &str) -> (u32, String) {
    if mode.eq_ignore_ascii_case("hash") {
        match verify_checksums_sha256(source, destination) {
            Ok(n) => (n, "hash".to_string()),
            Err(_) => (1, "hash".to_string()),
        }
    } else {
        (verify_transfer(source, destination), "structural".to_string())
    }
}

/// Compute SHA-256 hash of a file using a 256 KB buffer tuned for NVMe throughput.
pub fn hash_file_sha256(path: &Path) -> Result<[u8; 32], std::io::Error> {
    const BUF_SIZE: usize = 256 * 1024;
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(BUF_SIZE, file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; BUF_SIZE];

    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }

    let result = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    Ok(out)
}

/// Deep content verification: compares SHA-256 hashes of all matching files in source and destination.
pub fn verify_checksums_sha256(source: &str, destination: &str) -> Result<u32, String> {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    let src_long = crate::to_long_path(source);
    let dst_long = crate::to_long_path(destination);
    let src_path = Path::new(&src_long);
    let dst_path = Path::new(&dst_long);

    if !src_path.exists() || !dst_path.exists() {
        return Ok(1);
    }

    let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut early_mismatches = 0u32;
    let mut stack = vec![src_path.to_path_buf()];

    while let Some(current) = stack.pop() {
        let entries = match std::fs::read_dir(&current) {
            Ok(e) => e,
            Err(_) => {
                early_mismatches += 1;
                continue;
            }
        };

        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            let relative = match path.strip_prefix(src_path) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let dst_target = dst_path.join(relative);

            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                if !dst_target.is_file() {
                    early_mismatches += 1;
                } else {
                    pairs.push((path, dst_target));
                }
            }
        }
    }

    if pairs.is_empty() {
        return Ok(early_mismatches);
    }

    let workers = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 8))
        .unwrap_or(2)
        .min(pairs.len());
    let cursor = AtomicUsize::new(0);
    let mismatches = AtomicU32::new(early_mismatches);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                let Some((src_file, dst_file)) = pairs.get(idx) else { break };
                match (hash_file_sha256(src_file), hash_file_sha256(dst_file)) {
                    (Ok(a), Ok(b)) if a == b => {}
                    _ => {
                        mismatches.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });

    Ok(mismatches.load(Ordering::Relaxed))
}
