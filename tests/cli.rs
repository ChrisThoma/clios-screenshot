//! End-to-end CLI tests. External tools are faked with PATH shims (see
//! tests/common); modes that shell out to absolute system paths (mirror,
//! clipboard, remote) are covered by unit tests and the manual checklist.

mod common;

use common::json_check::must_parse;
use common::{run, set_mtime_past, write_fake_png, Sandbox};
use std::path::Path;

const ONE_DEVICE: &str = r#"[{"Identifier": "00008120-001A2B3C4D5E6F01", "DeviceName": "Chris's iPhone", "ProductType": "iPhone15,2", "ProductVersion": "18.5", "ConnectionType": "USB"}]"#;

// --- v0.3 plain-text contract regressions -------------------------------

#[test]
fn plain_device_capture_prints_exactly_one_absolute_path() {
    let sb = Sandbox::new("plain-capture");
    sb.install_pmd3_success_shim(1179, 2556, ONE_DEVICE);

    let out = run(sb.cmd().arg("--device"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 1, "stdout: {}", out.stdout);
    let path = Path::new(lines[0]);
    assert!(path.is_absolute());
    assert!(path.is_file(), "reported path should exist: {}", lines[0]);
    let name = path.file_name().unwrap().to_string_lossy();
    assert!(name.starts_with("clios-screenshot-") && name.ends_with(".png"));
    assert!(
        path.starts_with(&sb.shots),
        "should land in CLIOS_SCREENSHOT_DIR"
    );
}

#[test]
fn plain_device_failure_reports_error_on_stderr_only() {
    let sb = Sandbox::new("plain-failure");
    sb.install_pmd3_failing_shim("NoDeviceConnectedError");

    let out = run(sb.cmd().arg("--device"));
    assert!(!out.status.success());
    assert_eq!(out.stdout, "", "stdout must stay clean on failure");
    assert!(out.stderr.contains("error:"), "stderr: {}", out.stderr);
    assert!(
        out.stderr.contains("No iPhone detected over USB"),
        "diagnosis should surface: {}",
        out.stderr
    );
}

#[test]
fn output_flag_writes_to_exact_path() {
    let sb = Sandbox::new("output-flag");
    sb.install_pmd3_success_shim(100, 200, ONE_DEVICE);
    let target = sb.root.join("shot.png");

    let out = run(sb.cmd().args(["--device", "-o"]).arg(&target));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert_eq!(out.stdout.trim(), target.to_string_lossy());
    assert!(target.is_file());
}

#[test]
fn last_prints_newest_screenshot() {
    let sb = Sandbox::new("last-newest");
    let old = sb.shots.join("clios-screenshot-old.png");
    let new = sb.shots.join("clios-screenshot-new.png");
    write_fake_png(&old, 10, 10);
    write_fake_png(&new, 10, 10);
    set_mtime_past(&old, "202001010000");

    let out = run(sb.cmd().arg("--last"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert_eq!(
        out.stdout.trim(),
        new.canonicalize().unwrap().to_string_lossy()
    );
}

#[test]
fn last_ignores_non_matching_files() {
    let sb = Sandbox::new("last-filter");
    write_fake_png(&sb.shots.join("unrelated.png"), 10, 10);
    write_fake_png(&sb.shots.join("clios-screenshot-only.png"), 10, 10);
    set_mtime_past(&sb.shots.join("clios-screenshot-only.png"), "202001010000");

    let out = run(sb.cmd().arg("--last"));
    assert!(out.status.success());
    assert!(out.stdout.trim().ends_with("clios-screenshot-only.png"));
}

#[test]
fn last_ignores_directory_decoys() {
    let sb = Sandbox::new("last-dir-decoy");
    let real = sb.shots.join("clios-screenshot-real.png");
    write_fake_png(&real, 10, 10);
    set_mtime_past(&real, "202001010000");
    // Newer than the real file, but a directory must never be "the newest
    // screenshot".
    std::fs::create_dir(sb.shots.join("clios-screenshot-decoy.png")).unwrap();

    let out = run(sb.cmd().arg("--last"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(out.stdout.trim().ends_with("clios-screenshot-real.png"));
}

#[test]
fn last_fails_on_empty_dir() {
    let sb = Sandbox::new("last-empty");
    let out = run(sb.cmd().arg("--last"));
    assert!(!out.status.success());
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("No clios-screenshot-*.png files"));
}

#[test]
fn unknown_argument_is_a_usage_error() {
    let sb = Sandbox::new("unknown-arg");
    let out = run(sb.cmd().arg("--bogus"));
    assert!(!out.status.success());
    assert!(out.stderr.contains("Unknown argument"));
}

#[test]
fn wait_rejected_outside_clipboard_and_remote() {
    let sb = Sandbox::new("wait-conflict");
    let out = run(sb.cmd().args(["--device", "--wait", "5"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("--wait only applies"));
}

#[test]
fn help_and_version_exit_zero() {
    let sb = Sandbox::new("help-version");
    let help = run(sb.cmd().arg("--help"));
    assert!(help.status.success());
    assert!(help.stdout.contains("USAGE"));

    let version = run(sb.cmd().arg("--version"));
    assert!(version.status.success());
    assert!(version.stdout.starts_with("clios-screenshot "));
}

#[test]
fn config_dir_persists_and_is_used_for_captures() {
    let sb = Sandbox::new("config-dir");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);
    let configured = sb.root.join("configured-shots");

    let set = run(sb.cmd().env_remove("CLIOS_SCREENSHOT_DIR").args([
        "config",
        "dir",
        configured.to_str().unwrap(),
    ]));
    assert!(set.status.success(), "stderr: {}", set.stderr);

    let out = run(sb.cmd().env_remove("CLIOS_SCREENSHOT_DIR").arg("--device"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(
        out.stdout
            .trim()
            .starts_with(&*configured.canonicalize().unwrap().to_string_lossy()),
        "capture should honor configured dir: {}",
        out.stdout
    );
}

#[test]
fn config_json_reports_destination_layers() {
    let sb = Sandbox::new("config-json");
    let out = run(sb.cmd().args(["config", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    let shots = sb.shots.to_string_lossy();
    assert_eq!(v.str("env_dir"), shots);
    assert_eq!(v.str("effective_dir"), shots, "env var wins");
    assert!(v.get("configured_dir").is_none(), "nothing configured yet");
}

#[test]
fn config_dir_json_success_and_usage_error() {
    let sb = Sandbox::new("config-json-dir");
    let dir = sb.root.join("cfg-shots");
    let set = run(sb
        .cmd()
        .args(["config", "dir", dir.to_str().unwrap(), "--json"]));
    assert!(set.status.success(), "stderr: {}", set.stderr);
    let v = must_parse(set.stdout.trim());
    assert!(v.bool("ok"));
    assert_eq!(v.str("dir"), dir.canonicalize().unwrap().to_string_lossy());

    let bad = run(sb.cmd().args(["config", "bogus", "--json"]));
    assert!(!bad.status.success());
    let v = must_parse(bad.stdout.trim());
    assert_eq!(v.str("code"), "usage");
    assert!(v.str("message").contains("config [dir <path>]"));
    assert!(
        bad.stderr.contains("error:"),
        "error still mirrored to stderr"
    );
}

// --- --json output --------------------------------------------------------

#[test]
fn json_capture_success_reports_full_metadata() {
    let sb = Sandbox::new("json-success");
    sb.install_pmd3_success_shim(1179, 2556, ONE_DEVICE);

    let out = run(sb.cmd().args(["--device", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    assert_eq!(v.str("mode"), "device");
    let path = Path::new(v.str("path"));
    assert!(path.is_absolute() && path.is_file());
    assert_eq!(v.u64("width"), 1179);
    assert_eq!(v.u64("height"), 2556);
    assert_eq!(v.u64("bytes"), std::fs::metadata(path).unwrap().len());
    let created = v.str("created_at");
    assert!(
        created.len() == 20 && created.ends_with('Z') && created.contains('T'),
        "created_at should be ISO8601: {created}"
    );
    assert!(v.get("duration_ms").is_some());
}

#[test]
fn json_capture_failure_reports_stable_code() {
    let sb = Sandbox::new("json-tunnel");
    sb.install_pmd3_failing_shim("ERROR RemoteServiceDiscoveryService requires tunnel");

    let out = run(sb.cmd().args(["--device", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert!(!v.bool("ok"));
    assert_eq!(v.str("code"), "tunnel_required");
    assert!(!v.bool("retryable"));
    assert!(v.str("message").contains("tunnel"));
    let hint = v.str("hint");
    assert!(
        hint.starts_with("run: pipx upgrade pymobiledevice3"),
        "upgrading comes first: {hint}"
    );
    assert!(hint.contains("sudo pymobiledevice3 remote tunneld"));
    assert!(
        out.stderr.contains("error:"),
        "error still mirrored to stderr"
    );
}

#[test]
fn json_reports_tool_missing_without_shim() {
    let sb = Sandbox::new("json-no-tool");
    let out = run(sb.cmd().args(["--device", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "tool_missing");
    assert!(!v.bool("retryable"));
}

#[test]
fn json_usage_error_is_structured() {
    let sb = Sandbox::new("json-usage");
    let out = run(sb.cmd().args(["--device", "--wait", "5", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "usage");
    assert!(v.str("message").contains("--wait only applies"));
}

#[test]
fn json_last_reports_file_metadata_without_mode() {
    let sb = Sandbox::new("json-last");
    let shot = sb.shots.join("clios-screenshot-x.png");
    write_fake_png(&shot, 828, 1792);

    let out = run(sb.cmd().args(["--last", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    assert!(v.get("mode").is_none(), "--last has no capture mode");
    assert_eq!(v.u64("width"), 828);
    assert_eq!(v.u64("height"), 1792);
    assert!(v.str("path").ends_with("clios-screenshot-x.png"));
    assert!(v.str("created_at").ends_with('Z'));
}

#[test]
fn json_last_failure_on_empty_dir() {
    let sb = Sandbox::new("json-last-empty");
    let out = run(sb.cmd().args(["--last", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "no_screenshots");
}

#[test]
fn plain_capture_warns_on_non_png_output() {
    let sb = Sandbox::new("plain-non-png");
    sb.install_shim(
        "pymobiledevice3",
        r#"if [ "$1" = "usbmux" ]; then echo '[{"Identifier": "X"}]'; exit 0; fi
for a in "$@"; do path="$a"; done
echo "not a png" > "$path"
"#,
    );
    let out = run(sb.cmd().arg("--device"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(out.stderr.contains("does not look like a PNG"));
}

// --- --label / --delay ----------------------------------------------------

#[test]
fn label_lands_in_filename_and_last_finds_it() {
    let sb = Sandbox::new("label-roundtrip");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb
        .cmd()
        .args(["--device", "--label", "Login Error!", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("label"), "login-error");
    let name = Path::new(v.str("path"))
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with("clios-screenshot-login-error-"),
        "label should follow the prefix: {name}"
    );

    let last = run(sb.cmd().arg("--last"));
    assert!(last.status.success());
    assert_eq!(
        last.stdout.trim(),
        v.str("path"),
        "--last must still match labeled files"
    );
}

#[test]
fn invalid_label_is_a_usage_error() {
    let sb = Sandbox::new("label-invalid");
    let out = run(sb.cmd().args(["--device", "--label", "!!!", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "usage");
    assert!(v.str("message").contains("--label"));
}

#[test]
fn label_with_last_is_a_usage_error() {
    let sb = Sandbox::new("label-last");
    let out = run(sb.cmd().args(["--last", "--label", "x"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("--label does not apply to --last"));
}

#[test]
fn delay_waits_before_capturing() {
    let sb = Sandbox::new("delay");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let start = std::time::Instant::now();
    let out = run(sb.cmd().args(["--device", "--delay", "0.6"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(
        start.elapsed() >= std::time::Duration::from_millis(600),
        "capture should wait for --delay"
    );
}

#[test]
fn negative_delay_is_a_usage_error() {
    let sb = Sandbox::new("delay-negative");
    let out = run(sb.cmd().args(["--device", "--delay", "-1"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("--delay expects"));
}

#[test]
fn oversized_time_values_are_usage_errors_not_panics() {
    let sb = Sandbox::new("time-bounds");
    let delay = run(sb.cmd().args(["--device", "--delay", "1e100", "--json"]));
    assert!(!delay.status.success());
    let v = must_parse(delay.stdout.trim());
    assert_eq!(v.str("code"), "usage", "a panic would leave stdout empty");

    let wait = run(sb
        .cmd()
        .args(["--clipboard", "--wait", "18446744073709551615", "--json"]));
    assert!(!wait.status.success());
    assert_eq!(must_parse(wait.stdout.trim()).str("code"), "usage");

    let interval = run(sb
        .cmd()
        .args(["--device", "--count", "2", "--interval", "1e100"]));
    assert!(!interval.status.success());
    assert!(interval.stderr.contains("--interval expects"));
}

// --- --count / --interval ---------------------------------------------------

#[test]
fn count_streams_one_path_per_line() {
    let sb = Sandbox::new("count-plain");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let start = std::time::Instant::now();
    let out = run(sb
        .cmd()
        .args(["--device", "--count", "3", "--interval", "0.2"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(
        start.elapsed() >= std::time::Duration::from_millis(400),
        "two 0.2s intervals should elapse"
    );
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "stdout: {}", out.stdout);
    let unique: std::collections::HashSet<&str> = lines.iter().copied().collect();
    assert_eq!(unique.len(), 3, "paths must be distinct");
    for line in &lines {
        assert!(
            Path::new(line).is_file(),
            "each line is a saved file: {line}"
        );
    }
}

#[test]
fn count_json_reports_captures_array() {
    let sb = Sandbox::new("count-json");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb
        .cmd()
        .args(["--device", "--count", "3", "--interval", "0.1", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 1, "json mode emits a single object");
    let v = must_parse(lines[0]);
    assert!(v.bool("ok"));
    assert_eq!(v.str("mode"), "device");
    assert_eq!(v.u64("count"), 3);
    let captures = v.arr("captures");
    assert_eq!(captures.len(), 3);
    for c in captures {
        assert!(Path::new(c.str("path")).is_file());
        assert_eq!(c.u64("width"), 10);
        assert!(c.get("created_at").is_some());
    }
}

#[test]
fn count_mid_burst_failure_keeps_completed_captures() {
    let sb = Sandbox::new("count-midburst");
    // Succeeds twice, then fails: a counter file tracks screenshot calls.
    let fixture = sb.root.join("fixture.png");
    write_fake_png(&fixture, 10, 10);
    let counter = sb.root.join("calls");
    sb.install_shim(
        "pymobiledevice3",
        &format!(
            r#"if [ "$1" = "usbmux" ]; then echo '[{{"Identifier": "X"}}]'; exit 0; fi
calls=$(cat "{counter}" 2>/dev/null || echo 0)
calls=$((calls + 1))
echo "$calls" > "{counter}"
if [ "$calls" -gt 2 ]; then echo "NoDeviceConnectedError" >&2; exit 1; fi
for a in "$@"; do path="$a"; done
cp "{fixture}" "$path"
"#,
            counter = counter.display(),
            fixture = fixture.display(),
        ),
    );

    // Plain mode: the two completed paths are already on stdout.
    let out = run(sb
        .cmd()
        .args(["--device", "--count", "3", "--interval", "0.1"]));
    assert!(!out.status.success());
    assert_eq!(out.stdout.lines().count(), 2, "stdout: {}", out.stdout);
    assert!(out.stderr.contains("error:"));

    // JSON mode: failure object carries the completed captures.
    std::fs::remove_file(&counter).unwrap();
    let out = run(sb
        .cmd()
        .args(["--device", "--count", "3", "--interval", "0.1", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert!(!v.bool("ok"));
    assert_eq!(v.str("code"), "no_device");
    assert_eq!(v.arr("captures").len(), 2);
}

#[test]
fn count_rejected_for_clipboard_and_remote() {
    let sb = Sandbox::new("count-conflicts");
    let clip = run(sb.cmd().args(["--clipboard", "--count", "2"]));
    assert!(!clip.status.success());
    assert!(clip.stderr.contains("--count only applies"));

    let remote = run(sb.cmd().args(["--remote", "--count", "2", "--json"]));
    assert!(!remote.status.success());
    let v = must_parse(remote.stdout.trim());
    assert_eq!(v.str("code"), "usage");
}

#[test]
fn interval_without_count_is_a_usage_error() {
    let sb = Sandbox::new("interval-alone");
    let out = run(sb.cmd().args(["--device", "--interval", "1"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("--interval requires --count"));
}

// --- setup --check --json ---------------------------------------------------

#[test]
fn setup_check_json_reports_all_modes() {
    let sb = Sandbox::new("check-json");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args(["setup", "--check", "--json"]));
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    let modes = v.arr("modes");
    let names: Vec<&str> = modes.iter().map(|m| m.str("mode")).collect();
    assert_eq!(names, ["mirror", "clipboard", "device", "remote"]);

    // Exit code must agree with the reported health (mirror readiness is
    // machine-dependent, so assert consistency rather than a fixed value).
    assert_eq!(v.bool("healthy"), out.status.success());
    let mirror = &modes[0];
    assert_eq!(mirror.bool("ready"), v.bool("healthy"));
    for check in mirror.arr("checks") {
        assert!(check.get("name").is_some() && check.get("ok").is_some());
    }

    // The device shim answers usbmux list with one device -> fully ready.
    let device = &modes[2];
    assert!(device.bool("ready"), "shimmed device mode should be ready");
    let checks = device.arr("checks");
    assert_eq!(checks[0].str("name"), "pymobiledevice3");
    assert!(checks[0].bool("ok"));
    assert_eq!(checks[1].str("name"), "iphone_on_usb");
    assert!(checks[1].bool("ok"));
    // No tunneld is running here: that is a note, never a failed check.
    assert_eq!(checks.len(), 2);
    let notes = format!("{:?}", device.arr("notes"));
    assert!(notes.contains("pipx upgrade pymobiledevice3"), "{notes}");

    let clipboard = &modes[1];
    assert!(clipboard.bool("ready"), "clipboard mode needs no install");
}

#[test]
fn setup_check_json_reports_missing_tool_with_detail() {
    let sb = Sandbox::new("check-json-missing");
    let out = run(sb.cmd().args(["setup", "device", "--check", "--json"]));
    let v = must_parse(out.stdout.trim());
    let modes = v.arr("modes");
    assert_eq!(modes.len(), 1, "section arg limits the report");
    let device = &modes[0];
    assert!(!device.bool("ready"));
    let checks = device.arr("checks");
    assert_eq!(checks.len(), 1, "usb check is skipped without the tool");
    assert!(!checks[0].bool("ok"));
    assert!(checks[0]
        .str("detail")
        .contains("pipx install pymobiledevice3"));
    // Only mirror decides health; a broken device mode alone stays healthy.
    assert!(v.bool("healthy"));
    assert!(out.status.success());
}

#[test]
fn setup_check_text_and_json_agree_on_exit_code() {
    let sb = Sandbox::new("check-agree");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);
    let text = run(sb.cmd().args(["setup", "--check"]));
    let json = run(sb.cmd().args(["setup", "--check", "--json"]));
    assert_eq!(text.status.code(), json.status.code());
    assert!(text.stdout.contains("mirror (default mode"));
    assert!(text.stdout.contains("✓ pymobiledevice3"));
}

#[test]
fn setup_rejects_multiple_sections() {
    let sb = Sandbox::new("setup-two-sections");
    let out = run(sb.cmd().args(["setup", "mirror", "remote", "--check"]));
    assert!(!out.status.success());
    assert!(
        out.stderr.contains("at most one section"),
        "stderr: {}",
        out.stderr
    );

    let json = run(sb
        .cmd()
        .args(["setup", "mirror", "remote", "--check", "--json"]));
    assert!(!json.status.success());
    assert_eq!(must_parse(json.stdout.trim()).str("code"), "usage");
}

#[test]
fn setup_json_without_check_is_a_usage_error() {
    let sb = Sandbox::new("setup-json-alone");
    let out = run(sb.cmd().args(["setup", "--json"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("--json requires --check"));
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "usage");
}

// --- --auto -----------------------------------------------------------------

#[test]
fn auto_json_reports_a_consistent_attempts_story() {
    let sb = Sandbox::new("auto-json");
    // The device shim guarantees the chain has a working leg no matter what
    // the host machine's mirror state is.
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args(["--auto", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    let attempts = v.arr("attempts");
    assert!(!attempts.is_empty());
    for a in attempts {
        assert!(
            matches!(a.str("outcome"), "ok" | "skipped" | "failed"),
            "unexpected outcome {:?}",
            a.str("outcome")
        );
    }
    let winner = attempts.last().unwrap();
    assert_eq!(
        winner.str("outcome"),
        "ok",
        "the last attempt is the winner"
    );
    assert_eq!(winner.str("mode"), v.str("mode"));
    assert!(Path::new(v.str("path")).is_file());
    assert!(
        out.stderr.contains("auto:"),
        "auto narrates on stderr: {}",
        out.stderr
    );
}

#[test]
fn auto_batch_capture_works_without_remote_leg() {
    let sb = Sandbox::new("auto-count");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb
        .cmd()
        .args(["--auto", "--count", "2", "--interval", "0.1"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "stdout: {}", out.stdout);
    for line in &lines {
        assert!(Path::new(line).is_file());
    }
}

#[test]
fn auto_conflicts_with_explicit_modes() {
    let sb = Sandbox::new("auto-conflict");
    let out = run(sb.cmd().args(["--auto", "--device", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "usage");
    assert!(v.str("message").contains("--auto conflicts"));

    let last = run(sb.cmd().args(["--auto", "--last"]));
    assert!(!last.status.success());
    assert!(last.stderr.contains("--auto does not apply to --last"));
}

#[test]
fn auto_with_udid_pins_to_the_device_leg() {
    let sb = Sandbox::new("auto-udid");
    sb.install_pmd3_success_shim(10, 10, TWO_DEVICES);

    let out = run(sb
        .cmd()
        .args(["--auto", "--udid", "00008101-BBB", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    assert_eq!(
        v.str("mode"),
        "device",
        "only the device leg may win under --udid"
    );
    let attempts = v.arr("attempts");
    assert_eq!(attempts[0].str("mode"), "mirror");
    assert_eq!(attempts[0].str("outcome"), "skipped");
    assert!(attempts[0].str("detail").contains("--udid"));
    assert_eq!(attempts[1].str("mode"), "device");
    assert_eq!(attempts[1].str("outcome"), "ok");

    let with_udid = sb
        .shim_calls()
        .iter()
        .filter(|c| c.contains("screenshot") && c.contains("--udid 00008101-BBB"))
        .count();
    assert_eq!(with_udid, 1, "udid must reach the capture call");
}

#[test]
fn auto_with_unknown_udid_fails_without_falling_back() {
    let sb = Sandbox::new("auto-udid-missing");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args(["--auto", "--udid", "NOPE", "--json"]));
    assert!(
        !out.status.success(),
        "another device must not satisfy --udid"
    );
    let v = must_parse(out.stdout.trim());
    assert!(!v.bool("ok"));
    assert_eq!(v.str("code"), "capture_failed");
    assert!(!v.bool("retryable"), "no modes left, so nothing to retry");
    let attempts = v.arr("attempts");
    assert_eq!(attempts.len(), 3);
    for a in attempts {
        assert_eq!(
            a.str("outcome"),
            "skipped",
            "mode {}: {}",
            a.str("mode"),
            a.str("detail")
        );
    }
    assert!(attempts[1].str("detail").contains("NOPE"));
}

// --- devices / --udid -------------------------------------------------------

const TWO_DEVICES: &str = r#"[{"Identifier": "00008120-AAA", "DeviceName": "Chris's iPhone", "ProductType": "iPhone15,2", "ProductVersion": "18.5", "ConnectionType": "USB"}, {"Identifier": "00008101-BBB", "DeviceName": "Spare", "ProductType": "iPhone12,8", "ProductVersion": "17.0", "ConnectionType": "USB"}]"#;

#[test]
fn devices_lists_one_line_per_device() {
    let sb = Sandbox::new("devices-text");
    sb.install_pmd3_success_shim(10, 10, TWO_DEVICES);

    let out = run(sb.cmd().arg("devices"));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines[0],
        "00008120-AAA\tChris's iPhone (iPhone15,2, iOS 18.5) USB"
    );
    assert_eq!(lines[1], "00008101-BBB\tSpare (iPhone12,8, iOS 17.0) USB");
}

#[test]
fn devices_json_passes_usbmux_output_through() {
    let sb = Sandbox::new("devices-json");
    sb.install_pmd3_success_shim(10, 10, TWO_DEVICES);

    let out = run(sb.cmd().args(["devices", "--json"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    let devices = v.as_arr();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].str("Identifier"), "00008120-AAA");
    assert_eq!(devices[1].str("DeviceName"), "Spare");
}

#[test]
fn devices_with_none_connected_fails() {
    let sb = Sandbox::new("devices-empty");
    sb.install_pmd3_success_shim(10, 10, "[]");

    let out = run(sb.cmd().arg("devices"));
    assert!(!out.status.success());
    assert!(out.stderr.contains("No iPhone detected over USB"));

    // JSON mode passes the empty array through: parseable, zero devices.
    let json = run(sb.cmd().args(["devices", "--json"]));
    assert!(json.status.success());
    assert!(must_parse(json.stdout.trim()).as_arr().is_empty());
}

#[test]
fn devices_without_tool_reports_tool_missing() {
    let sb = Sandbox::new("devices-no-tool");
    let text = run(sb.cmd().arg("devices"));
    assert!(!text.status.success());
    assert!(text.stderr.contains("pymobiledevice3 not found"));

    let json = run(sb.cmd().args(["devices", "--json"]));
    assert!(!json.status.success());
    let v = must_parse(json.stdout.trim());
    assert_eq!(v.str("code"), "tool_missing");
}

#[test]
fn devices_rejects_unknown_arguments() {
    let sb = Sandbox::new("devices-bad-arg");
    let out = run(sb.cmd().args(["devices", "--verbose"]));
    assert!(!out.status.success());
    assert!(out.stderr.contains("Unknown argument for devices"));
}

#[test]
fn udid_is_passed_through_to_the_tool() {
    let sb = Sandbox::new("udid-passthrough");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args(["--device", "--udid", "00008120-AAA"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let calls = sb.shim_calls();
    let screenshot_call = calls
        .iter()
        .find(|c| c.contains("screenshot"))
        .expect("shim should record the screenshot call");
    assert!(
        screenshot_call.contains("--udid 00008120-AAA"),
        "udid must reach pymobiledevice3: {screenshot_call}"
    );
}

#[test]
fn udid_reaches_every_capture_in_a_burst() {
    let sb = Sandbox::new("udid-burst");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args([
        "--device",
        "--udid",
        "ABC",
        "--count",
        "2",
        "--interval",
        "0.1",
    ]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let with_udid = sb
        .shim_calls()
        .iter()
        .filter(|c| c.contains("screenshot") && c.contains("--udid ABC"))
        .count();
    assert_eq!(with_udid, 2);
}

#[test]
fn udid_outside_device_modes_is_a_usage_error() {
    let sb = Sandbox::new("udid-conflict");
    let out = run(sb.cmd().args(["--clipboard", "--udid", "X", "--json"]));
    assert!(!out.status.success());
    let v = must_parse(out.stdout.trim());
    assert_eq!(v.str("code"), "usage");
    assert!(v.str("message").contains("--udid only applies"));
}

// --- cross-feature combinations ---------------------------------------------

#[test]
fn all_capture_features_compose() {
    let sb = Sandbox::new("combo-everything");
    sb.install_pmd3_success_shim(1179, 2556, ONE_DEVICE);

    let start = std::time::Instant::now();
    let out = run(sb.cmd().args([
        "--device",
        "--json",
        "--label",
        "Login Error!",
        "--delay",
        "0.2",
        "--count",
        "2",
        "--interval",
        "0.2",
        "--udid",
        "UDID-1",
    ]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    assert!(
        start.elapsed() >= std::time::Duration::from_millis(400),
        "delay + interval must both elapse"
    );

    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    assert_eq!(v.str("mode"), "device");
    assert_eq!(v.str("label"), "login-error");
    assert_eq!(v.u64("count"), 2);
    let captures = v.arr("captures");
    assert_eq!(captures.len(), 2);
    for c in captures {
        let path = Path::new(c.str("path"));
        assert!(path.is_file());
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("clios-screenshot-login-error-"),
            "label in: {name}"
        );
        assert_eq!(c.u64("width"), 1179);
    }

    let udid_calls = sb
        .shim_calls()
        .iter()
        .filter(|c| c.contains("screenshot") && c.contains("--udid UDID-1"))
        .count();
    assert_eq!(udid_calls, 2, "udid reaches both captures");
}

#[test]
fn labeled_batch_and_last_agree_in_configured_dir() {
    let sb = Sandbox::new("combo-config-last");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);
    let configured = sb.root.join("flow-shots");

    let set = run(sb.cmd().env_remove("CLIOS_SCREENSHOT_DIR").args([
        "config",
        "dir",
        configured.to_str().unwrap(),
    ]));
    assert!(set.status.success());

    let burst = run(sb.cmd().env_remove("CLIOS_SCREENSHOT_DIR").args([
        "--device",
        "--label",
        "flow",
        "--count",
        "2",
        "--interval",
        "0.1",
    ]));
    assert!(burst.status.success(), "stderr: {}", burst.stderr);
    let last_line = burst.stdout.lines().last().unwrap().to_string();

    let last = run(sb
        .cmd()
        .env_remove("CLIOS_SCREENSHOT_DIR")
        .args(["--last", "--json"]));
    assert!(last.status.success(), "stderr: {}", last.stderr);
    let v = must_parse(last.stdout.trim());
    assert_eq!(
        v.str("path"),
        last_line,
        "--last picks the burst's final capture"
    );
    assert!(v.str("path").contains("flow-shots/"));
}

#[test]
fn auto_composes_with_label_and_json() {
    let sb = Sandbox::new("combo-auto-label");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);

    let out = run(sb.cmd().args(["--auto", "--json", "--label", "auto shot"]));
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    assert!(v.bool("ok"));
    assert_eq!(v.str("label"), "auto-shot");
    assert!(!v.arr("attempts").is_empty());
    let name = Path::new(v.str("path"))
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("clios-screenshot-auto-shot-"));
}

#[test]
fn output_dir_flag_composes_with_count_and_json() {
    let sb = Sandbox::new("combo-outdir");
    sb.install_pmd3_success_shim(10, 10, ONE_DEVICE);
    let dir = sb.root.join("burst-out");

    let mut cmd = sb.cmd();
    cmd.args([
        "--device",
        "--count",
        "2",
        "--interval",
        "0.1",
        "--json",
        "-o",
    ]);
    cmd.arg(format!("{}/", dir.display()));
    let out = run(&mut cmd);
    assert!(out.status.success(), "stderr: {}", out.stderr);
    let v = must_parse(out.stdout.trim());
    for c in v.arr("captures") {
        assert!(
            c.str("path").contains("burst-out/"),
            "capture in -o dir: {}",
            c.str("path")
        );
    }
}
