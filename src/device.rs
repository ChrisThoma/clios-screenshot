//! Direct capture from a USB-connected device via pymobiledevice3
//! (optional runtime dependency). Works while the phone is unlocked and
//! in use — no mirroring involved, native device resolution.

use std::path::{Path, PathBuf};
use std::process::Command;

const INSTALL_HINT: &str =
    "Install it with: brew install pipx && pipx install pymobiledevice3 (then rerun)";

/// Locate pymobiledevice3, checking PATH and pipx's default bin dir.
pub(crate) fn find_pymobiledevice3() -> Result<PathBuf, String> {
    let candidates = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default();
    for dir in candidates {
        let candidate = dir.join("pymobiledevice3");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let pipx_bin = Path::new(&home).join(".local/bin/pymobiledevice3");
        if pipx_bin.is_file() {
            return Ok(pipx_bin);
        }
    }
    Err(format!(
        "pymobiledevice3 not found; --device needs it. {INSTALL_HINT}"
    ))
}

/// Map pymobiledevice3's failure output to an actionable message.
fn diagnose(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("nodeviceconnected")
        || lower.contains("no device")
        || lower.contains("not connected")
    {
        return "No iPhone detected over USB. Plug the phone in with a cable and unlock it \
                once to confirm Trust if prompted."
            .to_string();
    }
    if lower.contains("tunneld") || lower.contains("tunnel") || lower.contains("rsd") {
        return "Developer services on iOS 17+ need a tunnel. In another terminal run: \
                sudo pymobiledevice3 remote tunneld   (leave it running), then retry."
            .to_string();
    }
    if lower.contains("developer mode") || lower.contains("developermode") {
        return "Developer Mode is off on the phone: Settings > Privacy & Security > \
                Developer Mode, enable and reboot the phone."
            .to_string();
    }
    if lower.contains("devicenotfound") || lower.contains("passcode") || lower.contains("trust") {
        return "The phone hasn't trusted this Mac. Unlock the phone with it plugged in \
                and tap Trust."
            .to_string();
    }
    if lower.contains("ddi") || lower.contains("disk image") || lower.contains("mounter") {
        return "The developer disk image isn't mounted. Run: pymobiledevice3 mounter \
                auto-mount   (or open the device once in Xcode), then retry."
            .to_string();
    }
    format!(
        "pymobiledevice3 failed:\n{}",
        stderr
            .trim()
            .lines()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    )
}

/// True when pymobiledevice3 sees at least one USB-connected device.
pub(crate) fn usb_device_connected(tool: &Path) -> bool {
    Command::new(tool)
        .args(["usbmux", "list"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let stdout = String::from_utf8_lossy(&o.stdout);
            stdout.trim() != "[]" && !stdout.trim().is_empty()
        })
        .unwrap_or(false)
}

/// Capture a native-resolution screenshot from the USB-connected device.
pub fn capture_device(path: &Path) -> Result<(), String> {
    let tool = find_pymobiledevice3()?;
    // Write to a fresh temp file and rename on success; validating the
    // final destination directly would let a pre-existing file at `path`
    // pass as a new capture if the tool exits 0 without writing.
    let temp_path = crate::capture::temp_path_for(path);
    let output = Command::new(&tool)
        .args(["developer", "dvt", "screenshot"])
        .arg(&temp_path)
        .output()
        .map_err(|e| format!("Failed to run {}: {e}", tool.display()))?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let _ = std::fs::remove_file(&temp_path);
        return Err(diagnose(&stderr));
    }
    match std::fs::metadata(&temp_path) {
        Ok(meta) if meta.len() > 0 => {}
        _ => {
            let _ = std::fs::remove_file(&temp_path);
            return Err(diagnose(&stderr));
        }
    }
    std::fs::rename(&temp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp_path);
        format!("Cannot move captured image to {}: {e}", path.display())
    })
}
