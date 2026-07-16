//! End-to-end CLI tests. External tools are faked with PATH shims (see
//! tests/common); modes that shell out to absolute system paths (mirror,
//! clipboard, remote) are covered by unit tests and the manual checklist.

mod common;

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
    assert!(path.starts_with(&sb.shots), "should land in CLIOS_SCREENSHOT_DIR");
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
    assert_eq!(out.stdout.trim(), new.canonicalize().unwrap().to_string_lossy());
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
        out.stdout.trim().starts_with(&*configured.canonicalize().unwrap().to_string_lossy()),
        "capture should honor configured dir: {}",
        out.stdout
    );
}
