//! `clios-screenshot setup` — guided, self-verifying onboarding for all four
//! capture modes. Interactive in a terminal; in scripts (no TTY) it reports
//! status and prints fixes without prompting or changing anything.

use crate::{device, json, remote, window};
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

    const ALL: [Section; 4] = [
        Section::Mirror,
        Section::Clipboard,
        Section::Device,
        Section::Remote,
    ];
}

/// One verifiable fact about a mode's readiness. `name` is the stable JSON
/// identifier; `label` is the human line check mode has always printed.
struct Check {
    name: &'static str,
    label: String,
    ok: bool,
    detail: String,
}

impl Check {
    fn new(name: &'static str, label: impl Into<String>, ok: bool, detail: &str) -> Check {
        Check {
            name,
            label: label.into(),
            ok,
            detail: if ok {
                String::new()
            } else {
                detail.to_string()
            },
        }
    }
}

struct ModeReport {
    mode: &'static str,
    header: &'static str,
    ready: bool,
    checks: Vec<Check>,
    /// Free-form guidance printed under the checks (and listed in JSON);
    /// covers what can't be verified from the Mac.
    notes: Vec<String>,
}

fn check_mirror() -> ModeReport {
    let permission = window::screen_recording_permission();
    let win = window::find_onscreen();
    let (paired, detail) = match &win {
        Some(w) if w.name.as_deref().map(|n| n.starts_with("Welcome to")) == Some(true) => (
            false,
            "iPhone Mirroring is on its first-run wizard; finish pairing in the app",
        ),
        Some(_) => (true, ""),
        None => (
            false,
            "iPhone Mirroring is not running (it auto-launches on capture; run `clios-screenshot` once to pair)",
        ),
    };
    ModeReport {
        mode: "mirror",
        header: "mirror (default mode: captures the iPhone Mirroring window)",
        ready: permission && paired,
        checks: vec![
            Check::new(
                "screen_recording_permission",
                "Screen Recording permission",
                permission,
                "grant it: System Settings > Privacy & Security > Screen & System Audio Recording",
            ),
            Check::new(
                "mirroring_paired",
                "iPhone Mirroring paired",
                paired,
                detail,
            ),
        ],
        notes: Vec::new(),
    }
}

fn check_clipboard() -> ModeReport {
    ModeReport {
        mode: "clipboard",
        header: "clipboard (--clipboard: phone screenshot arrives via Universal Clipboard)",
        ready: true,
        checks: vec![Check {
            name: "universal_clipboard",
            label: "no installation needed".to_string(),
            ok: true,
            detail:
                "requires Handoff on both devices (System Settings > General > AirDrop & Handoff)"
                    .to_string(),
        }],
        notes: vec![
            "     usage: take a screenshot on the phone, tap the thumbnail, tap Copy,".to_string(),
            "     then run: clios-screenshot --clipboard   (or --wait 30 to run it first)"
                .to_string(),
        ],
    }
}

/// A note, not a check: a current pymobiledevice3 makes its own tunnel, so a
/// missing tunneld is no fault.
const TUNNEL_NOTES: [&str; 2] = [
    "     tunnel error on iOS 17+? run: pipx upgrade pymobiledevice3",
    "     (versions before 10 need `sudo pymobiledevice3 remote tunneld` running in another terminal)",
];

fn check_device() -> ModeReport {
    let tool = device::find_pymobiledevice3();
    let mut checks = vec![Check::new(
        "pymobiledevice3",
        "pymobiledevice3",
        tool.is_ok(),
        "install: brew install pipx && pipx install pymobiledevice3",
    )];
    let mut ready = false;
    if let Ok(tool) = &tool {
        let connected = device::usb_device_connected(tool);
        checks.push(Check::new(
            "iphone_on_usb",
            "iPhone on USB",
            connected,
            "plug in a cable; tap Trust on the phone if prompted",
        ));
        ready = connected;
    }
    ModeReport {
        mode: "device",
        header: "device (--device: zero-tap capture over USB, works while phone is in use)",
        ready,
        checks,
        notes: TUNNEL_NOTES.map(String::from).to_vec(),
    }
}

fn check_remote() -> ModeReport {
    let trigger = remote::trigger_shortcut_name();
    // A shortcuts CLI failure shouldn't abort the whole report; surface it
    // as the check's detail instead.
    let (have_trigger, trigger_detail) = match remote::shortcut_exists(&trigger) {
        Ok(true) => (true, String::new()),
        Ok(false) => (
            false,
            "Shortcuts app: one action, Set Focus > Clios On (run setup to auto-generate)"
                .to_string(),
        ),
        Err(e) => (false, e),
    };
    let (have_shot, shot_detail) = match remote::shortcut_exists(SHOT_SHORTCUT) {
        Ok(true) => (true, String::new()),
        Ok(false) => (
            false,
            "actions: Set Focus Clios Off > Wait 2s > Take Screenshot > Copy to Clipboard (run setup to auto-generate)"
                .to_string(),
        ),
        Err(e) => (false, e),
    };
    ModeReport {
        mode: "remote",
        header: "remote (--remote: zero-tap wireless capture via a Focus automation)",
        ready: have_trigger && have_shot,
        checks: vec![
            Check {
                name: "trigger_shortcut",
                label: format!("Mac trigger shortcut '{trigger}'"),
                ok: have_trigger,
                detail: trigger_detail,
            },
            Check {
                name: "shot_shortcut",
                label: format!("capture shortcut '{SHOT_SHORTCUT}' (runs on the phone)"),
                ok: have_shot,
                detail: shot_detail,
            },
        ],
        notes: vec![
            format!("  ✎ Clios Focus with Share Across Devices (can't be verified from here):\n{FOCUS_STEPS}"),
            format!("  ✎ Phone automation (can't be verified from here):\n{AUTOMATION_STEPS}"),
        ],
    }
}

fn check_for(section: Section) -> ModeReport {
    match section {
        Section::Mirror => check_mirror(),
        Section::Clipboard => check_clipboard(),
        Section::Device => check_device(),
        Section::Remote => check_remote(),
    }
}

fn render_report_text(report: &ModeReport, first: bool) {
    if !first {
        println!();
    }
    println!("{}", report.header);
    for check in &report.checks {
        status(check.ok, &check.label, &check.detail);
    }
    for note in &report.notes {
        println!("{note}");
    }
}

fn report_to_json(report: &ModeReport) -> String {
    let checks = json::array(report.checks.iter().map(|c| {
        json::Obj::new()
            .str("name", c.name)
            .bool("ok", c.ok)
            .str("detail", &c.detail)
            .finish()
    }));
    let notes = json::array(
        report
            .notes
            .iter()
            .map(|n| format!("\"{}\"", json::escape(n))),
    );
    json::Obj::new()
        .str("mode", report.mode)
        .bool("ready", report.ready)
        .raw("checks", &checks)
        .raw("notes", &notes)
        .finish()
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

/// Entry point. `check_only` reports status without prompting or mutating,
/// as text or (with `json`) one machine-readable object. Returns Ok(healthy)
/// where healthy refers to the default (mirror) mode.
pub fn run(section: Option<Section>, check_only: bool, json_output: bool) -> Result<bool, String> {
    let wizard = !check_only && interactive();
    if !check_only && !wizard {
        eprintln!("note: no terminal detected, running in check mode (no prompts, no changes)");
    }

    if !wizard {
        let selected: Vec<Section> = Section::ALL
            .into_iter()
            .filter(|s| section.is_none() || section == Some(*s))
            .collect();
        let reports: Vec<ModeReport> = selected.iter().map(|s| check_for(*s)).collect();
        let healthy = reports
            .iter()
            .find(|r| r.mode == "mirror")
            .map(|r| r.ready)
            .unwrap_or(true);
        if json_output {
            let modes = json::array(reports.iter().map(report_to_json));
            println!(
                "{}",
                json::Obj::new()
                    .bool("ok", true)
                    .bool("healthy", healthy)
                    .raw("modes", &modes)
                    .finish()
            );
        } else {
            for (i, report) in reports.iter().enumerate() {
                render_report_text(report, i == 0);
            }
        }
        return Ok(healthy);
    }

    let run_section = |s: Section| section.is_none() || section == Some(s);
    let mut mirror_ok = true;

    if run_section(Section::Mirror) {
        println!("mirror (default mode: captures the iPhone Mirroring window)");
        mirror_ok = setup_mirror(true)?;
    }
    if run_section(Section::Clipboard) {
        println!("\nclipboard (--clipboard: phone screenshot arrives via Universal Clipboard)");
        setup_clipboard(true)?;
    }
    if run_section(Section::Device) {
        println!("\ndevice (--device: zero-tap capture over USB, works while phone is in use)");
        setup_device(true)?;
    }
    if run_section(Section::Remote) {
        println!("\nremote (--remote: zero-tap wireless capture via a Focus automation)");
        setup_remote(true)?;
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
                    "     if that mentioned a tunnel: run `pipx upgrade pymobiledevice3`, then retry."
                );
                println!(
                    "     can't upgrade? run `sudo pymobiledevice3 remote tunneld` in another"
                );
                println!("     terminal, leave it running, then retry.");
            }
        }
    } else if !wizard {
        println!("{}", TUNNEL_NOTES.join("\n"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_to_json_serializes_checks_and_notes() {
        let report = ModeReport {
            mode: "device",
            header: "device (...)",
            ready: false,
            checks: vec![
                Check::new("pymobiledevice3", "pymobiledevice3", true, "unused"),
                Check::new("iphone_on_usb", "iPhone on USB", false, "plug \"it\" in"),
            ],
            notes: vec!["line one\nline two".to_string()],
        };
        assert_eq!(
            report_to_json(&report),
            r#"{"mode":"device","ready":false,"checks":[{"name":"pymobiledevice3","ok":true,"detail":""},{"name":"iphone_on_usb","ok":false,"detail":"plug \"it\" in"}],"notes":["line one\nline two"]}"#
        );
    }

    #[test]
    fn report_to_json_handles_empty_checks() {
        let report = ModeReport {
            mode: "clipboard",
            header: "clipboard (...)",
            ready: true,
            checks: Vec::new(),
            notes: Vec::new(),
        };
        assert_eq!(
            report_to_json(&report),
            r#"{"mode":"clipboard","ready":true,"checks":[],"notes":[]}"#
        );
    }

    #[test]
    fn check_new_clears_detail_when_ok() {
        let check = Check::new("x", "X", true, "irrelevant");
        assert!(check.detail.is_empty());
        let check = Check::new("x", "X", false, "needed");
        assert_eq!(check.detail, "needed");
    }
}
