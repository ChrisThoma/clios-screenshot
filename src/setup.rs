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
    1. Trigger: 'When Clios turns On' (under Focus); pick 'Run Immediately'
       and turn OFF 'Notify When Run' (otherwise a banner lands in every
       screenshot).
    2. On the next screen, choose the existing 'clios shot' shortcut
       (your Shortcuts library syncs from the Mac; give it a minute)."#;

/// Name of the shortcut the phone automation runs. Not configurable: it only
/// appears inside the user's Shortcuts library and the automation.
const SHOT_SHORTCUT: &str = "clios shot";

const SHOT_STEPS: &str = r#"         Set Focus: turn Clios Off   (first, so no Focus pill in the shot)
         Wait 2 seconds
         Take Screenshot
         Copy to Clipboard"#;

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
    print!("{message}, then press Enter...  ");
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
        println!("  {mark} {label}: {detail}");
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
        println!("  Screen Recording permission is missing. Opening System Settings;");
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
        // Baseline in-process BEFORE telling the user to copy; a child
        // process would baseline after the instructions, so a promptly
        // copied screenshot would be mistaken for pre-existing content.
        match crate::clipboard::read_clipboard_png() {
            Err(e) => status(false, "live clipboard capture", &e),
            Ok(baseline) => {
                println!(
                    "  On the phone: screenshot (side buttons) > tap thumbnail > Copy. Waiting 45s..."
                );
                match crate::clipboard::wait_for_new_image(&baseline, 45) {
                    Ok(_) => status(true, "live clipboard capture", ""),
                    Err(e) => status(false, "live clipboard capture", &e),
                }
            }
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
    let trigger = remote::trigger_shortcut_name();
    let mut have_trigger = remote::shortcut_exists(&trigger)?;
    let mut have_shot = remote::shortcut_exists(SHOT_SHORTCUT)?;

    println!("  One-time pieces (only the Focus and the automation lack an API):");
    if wizard && (!have_trigger || !have_shot) {
        // The Focus must exist BEFORE the shortcuts are edited: the Set Focus
        // action's picker only lists modes that already exist, so doing it
        // in the other order shows a puzzling DND-only menu.
        println!("  First, the Focus itself, because the shortcuts' Focus picker only lists");
        println!("  modes that already exist:");
        println!("{FOCUS_STEPS}");
        pause("Create the Clios Focus (and enable Share Across Devices)");
    }
    if !have_trigger && wizard {
        match generate_shortcut(&trigger, TRIGGER_PLIST) {
            Ok(path) => {
                println!("  Opening a ready-made '{trigger}' shortcut (runs on the Mac).");
                println!("  Click 'Add Shortcut', then open it and change the action's Focus");
                println!("  from 'Do Not Disturb' to 'Clios', turning it ON.");
                let _ = Command::new("/usr/bin/open").arg(&path).status();
                pause("Add the shortcut and point it at the Clios Focus");
                have_trigger = remote::shortcut_exists(&trigger)?;
            }
            Err(e) => {
                eprintln!("  (couldn't generate '{trigger}' automatically: {e})");
                println!(
                    "  Create it manually: Mac Shortcuts app, new shortcut named '{trigger}',"
                );
                println!("  single action: Set Focus > turn Clios On.");
                pause("Create the shortcut");
                have_trigger = remote::shortcut_exists(&trigger)?;
            }
        }
    }
    status(
        have_trigger,
        &format!("Mac trigger shortcut '{trigger}'"),
        if have_trigger {
            ""
        } else {
            "Shortcuts app: one action, Set Focus > Clios On (run setup to auto-generate)"
        },
    );

    if !have_shot && wizard {
        match generate_shortcut(SHOT_SHORTCUT, SHOT_PLIST) {
            Ok(path) => {
                println!("  Opening a ready-made '{SHOT_SHORTCUT}' shortcut (the phone runs this;");
                println!("  Shortcuts syncs your library to the iPhone automatically).");
                println!("  Click 'Add Shortcut', then open it and set the FIRST action's Focus");
                println!("  from 'Do Not Disturb' to 'Clios', turned OFF.");
                let _ = Command::new("/usr/bin/open").arg(&path).status();
                pause("Add the shortcut and point its Set Focus action at Clios");
                have_shot = remote::shortcut_exists(SHOT_SHORTCUT)?;
            }
            Err(e) => {
                eprintln!("  (couldn't generate '{SHOT_SHORTCUT}' automatically: {e})");
                println!("  Create it manually on either device: new shortcut named");
                println!("  '{SHOT_SHORTCUT}' with actions, in order:");
                println!("{SHOT_STEPS}");
                pause("Create the shortcut");
                have_shot = remote::shortcut_exists(SHOT_SHORTCUT)?;
            }
        }
    }
    status(
        have_shot,
        &format!("capture shortcut '{SHOT_SHORTCUT}' (runs on the phone)"),
        if have_shot {
            ""
        } else {
            "actions: Set Focus Clios Off > Wait 2s > Take Screenshot > Copy to Clipboard (run setup to auto-generate)"
        },
    );

    println!("  ✎ Clios Focus with Share Across Devices (can't be verified from here):");
    println!("{FOCUS_STEPS}");
    println!("  ✎ Phone automation (can't be verified from here):");
    println!("{AUTOMATION_STEPS}");
    if wizard && (have_shot || have_trigger) {
        pause("Set up the phone automation (check the iPhone's Shortcuts app)");
    }

    if have_trigger
        && have_shot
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

/// The shortcut the phone automation runs. Order matters: the Focus is
/// dropped FIRST (plus a 1s wait) so the Focus pill in the status bar and
/// any banner have cleared before the screenshot is taken. The screenshot
/// is wired into the clipboard action explicitly (UUID reference) so the
/// chain survives import. As with the trigger, the Set Focus action
/// defaults to Do Not Disturb and the user re-points it at Clios once —
/// custom Focus identifiers can't be pre-baked.
const SHOT_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
				<integer>0</integer>
			</dict>
		</dict>
		<dict>
			<key>WFWorkflowActionIdentifier</key>
			<string>is.workflow.actions.delay</string>
			<key>WFWorkflowActionParameters</key>
			<dict>
				<key>WFDelayTime</key>
				<integer>2</integer>
			</dict>
		</dict>
		<dict>
			<key>WFWorkflowActionIdentifier</key>
			<string>is.workflow.actions.takescreenshot</string>
			<key>WFWorkflowActionParameters</key>
			<dict>
				<key>UUID</key>
				<string>C1105E73-0000-4000-8000-000000000001</string>
			</dict>
		</dict>
		<dict>
			<key>WFWorkflowActionIdentifier</key>
			<string>is.workflow.actions.setclipboard</string>
			<key>WFWorkflowActionParameters</key>
			<dict>
				<key>WFInput</key>
				<dict>
					<key>Value</key>
					<dict>
						<key>OutputName</key>
						<string>Screenshot</string>
						<key>OutputUUID</key>
						<string>C1105E73-0000-4000-8000-000000000001</string>
						<key>Type</key>
						<string>ActionOutput</string>
					</dict>
					<key>WFSerializationType</key>
					<string>WFTextTokenAttachment</string>
				</dict>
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

/// Write and sign a shortcut; returns the signed file's path. The file name
/// becomes the shortcut's name on import.
fn generate_shortcut(name: &str, plist: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir();
    let unsigned = dir.join(format!("{name}-unsigned-{}.shortcut", std::process::id()));
    let signed = dir.join(format!("{name}.shortcut"));
    std::fs::write(&unsigned, plist).map_err(|e| e.to_string())?;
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
