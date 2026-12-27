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
        return "Developer services on iOS 17+ need a tunnel, which pymobiledevice3 10 and \
                later makes on its own. Run: pipx upgrade pymobiledevice3, then retry. If you \
                can't upgrade, run this in another terminal and leave it running: \
                sudo pymobiledevice3 remote tunneld"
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

/// True when a device with exactly this udid shows up in `usbmux list`.
pub(crate) fn udid_connected(tool: &Path, udid: &str) -> bool {
    Command::new(tool)
        .args(["usbmux", "list"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let stdout = String::from_utf8_lossy(&o.stdout);
            split_top_level_objects(&stdout)
                .iter()
                .any(|obj| extract_string_field(obj, "Identifier").as_deref() == Some(udid))
        })
        .unwrap_or(false)
}

/// Capture a native-resolution screenshot from the USB-connected device.
/// `udid` targets a specific device when several are plugged in.
pub fn capture_device(path: &Path, udid: Option<&str>) -> Result<(), String> {
    let tool = find_pymobiledevice3()?;
    // Write to a fresh temp file and rename on success; validating the
    // final destination directly would let a pre-existing file at `path`
    // pass as a new capture if the tool exits 0 without writing.
    let temp_path = crate::capture::temp_path_for(path);
    let mut command = Command::new(&tool);
    command.args(["developer", "dvt", "screenshot"]);
    if let Some(udid) = udid {
        command.args(["--udid", udid]);
    }
    let output = command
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

/// The raw JSON array `pymobiledevice3 usbmux list` prints. Passed through
/// verbatim for `devices --json`; the extractors below only serve the
/// human-readable rendering.
pub fn list_devices_raw() -> Result<String, String> {
    let tool = find_pymobiledevice3()
        .map_err(|_| format!("pymobiledevice3 not found; `devices` needs it. {INSTALL_HINT}"))?;
    let output = Command::new(&tool)
        .args(["usbmux", "list"])
        .output()
        .map_err(|e| format!("Failed to run {}: {e}", tool.display()))?;
    if !output.status.success() {
        return Err(diagnose(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Split a JSON array of objects into the objects' source slices. Depth
/// counting is string-aware, so braces inside quoted values don't confuse
/// it. Good enough for usbmux's flat lockdown-info objects.
pub(crate) fn split_top_level_objects(json_array: &str) -> Vec<&str> {
    let bytes = json_array.as_bytes();
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(s) = start.take() {
                        objects.push(&json_array[s..=i]);
                    }
                }
            }
            _ => {}
        }
    }
    objects
}

/// Pull `"key": "value"` out of a flat JSON object, unescaping the common
/// sequences. Returns None for missing or non-string values.
pub(crate) fn extract_string_field(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let after_key = &obj[obj.find(&needle)? + needle.len()..];
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let inner = after_colon.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"[
        {"Identifier": "00008120-AAA", "DeviceName": "Chris's \"work\" iPhone", "ProductType": "iPhone15,2", "ProductVersion": "18.5", "ConnectionType": "USB"},
        {"Identifier": "00008120-BBB", "DeviceName": "Spare", "ProductType": "iPhone12,8", "ProductVersion": "17.0", "ConnectionType": "Network"}
    ]"#;

    /// A fake pymobiledevice3 that prints `stdout` for any invocation.
    fn shim_tool(name: &str, stdout: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("clios-device-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pymobiledevice3");
        std::fs::write(&path, format!("#!/bin/sh\ncat <<'EOF'\n{stdout}\nEOF\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn tunnel_errors_suggest_upgrading_before_tunneld() {
        let message = diagnose("ERROR Unable to connect to Tunneld");
        // errors.rs keys the tunnel_required code on this phrase.
        assert!(message.contains("need a tunnel"));
        // setup shows only the last line of a failure.
        assert_eq!(message.lines().count(), 1);
        let upgrade = message.find("pipx upgrade pymobiledevice3").unwrap();
        let tunneld = message.find("sudo pymobiledevice3 remote tunneld").unwrap();
        assert!(upgrade < tunneld);
    }

    #[test]
    fn udid_connected_matches_the_exact_identifier() {
        let tool = shim_tool("udid-two", FIXTURE);
        assert!(udid_connected(&tool, "00008120-AAA"));
        assert!(udid_connected(&tool, "00008120-BBB"));
        assert!(!udid_connected(&tool, "00008120-CCC"));
        assert!(
            !udid_connected(&tool, "00008120"),
            "prefixes must not match"
        );
        let _ = std::fs::remove_dir_all(tool.parent().unwrap());
    }

    #[test]
    fn udid_connected_is_false_with_no_devices_or_no_tool() {
        let tool = shim_tool("udid-empty", "[]");
        assert!(!udid_connected(&tool, "00008120-AAA"));
        let _ = std::fs::remove_dir_all(tool.parent().unwrap());
        assert!(!udid_connected(
            Path::new("/nonexistent/pmd3"),
            "00008120-AAA"
        ));
    }

    #[test]
    fn splits_objects_despite_quoted_braces() {
        let tricky = r#"[{"DeviceName": "brace } inside"}, {"DeviceName": "two"}]"#;
        assert_eq!(split_top_level_objects(tricky).len(), 2);
    }

    #[test]
    fn splits_fixture_into_two_devices() {
        let objects = split_top_level_objects(FIXTURE);
        assert_eq!(objects.len(), 2);
        assert!(objects[0].contains("00008120-AAA"));
        assert!(objects[1].contains("00008120-BBB"));
    }

    #[test]
    fn empty_array_has_no_objects() {
        assert!(split_top_level_objects("[]").is_empty());
        assert!(split_top_level_objects("").is_empty());
    }

    #[test]
    fn extracts_fields_with_escapes() {
        let objects = split_top_level_objects(FIXTURE);
        assert_eq!(
            extract_string_field(objects[0], "DeviceName").as_deref(),
            Some("Chris's \"work\" iPhone")
        );
        assert_eq!(
            extract_string_field(objects[0], "Identifier").as_deref(),
            Some("00008120-AAA")
        );
        assert_eq!(extract_string_field(objects[0], "Missing"), None);
        assert_eq!(
            extract_string_field(objects[1], "ConnectionType").as_deref(),
            Some("Network")
        );
    }
}
