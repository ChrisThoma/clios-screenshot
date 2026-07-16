//! Capturing a window to PNG via the system `screencapture` binary.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const SCREENCAPTURE: &str = "/usr/sbin/screencapture";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Capture the given window to `path` (no shadow, no camera sound).
pub fn capture_window(window_id: u32, path: &Path) -> Result<(), String> {
    let temp_path = temp_path_for(path);
    let output = Command::new(SCREENCAPTURE)
        .arg(format!("-l{window_id}"))
        .arg("-o")
        .arg("-x")
        .arg(&temp_path)
        .output()
        .map_err(|e| format!("Failed to run {SCREENCAPTURE}: {e}"))?;

    if !output.status.success() {
        let _ = std::fs::remove_file(&temp_path);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(format!(
            "screencapture failed: {}",
            if detail.is_empty() {
                "(no output)"
            } else {
                detail
            }
        ));
    }

    // screencapture can exit 0 without writing a file (e.g. Screen Recording
    // permission denied), so verify the artifact exists and is non-trivial.
    match std::fs::metadata(&temp_path) {
        Ok(meta) if meta.len() > 0 => {}
        _ => {
            let _ = std::fs::remove_file(&temp_path);
            return Err(
                "screencapture reported success but produced no image. This usually means \
             this terminal lacks Screen Recording permission. Grant it in System \
             Settings > Privacy & Security > Screen & System Audio Recording, then rerun."
                    .to_string(),
            );
        }
    }

    std::fs::rename(&temp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp_path);
        format!("Cannot move captured image to {}: {e}", path.display())
    })
}

/// Unique, non-hidden temp path next to `path` (screencapture refuses to
/// write dotfiles). Shared by every capture backend that writes files, so
/// a pre-existing destination can never be mistaken for a fresh capture.
pub(crate) fn temp_path_for(path: &Path) -> PathBuf {
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("clios-screenshot");
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    // No leading dot: screencapture refuses to write hidden files (and still
    // exits 0 while doing so).
    let temp_name = format!(
        "{stem}.tmp-{}-{}-{sequence}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    path.with_file_name(temp_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_path_is_sibling_of_destination() {
        let path = Path::new("/tmp/example.png");
        let temp = temp_path_for(path);
        assert_eq!(temp.parent(), path.parent());
        assert_ne!(temp, path);
        assert!(temp
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("example.png.tmp-"));
        assert_eq!(temp.extension().unwrap(), "png");
    }
}
