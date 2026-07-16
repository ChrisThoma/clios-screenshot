//! Shared harness for CLI integration tests: a per-test sandbox with an
//! isolated HOME/config/output dir and a shim dir prepended to PATH so a
//! fake `pymobiledevice3` can stand in for the real tool.
#![allow(dead_code)]

pub mod json_check;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static SANDBOX_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub struct Sandbox {
    pub root: PathBuf,
    pub home: PathBuf,
    pub shims: PathBuf,
    pub shots: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Sandbox {
        let seq = SANDBOX_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "clios-cli-test-{name}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Canonicalize so paths reported by the binary (which canonicalizes
        // before printing) compare equal despite macOS's /tmp -> /private symlink.
        let root = root.canonicalize().unwrap();
        let home = root.join("home");
        let shims = root.join("shims");
        let shots = root.join("shots");
        for dir in [&home, &shims, &shots] {
            std::fs::create_dir_all(dir).unwrap();
        }
        Sandbox {
            root,
            home,
            shims,
            shots,
        }
    }

    /// Command for the built binary, isolated from the host environment:
    /// HOME/XDG_CONFIG_HOME point into the sandbox, PATH exposes only the
    /// shim dir plus system dirs, and screenshots land in `shots`.
    pub fn cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_clios-screenshot"));
        cmd.env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("CLIOS_SCREENSHOT_DIR", &self.shots)
            .env("PATH", format!("{}:/usr/bin:/bin", self.shims.display()))
            .env_remove("CLIOS_SCREENSHOT_TRIGGER_SHORTCUT")
            .current_dir(&self.root);
        cmd
    }

    /// Install an executable shell script into the shim dir.
    pub fn install_shim(&self, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.shims.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A pymobiledevice3 shim that records every invocation's argv (one line
    /// per call in argv.log), answers `usbmux list` with `usbmux_json`, and
    /// answers a screenshot request by copying a valid fixture PNG to the
    /// last argument.
    pub fn install_pmd3_success_shim(&self, width: u32, height: u32, usbmux_json: &str) {
        let fixture = self.root.join("fixture.png");
        write_fake_png(&fixture, width, height);
        let usbmux_file = self.root.join("usbmux.json");
        std::fs::write(&usbmux_file, usbmux_json).unwrap();
        self.install_shim(
            "pymobiledevice3",
            &format!(
                r#"echo "$@" >> "{log}"
if [ "$1" = "usbmux" ]; then cat "{usbmux}"; exit 0; fi
for a in "$@"; do path="$a"; done
cp "{fixture}" "$path"
"#,
                log = self.argv_log().display(),
                usbmux = usbmux_file.display(),
                fixture = fixture.display(),
            ),
        );
    }

    /// A pymobiledevice3 shim that fails every screenshot with `stderr_msg`
    /// (usbmux list still reports one device so probes pass).
    pub fn install_pmd3_failing_shim(&self, stderr_msg: &str) {
        let msg_file = self.root.join("stderr.txt");
        std::fs::write(&msg_file, stderr_msg).unwrap();
        self.install_shim(
            "pymobiledevice3",
            &format!(
                r#"echo "$@" >> "{log}"
if [ "$1" = "usbmux" ]; then echo '[{{"Identifier": "X"}}]'; exit 0; fi
cat "{msg}" >&2
exit 1
"#,
                log = self.argv_log().display(),
                msg = msg_file.display(),
            ),
        );
    }

    pub fn argv_log(&self) -> PathBuf {
        self.root.join("argv.log")
    }

    /// Recorded shim invocations, one argv string per line.
    pub fn shim_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.argv_log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A minimal but genuine PNG header: signature + IHDR with the given size.
/// Not a decodable image, but valid for signature/dimension checks.
pub fn fake_png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth + color/filter fields
    bytes.extend_from_slice(&[0; 4]); // CRC (unchecked by the tool)
    bytes
}

pub fn write_fake_png(path: &Path, width: u32, height: u32) {
    std::fs::write(path, fake_png_bytes(width, height)).unwrap();
}

/// Backdate a file's mtime so `--last` ordering is deterministic.
pub fn set_mtime_past(path: &Path, stamp: &str) {
    let status = Command::new("/usr/bin/touch")
        .args(["-m", "-t", stamp])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "touch failed for {}", path.display());
}

pub struct Output {
    pub status: std::process::ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

pub fn run(cmd: &mut Command) -> Output {
    let out = cmd.output().expect("failed to run clios-screenshot");
    Output {
        status: out.status,
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}
