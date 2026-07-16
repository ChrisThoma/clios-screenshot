//! Remote-triggered capture: a Mac shortcut flips a dedicated Focus, Focus
//! state syncs to the phone, a phone automation takes a screenshot and puts
//! it on the clipboard, and Universal Clipboard carries it back here.
//! Leaves zero residue on the phone (no messages, no files).

use std::path::Path;
use std::process::Command;

const DEFAULT_TRIGGER_SHORTCUT: &str = "clios trigger";
// Focus state sync to the phone can take a while on a bad day, so the
// default patience is generous; progress lines keep it from feeling hung.
const DEFAULT_WAIT_SECS: u64 = 60;

const SETUP_HINT: &str = "\
One-time setup for --remote (or run `clios-screenshot setup remote` to be guided):
  1. Create a 'Clios' Focus (Settings > Focus > '+' > Custom) and enable
     'Share Across Devices'.
  2. Mac shortcut 'clios trigger': one action, Set Focus > Clios On.
  3. Shortcut 'clios shot': Set Focus > Clios Off, Wait 2s, Take Screenshot,
     Copy to Clipboard. Create it on either device; the Shortcuts library syncs.
  4. iPhone automation: When Clios turns On > Run Immediately (with 'Notify
     When Run' OFF) > run 'clios shot'.";

pub(crate) fn trigger_shortcut_name() -> String {
    std::env::var("CLIOS_SCREENSHOT_TRIGGER_SHORTCUT")
        .unwrap_or_else(|_| DEFAULT_TRIGGER_SHORTCUT.to_string())
}

/// `shortcuts run` exits 0 even for unknown shortcuts, so existence has to be
/// checked against `shortcuts list`.
pub(crate) fn shortcut_exists(name: &str) -> Result<bool, String> {
    let output = Command::new("/usr/bin/shortcuts")
        .arg("list")
        .output()
        .map_err(|e| format!("Failed to run shortcuts CLI: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "shortcuts list failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let list = String::from_utf8_lossy(&output.stdout);
    Ok(list.lines().any(|line| line.trim() == name))
}

/// Fire the trigger and wait for the screenshot to land on the clipboard.
pub fn capture_remote(path: &Path, wait: u64) -> Result<(), String> {
    let name = trigger_shortcut_name();
    if !shortcut_exists(&name)? {
        eprintln!("✗ trigger shortcut '{name}' not found");
        return Err(format!("Mac shortcut '{name}' not found.\n{SETUP_HINT}"));
    }
    eprintln!("✓ trigger shortcut '{name}' found");

    // Baseline the clipboard BEFORE firing the trigger so a fast phone
    // response can't be mistaken for the pre-existing clipboard content.
    let baseline = crate::clipboard::read_clipboard_png()?;
    eprintln!("✓ clipboard baseline taken");

    let output = Command::new("/usr/bin/shortcuts")
        .args(["run", &name])
        .output()
        .map_err(|e| format!("Failed to run shortcuts CLI: {e}"))?;
    // `shortcuts run` reports missing shortcuts on stderr with exit 0, and
    // could plausibly fail with a nonzero exit and quiet stderr — treat
    // either signal as failure so a later unrelated clipboard image can't
    // be misattributed to a trigger that never fired.
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || !stderr.trim().is_empty() {
        eprintln!("✗ trigger failed to run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = [stderr.trim(), stdout.trim()]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!(
            "Trigger shortcut '{name}' failed ({}): {}",
            output.status,
            if detail.is_empty() {
                "(no output)"
            } else {
                &detail
            }
        ));
    }
    eprintln!("✓ trigger fired (Clios Focus turned on; the phone automation takes it from here)");

    let wait = if wait == 0 { DEFAULT_WAIT_SECS } else { wait };
    eprintln!("⧗ waiting up to {wait}s for the screenshot via Universal Clipboard");
    let image = crate::clipboard::wait_for_new_image(&baseline, wait).map_err(|e| {
        format!(
            "{e}\nThe trigger fired but no screenshot came back. Check the phone-side \
             automation.\n{SETUP_HINT}"
        )
    })?;
    std::fs::write(path, image).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}
