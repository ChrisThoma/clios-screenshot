//! `clios-screenshot setup` — guided, self-verifying onboarding for all four
//! capture modes. Interactive in a terminal; in scripts (no TTY) it reports
//! status and prints fixes without prompting or changing anything.

use crate::{device, remote, window};
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::Command;

const FOCUS_STEPS: &str = r#"    1. On the iPhone or the Mac: Settings > Focus > '+' > Custom > name it 'Clios'.
    2. Settings > Focus > enable 'Share Across Devices' (syncs it to the other device)."#;

const AUTOMATION_STEPS: &str = r#"    On the iPhone, in the Shortcuts app > Automation tab > '+':
    1. Trigger: 'When Clios turns On' (under Focus); pick 'Run Immediately'.
    2. Actions, in order:
         Take Screenshot
         Copy to Clipboard
         Set Focus: turn Clios Off"#;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Mirror,
    Clipboard,
    Device,
    Remote,
}

impl Section {
    pub fn parse(s: &str) -> Option<Section> {
        match s {
            "mirror" => Some(Section::Mirror),
            "clipboard" => Some(Section::Clipboard),
            "device" => Some(Section::Device),
            "remote" => Some(Section::Remote),
            _ => None,
        }
    }
}

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Print `message`, wait for Enter. Only called when interactive.
fn pause(message: &str) {
    print!("{message} — press Enter when done... ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
}

/// Ask a yes/no question, defaulting to yes. Only called when interactive.
fn confirm(question: &str) -> bool {
    print!("{question} [Y/n] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    !line.trim().eq_ignore_ascii_case("n")
}

fn status(ok: bool, label: &str, detail: &str) {
    let mark = if ok { "✓" } else { "✗" };
    if detail.is_empty() {
        println!("  {mark} {label}");
    } else {
        println!("  {mark} {label} — {detail}");
    }
}

/// Entry point. `check_only` prints status without prompting or mutating.
/// Returns Ok(healthy) where healthy refers to the default (mirror) mode.
pub fn run(section: Option<Section>, check_only: bool) -> Result<bool, String> {
    let wizard = !check_only && interactive();
    if !check_only && !wizard {
        eprintln!("note: no terminal detected, running in check mode (no prompts, no changes)");
    }

    let run_section = |s: Section| section.is_none() || section == Some(s);
    let mut mirror_ok = true;

    if run_section(Section::Mirror) {
        println!("mirror (default mode: captures the iPhone Mirroring window)");
        mirror_ok = setup_mirror(wizard)?;
    }
    if run_section(Section::Clipboard) {
        println!("\nclipboard (--clipboard: phone screenshot arrives via Universal Clipboard)");
        setup_clipboard(wizard)?;
    }
    if run_section(Section::Device) {
        println!("\ndevice (--device: zero-tap capture over USB, works while phone is in use)");
        setup_device(wizard)?;
    }
    if run_section(Section::Remote) {
        println!("\nremote (--remote: zero-tap wireless capture via a Focus automation)");
        setup_remote(wizard)?;
    }
    Ok(mirror_ok)
}

fn setup_mirror(wizard: bool) -> Result<bool, String> {
    let mut permission = window::screen_recording_permission();
    if !permission && wizard {
        println!("  Screen Recording permission is missing. Opening System Settings —");
        println!("  add your terminal under 'Screen & System Audio Recording'.");
        let _ = Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .status();
        pause("Grant the permission (your terminal may need a restart afterwards)");
        permission = window::screen_recording_permission();
    }
    status(
        permission,
        "Screen Recording permission",
        if permission {
            ""
        } else {
            "grant it: System Settings > Privacy & Security > Screen & System Audio Recording"
        },
    );

    let win = window::find_onscreen();
    let (ready, detail) = match &win {
        Some(w) if w.name.as_deref().map(|n| n.starts_with("Welcome to")) == Some(true) => {
            (false, "iPhone Mirroring is on its first-run wizard; finish pairing in the app")
        }
        Some(_) => (true, ""),
        None => (
            false,
            "iPhone Mirroring is not running (it auto-launches on capture; run `clios-screenshot` once to pair)",
        ),
    };
    if !ready && wizard {
        let _ = Command::new("/usr/bin/open")
            .args(["-a", window::MIRRORING_APP])
            .status();
        pause("Finish iPhone Mirroring setup in the window that just opened");
    }
    let ready = ready
        || window::find_onscreen()
            .is_some_and(|w| w.name.as_deref().map(|n| !n.starts_with("Welcome to")) == Some(true));
    status(
        ready,
        "iPhone Mirroring paired",
        if ready { "" } else { detail },
    );

    if wizard && permission && ready {
        match test_capture(&[]) {
            Ok(_) => status(true, "live mirror capture", ""),
            Err(e) => status(false, "live mirror capture", &e),
        }
    }
    Ok(permission && ready)
}

fn setup_clipboard(wizard: bool) -> Result<(), String> {
    status(
        true,
        "no installation needed",
        "requires Handoff on both devices (System Settings > General > AirDrop & Handoff)",
    );
    println!("     usage: take a screenshot on the phone, tap the thumbnail, tap Copy,");
    println!("     then run: clios-screenshot --clipboard   (or --wait 30 to run it first)");
    if wizard && confirm("  Test it now? You'll copy a screenshot on your phone") {
        println!(
            "  On the phone: screenshot (side buttons) > tap thumbnail > Copy. Waiting 45s..."
        );
        match test_capture(&["--clipboard", "--wait", "45"]) {
            Ok(_) => status(true, "live clipboard capture", ""),
            Err(e) => status(false, "live clipboard capture", &e),
        }
    }
    Ok(())
}

fn setup_device(wizard: bool) -> Result<(), String> {
    let mut tool = device::find_pymobiledevice3();
    if tool.is_err()
        && wizard
        && confirm("  pymobiledevice3 is not installed. Install it via pipx?")
    {
        let have_pipx = Command::new("/usr/bin/env")
            .args(["which", "pipx"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !have_pipx {
            println!("  Installing pipx (brew)...");
            let _ = Command::new("brew").args(["install", "pipx"]).status();
        }
        println!("  Installing pymobiledevice3 (pipx)...");
        let _ = Command::new("pipx")
            .args(["install", "pymobiledevice3"])
            .status();
        tool = device::find_pymobiledevice3();
    }
    let Ok(tool) = tool else {
        status(
            false,
            "pymobiledevice3",
            "install: brew install pipx && pipx install pymobiledevice3",
        );
        return Ok(());
    };
    status(true, "pymobiledevice3", "");

    let mut connected = device::usb_device_connected(&tool);
    if !connected && wizard {
        pause("Plug the iPhone in via USB (tap Trust on the phone if asked)");
        connected = device::usb_device_connected(&tool);
    }
    status(
        connected,
        "iPhone on USB",
        if connected {
            ""
        } else {
            "plug in a cable; tap Trust on the phone if prompted"
        },
    );

    if connected && wizard {
        match test_capture(&["--device"]) {
            Ok(_) => status(true, "live device capture", ""),
            Err(e) => {
                status(false, "live device capture", &e);
                println!(
                    "     if that mentioned a tunnel: run `sudo pymobiledevice3 remote tunneld`"
                );
                println!("     in another terminal, leave it running, then retry.");
            }
        }
    } else if !wizard {
        println!("     on iOS 17+ a tunnel must be running: sudo pymobiledevice3 remote tunneld");
    }
    Ok(())
}

fn setup_remote(wizard: bool) -> Result<(), String> {
    let name = remote::trigger_shortcut_name();
    let mut have_shortcut = remote::shortcut_exists(&name)?;

    println!("  One-time pieces (Apple provides no API for the last two):");
    if !have_shortcut && wizard {
        // The Focus must exist BEFORE the shortcut is edited: the Set Focus
        // action's picker only lists modes that already exist, so doing it
        // in the other order shows a puzzling DND-only menu.
        println!("  First, the Focus itself — the shortcut's Focus picker only lists");
        println!("  modes that already exist:");
        println!("{FOCUS_STEPS}");
        pause("Create the Clios Focus (and enable Share Across Devices)");
        match generate_trigger_shortcut(&name) {
            Ok(path) => {
                println!("  Opening a ready-made '{name}' shortcut. In the dialog:");
                println!("  click 'Add Shortcut', then open it and change the action's Focus");
                println!("  from 'Do Not Disturb' to 'Clios', turning it ON.");
                let _ = Command::new("/usr/bin/open").arg(&path).status();
                pause("Add the shortcut and point it at the Clios Focus");
                have_shortcut = remote::shortcut_exists(&name)?;
            }
            Err(e) => {
                eprintln!("  (couldn't generate the shortcut automatically: {e})");
                println!("  Create it manually — Mac Shortcuts app, new shortcut named '{name}',");
                println!("  single action: Set Focus > turn Clios On.");
                println!("{FOCUS_STEPS}");
                if wizard {
                    pause("Create the Focus and the shortcut");
                    have_shortcut = remote::shortcut_exists(&name)?;
                }
            }
        }
    }
    status(
        have_shortcut,
        &format!("Mac trigger shortcut '{name}'"),
        if have_shortcut {
            ""
        } else {
            "Shortcuts app: one action, Set Focus > Clios On (run setup to auto-generate)"
        },
    );

    println!("  ✎ Clios Focus with Share Across Devices (can't be verified from here):");
    println!("{FOCUS_STEPS}");
    println!("  ✎ Phone automation (can't be verified from here):");
    println!("{AUTOMATION_STEPS}");

    if have_shortcut
        && wizard
        && confirm("  Test the full remote round trip now? (phone can stay in your pocket)")
    {
        match test_capture(&["--remote", "--wait", "45"]) {
            Ok(_) => status(
                true,
                "live remote capture (check the phone: no messages, no files, Focus off)",
                "",
            ),
            Err(e) => status(false, "live remote capture", &e),
        }
    }
    Ok(())
}

/// Minimal Shortcuts workflow: a single 'Set Focus: On' action. The Focus
/// picker defaults to Do Not Disturb; the user re-points it at Clios once
/// after import (custom Focus identifiers are device-local and can't be
/// pre-baked into the file).
const TRIGGER_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>WFWorkflowActions</key>
	<array>
		<dict>
			<key>WFWorkflowActionIdentifier</key>
			<string>is.workflow.actions.dnd.set</string>
			<key>WFWorkflowActionParameters</key>
			<dict>
				<key>Enabled</key>
				<integer>1</integer>
			</dict>
		</dict>
	</array>
	<key>WFWorkflowClientVersion</key>
	<string>1230.3</string>
	<key>WFWorkflowIcon</key>
	<dict>
		<key>WFWorkflowIconGlyphNumber</key>
		<integer>59770</integer>
		<key>WFWorkflowIconStartColor</key>
		<integer>2071128575</integer>
	</dict>
	<key>WFWorkflowImportQuestions</key>
	<array/>
	<key>WFWorkflowInputContentItemClasses</key>
	<array/>
	<key>WFWorkflowMinimumClientVersion</key>
	<integer>900</integer>
	<key>WFWorkflowMinimumClientVersionString</key>
	<string>900</string>
	<key>WFWorkflowTypes</key>
	<array/>
</dict>
</plist>
"#;

/// Write and sign the trigger shortcut; returns the signed file's path.
fn generate_trigger_shortcut(name: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir();
    let unsigned = dir.join(format!("{name}-unsigned-{}.shortcut", std::process::id()));
    let signed = dir.join(format!("{name}.shortcut"));
    std::fs::write(&unsigned, TRIGGER_PLIST).map_err(|e| e.to_string())?;
    let output = Command::new("/usr/bin/shortcuts")
        .args(["sign", "--mode", "anyone", "-i"])
        .arg(&unsigned)
        .arg("-o")
        .arg(&signed)
        .output()
        .map_err(|e| format!("Failed to run shortcuts sign: {e}"))?;
    let _ = std::fs::remove_file(&unsigned);
    if !output.status.success() {
        let _ = std::fs::remove_file(&signed);
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(signed)
}

/// Run this same binary with `args` plus a temp output path; delete the
/// artifact afterwards. Proves a mode end-to-end.
fn test_capture(args: &[&str]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::env::temp_dir().join(format!("clios-setup-test-{}.png", std::process::id()));
    let result = Command::new(exe)
        .args(args)
        .arg("-o")
        .arg(&out)
        .output()
        .map_err(|e| e.to_string())?;
    let ok = result.status.success() && out.exists();
    let _ = std::fs::remove_file(&out);
    if ok {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&result.stderr);
        Err(stderr
            .trim()
            .lines()
            .last()
            .unwrap_or("capture failed")
            .to_string())
    }
}
