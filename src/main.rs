//! clios-screenshot: screenshot your iPhone from the terminal by capturing
//! Apple's iPhone Mirroring window.
//!
//! Contract: on success the absolute path of the saved image is the last
//! line printed to stdout. Everything else goes to stderr.

mod capture;
mod clipboard;
mod config;
mod device;
mod errors;
mod ffi;
mod json;
mod png;
mod remote;
mod setup;
mod window;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use errors::Fail;

static FILENAME_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const USAGE: &str = "\
clios-screenshot: screenshot your iPhone from the Mac terminal

USAGE
  clios-screenshot [MODE] [OPTIONS]
  clios-screenshot setup [SECTION] [--check]
  clios-screenshot config [dir <path>]

MODES
  (default)       Capture the iPhone Mirroring window. Phone locked nearby.
  --clipboard     Save the image on the Mac clipboard. Pair with an on-phone
                  screenshot + Copy; arrives via Universal Clipboard.
  --device        Capture over USB via pymobiledevice3. Works while the
                  phone is unlocked and in use.
  --remote        Trigger an on-phone screenshot wirelessly via a Focus
                  automation. Zero taps, zero residue.

OPTIONS
  -o, --output <PATH>   Save to PATH, or into it if it is a directory
      --wait <SECS>     --clipboard/--remote: wait for the image to arrive
      --last            Print the newest saved screenshot; capture nothing
  -h, --help            Show this help
  -V, --version         Show version

SETUP
  setup                 Interactive wizard: checks, fixes, and live-tests
                        every mode (sections: mirror clipboard device remote)
  setup --check         Report status only; exit 1 if the default mode is
                        unusable. Never prompts, never changes anything.

CONFIG
  config dir <path>     Set a permanent default screenshot directory
  config                Show where screenshots go and why

Destination precedence: -o flag, then CLIOS_SCREENSHOT_DIR, then the
configured dir, then the current directory.

ENVIRONMENT
  CLIOS_SCREENSHOT_DIR                Overrides the configured directory
  CLIOS_SCREENSHOT_TRIGGER_SHORTCUT   Shortcut --remote runs ('clios trigger')

The saved image's absolute path is always the last line on stdout:
  open \"$(clios-screenshot)\"

Full guide: https://github.com/christhoma/clios-screenshot";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Mirror,
    Clipboard,
    Device,
    Remote,
}

struct Args {
    output: Option<PathBuf>,
    last: bool,
    mode: Mode,
    wait: u64,
    json: bool,
}

fn parse_args() -> Result<Args, String> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from(it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        output: None,
        last: false,
        mode: Mode::Mirror,
        wait: 0,
        json: false,
    };
    let set_mode = |args: &mut Args, mode: Mode, flag: &str| {
        if args.mode != Mode::Mirror {
            return Err(format!("{flag} conflicts with an earlier mode flag"));
        }
        args.mode = mode;
        Ok(())
    };
    let mut it = it;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => {
                let value = it.next().ok_or(format!("{arg} requires a path"))?;
                args.output = Some(PathBuf::from(value));
            }
            "--last" => args.last = true,
            "--json" => args.json = true,
            "--clipboard" => set_mode(&mut args, Mode::Clipboard, "--clipboard")?,
            "--device" => set_mode(&mut args, Mode::Device, "--device")?,
            "--remote" => set_mode(&mut args, Mode::Remote, "--remote")?,
            "--wait" => {
                let value = it
                    .next()
                    .ok_or(format!("{arg} requires a number of seconds"))?;
                args.wait = value
                    .parse()
                    .map_err(|_| format!("--wait expects a number of seconds, got: {value}"))?;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("clios-screenshot {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => return Err(format!("Unknown argument: {other} (see --help)")),
        }
    }
    Ok(args)
}

fn default_dir() -> PathBuf {
    std::env::var_os("CLIOS_SCREENSHOT_DIR")
        .map(PathBuf::from)
        .or_else(config::default_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn timestamp() -> String {
    Command::new("/bin/date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let epoch = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            epoch.to_string()
        })
}

fn output_filename() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let sequence = FILENAME_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!(
        "clios-screenshot-{}-{}-{nanos:09}-{sequence}.png",
        timestamp(),
        std::process::id()
    )
}

/// Resolve where the new screenshot should be written.
fn resolve_output(output: Option<PathBuf>) -> Result<PathBuf, String> {
    resolve_output_with_filename(output, output_filename())
}

fn resolve_output_with_filename(
    output: Option<PathBuf>,
    filename: String,
) -> Result<PathBuf, String> {
    let path = match output {
        None => default_dir().join(filename),
        Some(p) => {
            let treat_as_dir = p.is_dir() || p.to_string_lossy().ends_with('/');
            if treat_as_dir {
                p.join(filename)
            } else {
                p
            }
        }
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot create output directory {}: {e}", parent.display()))?;
        }
    }
    Ok(path)
}

fn resolve_last_dir(output: Option<PathBuf>) -> PathBuf {
    match output {
        None => default_dir(),
        Some(path) if path.is_file() => path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
        Some(path) => path,
    }
}

fn absolute(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        }
    })
}

fn newest_screenshot(dir: &Path) -> Result<PathBuf, String> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("Cannot read {}: {e}", dir.display()))?;
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("clios-screenshot-") && name.ends_with(".png")
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
        .ok_or_else(|| format!("No clios-screenshot-*.png files in {}", dir.display()))
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Mirror => "mirror",
        Mode::Clipboard => "clipboard",
        Mode::Device => "device",
        Mode::Remote => "remote",
    }
}

/// Everything --json reports about one saved image.
struct CaptureInfo {
    path: PathBuf,
    width: Option<u32>,
    height: Option<u32>,
    bytes: u64,
    created_at: String,
}

impl CaptureInfo {
    /// Inspect a saved file. `path` is made absolute here so callers can
    /// print it directly.
    fn describe(path: &Path, created_at: String) -> CaptureInfo {
        let path = absolute(path);
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let dims = png::file_dimensions(&path);
        CaptureInfo {
            path,
            width: dims.map(|d| d.0),
            height: dims.map(|d| d.1),
            bytes,
            created_at,
        }
    }

    fn fill_json(&self, obj: &mut json::Obj) {
        obj.str("path", &self.path.to_string_lossy())
            .opt_u64("width", self.width.map(u64::from))
            .opt_u64("height", self.height.map(u64::from))
            .u64("bytes", self.bytes)
            .str("created_at", &self.created_at);
    }
}

struct Outcome {
    /// Capture mode that produced the file; None for --last.
    mode: Option<&'static str>,
    info: CaptureInfo,
    duration_ms: u128,
}

impl Outcome {
    fn to_json(&self) -> String {
        let mut obj = json::Obj::new();
        obj.bool("ok", true);
        obj.opt_str("mode", self.mode);
        self.info.fill_json(&mut obj);
        obj.u64("duration_ms", self.duration_ms as u64);
        obj.finish()
    }
}

/// UTC timestamp like 2026-07-16T18:07:05Z for the given unix epoch seconds.
fn iso8601_from_epoch(epoch_secs: u64) -> String {
    Command::new("/bin/date")
        .args(["-u", "-r", &epoch_secs.to_string(), "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| epoch_secs.to_string())
}

fn epoch_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn capture_once(mode: Mode, path: &Path, wait: u64) -> Result<(), String> {
    match mode {
        Mode::Clipboard => clipboard::capture_clipboard(path, wait),
        Mode::Device => device::capture_device(path),
        Mode::Remote => remote::capture_remote(path, wait),
        Mode::Mirror => {
            let window = window::find_mirroring_window()?;
            for warning in window::preflight_warnings(&window) {
                eprintln!("warning: {warning}");
            }
            capture::capture_window(window.id, path)
        }
    }
}

fn run(args: Args) -> Result<Outcome, Fail> {
    let started = std::time::Instant::now();

    if args.last {
        let dir = resolve_last_dir(args.output);
        let path = newest_screenshot(&dir).map_err(|m| Fail::classify(None, m))?;
        let mtime = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or_else(epoch_now);
        return Ok(Outcome {
            mode: None,
            info: CaptureInfo::describe(&path, iso8601_from_epoch(mtime)),
            duration_ms: started.elapsed().as_millis(),
        });
    }

    if args.wait > 0 && !matches!(args.mode, Mode::Clipboard | Mode::Remote) {
        return Err(Fail::usage(
            "--wait only applies to --clipboard and --remote".to_string(),
        ));
    }

    let name = mode_name(args.mode);
    let path = resolve_output(args.output).map_err(|m| Fail::classify(Some(name), m))?;
    capture_once(args.mode, &path, args.wait).map_err(|m| Fail::classify(Some(name), m))?;
    let info = CaptureInfo::describe(&path, iso8601_from_epoch(epoch_now()));
    if info.width.is_none() {
        eprintln!(
            "warning: saved file does not look like a PNG: {}",
            info.path.display()
        );
    }
    Ok(Outcome {
        mode: Some(name),
        info,
        duration_ms: started.elapsed().as_millis(),
    })
}

fn run_setup(rest: &[String]) -> Result<bool, String> {
    let mut section = None;
    let mut check_only = false;
    for arg in rest {
        match arg.as_str() {
            "--check" => check_only = true,
            other => {
                section = Some(setup::Section::parse(other).ok_or(format!(
                    "Unknown setup section: {other} (expected mirror, clipboard, device, or remote)"
                ))?);
            }
        }
    }
    setup::run(section, check_only)
}

fn run_config(rest: &[String]) -> Result<(), String> {
    match rest {
        [] => {
            config::show();
            Ok(())
        }
        [key, value] if key == "dir" => {
            let path = config::set_default_dir(value)?;
            println!("default screenshot directory set to {}", path.display());
            Ok(())
        }
        _ => Err("usage: clios-screenshot config [dir <path>]".to_string()),
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(String::as_str) == Some("config") {
        match run_config(&argv[1..]) {
            Ok(()) => return,
            Err(message) => {
                eprintln!("error: {message}");
                std::process::exit(1);
            }
        }
    }
    if argv.first().map(String::as_str) == Some("setup") {
        match run_setup(&argv[1..]) {
            Ok(true) => return,
            Ok(false) => std::process::exit(1),
            Err(message) => {
                eprintln!("error: {message}");
                std::process::exit(1);
            }
        }
    }

    // Even usage errors should come back as JSON when the caller asked for
    // it, so detect the flag before parsing can fail.
    let json_requested = argv.iter().any(|a| a == "--json");
    let result = parse_args().map_err(Fail::usage).and_then(run);
    match result {
        Ok(outcome) => {
            if json_requested {
                println!("{}", outcome.to_json());
            } else {
                println!("{}", outcome.info.path.display());
            }
        }
        Err(fail) => {
            eprintln!("error: {}", fail.message);
            if json_requested {
                println!("{}", fail.to_json());
            }
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clios-screenshot-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn generated_filenames_are_unique_within_same_second() {
        let first = output_filename();
        let second = output_filename();
        assert_ne!(first, second);
        assert!(first.starts_with("clios-screenshot-"));
        assert!(first.ends_with(".png"));
    }

    #[test]
    fn resolve_output_treats_existing_directory_as_directory() {
        let dir = test_dir("output-dir");
        let path =
            resolve_output_with_filename(Some(dir.clone()), "fixed-name.png".to_string()).unwrap();
        assert_eq!(path, dir.join("fixed-name.png"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn resolve_last_dir_uses_parent_for_existing_file() {
        let dir = test_dir("last-file");
        let file = dir.join("clios-screenshot-existing.png");
        fs::write(&file, b"png").unwrap();

        assert_eq!(resolve_last_dir(Some(file)), dir);
    }

    #[test]
    fn resolve_last_dir_keeps_directory_path() {
        let dir = test_dir("last-dir");
        assert_eq!(resolve_last_dir(Some(dir.clone())), dir);
    }
}
