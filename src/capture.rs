//! Capturing a window to PNG via the system `screencapture` binary.

use std::path::Path;
use std::process::Command;

const SCREENCAPTURE: &str = "/usr/sbin/screencapture";

/// Capture the given window to `path` (no shadow, no camera sound).
pub fn capture_window(window_id: u32, path: &Path) -> Result<(), String> {
    let output = Command::new(SCREENCAPTURE)
        .arg(format!("-l{window_id}"))
        .arg("-o")
        .arg("-x")
        .arg(path)
        .output()
        .map_err(|e| format!("Failed to run {SCREENCAPTURE}: {e}"))?;

    if !output.status.success() {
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
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > 0 => Ok(()),
        _ => Err(
            "screencapture reported success but produced no image. This usually means \
             this terminal lacks Screen Recording permission — grant it in System \
             Settings > Privacy & Security > Screen & System Audio Recording, then rerun."
                .to_string(),
        ),
    }
}
