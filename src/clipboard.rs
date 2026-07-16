//! Saving an image from the macOS clipboard, including waiting for a new one
//! to arrive over Universal Clipboard.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// AppleScript that coerces the clipboard to PNG and writes it to argv[1].
/// Fails (non-zero osascript exit) when the clipboard holds no image.
const DUMP_SCRIPT: &str = r#"
on run argv
    set png to the clipboard as «class PNGf»
    set f to open for access POSIX file (item 1 of argv) with write permission
    set eof f to 0
    write png to f
    close access f
end run
"#;

/// Read the clipboard image as PNG bytes, or None if the clipboard holds no image.
pub fn read_clipboard_png() -> Result<Option<Vec<u8>>, String> {
    let tmp = std::env::temp_dir().join(format!("clios-clipboard-{}.png", std::process::id()));
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", DUMP_SCRIPT])
        .arg(&tmp)
        .output()
        .map_err(|e| format!("Failed to run osascript: {e}"))?;

    let result = if output.status.success() {
        std::fs::read(&tmp)
            .map(Some)
            .map_err(|e| format!("Cannot read clipboard temp file: {e}"))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // "Can't make some data into the expected type" = no image on the
        // clipboard; anything else is a real failure worth surfacing.
        if stderr.contains("-1700") || stderr.contains("expected type") {
            Ok(None)
        } else {
            Err(format!("osascript failed: {}", stderr.trim()))
        }
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Poll until an image different from `baseline` appears on the clipboard.
/// Progress goes to stderr so a long wait doesn't look like a hang; stdout
/// stays reserved for the saved-path contract.
pub fn wait_for_new_image(baseline: &Option<Vec<u8>>, wait: u64) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(wait);
    let mut next_tick = start + Duration::from_secs(5);
    loop {
        let now = Instant::now();
        if now >= deadline {
            eprintln!("✗ nothing arrived within {wait}s");
            return Err(format!(
                "No new clipboard image appeared within {wait}s. On your iPhone: \
                 take a screenshot (side buttons), tap the thumbnail, tap Copy. \
                 Both devices need Handoff enabled for Universal Clipboard."
            ));
        }
        if now >= next_tick {
            let left = (deadline - now).as_secs();
            eprintln!("  … still waiting ({left}s left)");
            next_tick = now + Duration::from_secs(5);
        }
        std::thread::sleep(POLL_INTERVAL);
        match read_clipboard_png()? {
            Some(bytes) if baseline.as_ref() != Some(&bytes) => {
                eprintln!(
                    "✓ image arrived after {:.1}s",
                    start.elapsed().as_secs_f32()
                );
                return Ok(bytes);
            }
            _ => continue,
        }
    }
}

/// Save the clipboard image to `path`. With `wait` > 0, poll until an image
/// *different from the one present at start* appears (Universal Clipboard
/// delivery from the phone), then save that.
pub fn capture_clipboard(path: &Path, wait: u64) -> Result<(), String> {
    let baseline = read_clipboard_png()?;

    let image = if wait == 0 {
        baseline.ok_or(
            "No image on the clipboard. On your iPhone: take a screenshot, tap the \
             thumbnail, then Copy (Universal Clipboard brings it here), or pass \
             --wait 30 to let me wait for it.",
        )?
    } else {
        eprintln!(
            "⧗ waiting up to {wait}s for a new clipboard image (on the phone: \
             screenshot, tap thumbnail, Copy)"
        );
        wait_for_new_image(&baseline, wait)?
    };

    std::fs::write(path, image).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}
