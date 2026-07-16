//! Locating the iPhone Mirroring window via the CoreGraphics window list.

use crate::ffi::*;
use std::process::Command;
use std::time::{Duration, Instant};

pub const MIRRORING_APP: &str = "iPhone Mirroring";
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(300);
const LAUNCH_SETTLE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub id: u32,
    pub owner: String,
    /// Window title. Absent when the process lacks Screen Recording permission.
    pub name: Option<String>,
    pub layer: i64,
}

fn list_windows(option: CGWindowListOption) -> Vec<WindowInfo> {
    let mut windows = Vec::new();
    let key_owner = CFString::new("kCGWindowOwnerName");
    let key_name = CFString::new("kCGWindowName");
    let key_number = CFString::new("kCGWindowNumber");
    let key_layer = CFString::new("kCGWindowLayer");

    unsafe {
        let list = CGWindowListCopyWindowInfo(option, kCGNullWindowID);
        if list.is_null() {
            return windows;
        }
        for i in 0..CFArrayGetCount(list) {
            let dict = CFArrayGetValueAtIndex(list, i) as CFDictionaryRef;
            if dict.is_null() {
                continue;
            }
            let owner = cfstring_to_string(CFDictionaryGetValue(dict, key_owner.0));
            let id = cfnumber_to_i64(CFDictionaryGetValue(dict, key_number.0));
            let (Some(owner), Some(id)) = (owner, id) else {
                continue;
            };
            windows.push(WindowInfo {
                id: id as u32,
                owner,
                name: cfstring_to_string(CFDictionaryGetValue(dict, key_name.0)),
                layer: cfnumber_to_i64(CFDictionaryGetValue(dict, key_layer.0)).unwrap_or(0),
            });
        }
        CFRelease(list);
    }
    windows
}

pub(crate) fn find_onscreen() -> Option<WindowInfo> {
    list_windows(kCGWindowListOptionOnScreenOnly)
        .into_iter()
        .find(|w| w.owner == MIRRORING_APP && w.layer == 0)
}

/// True when this process can read window titles, which requires the same
/// Screen Recording permission that `screencapture` needs.
pub(crate) fn screen_recording_permission() -> bool {
    list_windows(kCGWindowListOptionOnScreenOnly)
        .iter()
        .any(|w| w.name.as_deref().is_some_and(|n| !n.is_empty()))
}

fn exists_anywhere() -> bool {
    list_windows(kCGWindowListOptionAll)
        .into_iter()
        .any(|w| w.owner == MIRRORING_APP && w.layer == 0)
}

/// Find the iPhone Mirroring window, launching the app and waiting if needed.
pub fn find_mirroring_window() -> Result<WindowInfo, String> {
    if let Some(w) = find_onscreen() {
        return Ok(w);
    }

    if exists_anywhere() {
        return Err(format!(
            "The {MIRRORING_APP} window exists but is not on screen (minimized or on \
             another Space). Bring it back with: open -a \"{MIRRORING_APP}\""
        ));
    }

    eprintln!("⧗ {MIRRORING_APP} is not running; launching it and waiting for the session");
    let launched = Command::new("/usr/bin/open")
        .args(["-g", "-a", MIRRORING_APP])
        .status();
    match launched {
        Ok(status) if status.success() => {}
        _ => {
            return Err(format!(
                "Could not launch {MIRRORING_APP}. It ships with macOS 15+ at \
                 /System/Applications/{MIRRORING_APP}.app"
            ))
        }
    }

    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(w) = find_onscreen() {
            // The window appears while the session still shows a "Connecting"
            // splash, and nothing observable via CoreGraphics distinguishes
            // that from the live mirror — give the stream a moment to start.
            std::thread::sleep(LAUNCH_SETTLE);
            return Ok(w);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    Err(format!(
        "Launched {MIRRORING_APP} but its window never appeared. Open the app manually \
         and finish pairing with your iPhone, then rerun."
    ))
}

/// Best-effort preflight warnings the capture itself can't express.
pub fn preflight_warnings(window: &WindowInfo) -> Vec<String> {
    let mut warnings = Vec::new();
    match &window.name {
        None => warnings.push(
            "Window titles are not readable, which usually means this terminal lacks \
             Screen Recording permission. If the capture comes out empty, grant it in \
             System Settings > Privacy & Security > Screen & System Audio Recording."
                .to_string(),
        ),
        Some(name) if name.starts_with("Welcome to") => warnings.push(format!(
            "{MIRRORING_APP} is still on its setup screen, so the capture will show the \
             setup dialog, not your phone. Finish setup in the app first."
        )),
        _ => {}
    }
    warnings
}
