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

/// Upper bound for --delay/--interval/--wait. Unbounded values overflow
/// Duration/Instant arithmetic and panic past the --json error contract.
const MAX_SECS: f64 = 86_400.0;

const USAGE: &str = "\
clios-screenshot: screenshot your iPhone from the Mac terminal

USAGE
  clios-screenshot [MODE] [OPTIONS]
  clios-screenshot setup [SECTION] [--check] [--json]
  clios-screenshot devices [--json]
  clios-screenshot config [dir <path>]

MODES
  (default)       Capture the iPhone Mirroring window. Phone locked nearby.
  --auto          Try mirror, then USB device, then remote — first ready
                  mode wins. Clipboard is never picked automatically.
  --clipboard     Save the image on the Mac clipboard. Pair with an on-phone
                  screenshot + Copy; arrives via Universal Clipboard.
  --device        Capture over USB via pymobiledevice3. Works while the
                  phone is unlocked and in use.
  --remote        Trigger an on-phone screenshot wirelessly via a Focus
                  automation. Zero taps, zero residue.

OPTIONS
  -o, --output <PATH>   Save to PATH, or into it if it is a directory
      --json            Report success/failure as one JSON object on stdout
      --label <NAME>    Slug in the filename (e.g. login-error); in --json too
      --delay <SECS>    Sleep before capturing (let the UI settle)
      --count <N>       Capture N times (mirror/device only)
      --interval <SECS> Pause between --count captures (default 1)
      --udid <UDID>     Target a specific USB device (see: devices); with
                        --auto, pins the chain to the device leg
      --wait <SECS>     --clipboard/--remote: wait for the image to arrive
      --last            Print the newest saved screenshot; capture nothing
  -h, --help            Show this help
  -V, --version         Show version

SETUP
  setup                 Interactive wizard: checks, fixes, and live-tests
                        every mode (sections: mirror clipboard device remote)
  setup --check         Report status only; exit 1 if the default mode is
                        unusable. Never prompts, never changes anything.
                        Add --json for a machine-readable per-mode report.

DEVICES
  devices               List USB-connected iPhones (UDID, name, model, iOS)
  devices --json        pymobiledevice3's usbmux JSON, passed through

CONFIG
  config dir <path>     Set a permanent default screenshot directory
  config                Show where screenshots go and why

Destination precedence: -o flag, then CLIOS_SCREENSHOT_DIR, then the
configured dir, then the current directory.

ENVIRONMENT
  CLIOS_SCREENSHOT_DIR                Overrides the configured directory
  CLIOS_SCREENSHOT_TRIGGER_SHORTCUT   Shortcut --remote runs ('clios trigger')

The saved image's absolute path is always the last line on stdout
(--count prints one path per line as each capture lands):
  open \"$(clios-screenshot)\"

Full guide: https://github.com/christhoma/clios-screenshot";

#[derive(Clone, Copy, PartialEq, Debug)]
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
    label: Option<String>,
    delay: f64,
    count: u32,
    interval: Option<f64>,
    auto: bool,
    udid: Option<String>,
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
        label: None,
        delay: 0.0,
        count: 1,
        interval: None,
        auto: false,
        udid: None,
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
            "--auto" => args.auto = true,
            "--udid" => {
                let value = it.next().ok_or(format!("{arg} requires a device UDID"))?;
                args.udid = Some(value);
            }
            "--label" => {
                let value = it.next().ok_or(format!("{arg} requires a name"))?;
                args.label = Some(sanitize_label(&value)?);
            }
            "--delay" => {
                let value = it
                    .next()
                    .ok_or(format!("{arg} requires a number of seconds"))?;
                args.delay = value
                    .parse::<f64>()
                    .ok()
                    .filter(|d| d.is_finite() && *d >= 0.0 && *d <= MAX_SECS)
                    .ok_or(format!("--delay expects a number of seconds between 0 and {MAX_SECS}, got: {value}"))?;
            }
            "--count" => {
                let value = it
                    .next()
                    .ok_or(format!("{arg} requires a number of captures"))?;
                args.count = value
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or(format!("--count expects a positive integer, got: {value}"))?;
            }
            "--interval" => {
                let value = it
                    .next()
                    .ok_or(format!("{arg} requires a number of seconds"))?;
                let interval = value
                    .parse::<f64>()
                    .ok()
                    .filter(|d| d.is_finite() && *d > 0.0 && *d <= MAX_SECS)
                    .ok_or(format!("--interval expects a number of seconds between 0 and {MAX_SECS}, got: {value}"))?;
                args.interval = Some(interval);
            }
            "--clipboard" => set_mode(&mut args, Mode::Clipboard, "--clipboard")?,
            "--device" => set_mode(&mut args, Mode::Device, "--device")?,
            "--remote" => set_mode(&mut args, Mode::Remote, "--remote")?,
            "--wait" => {
                let value = it
                    .next()
                    .ok_or(format!("{arg} requires a number of seconds"))?;
                args.wait = value
                    .parse()
                    .ok()
                    .filter(|w| *w as f64 <= MAX_SECS)
                    .ok_or(format!(
                        "--wait expects a number of seconds up to {MAX_SECS}, got: {value}"
                    ))?;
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

/// Flag combinations that parse cleanly but make no sense together.
fn validate(args: &Args) -> Result<(), String> {
    if args.auto {
        if args.mode != Mode::Mirror {
            return Err(
                "--auto conflicts with --clipboard/--device/--remote (it picks the mode itself)"
                    .to_string(),
            );
        }
        if args.last {
            return Err("--auto does not apply to --last".to_string());
        }
    }
    if args.last {
        if args.label.is_some() {
            return Err("--label does not apply to --last".to_string());
        }
        if args.delay > 0.0 {
            return Err("--delay does not apply to --last".to_string());
        }
        if args.wait > 0 {
            return Err("--wait does not apply to --last".to_string());
        }
        if args.count > 1 || args.interval.is_some() {
            return Err("--count/--interval do not apply to --last".to_string());
        }
    }
    // --wait bounds --auto's remote leg, so it is allowed there too.
    if args.wait > 0 && !args.auto && !matches!(args.mode, Mode::Clipboard | Mode::Remote) {
        return Err("--wait only applies to --clipboard and --remote".to_string());
    }
    if args.count > 1 && matches!(args.mode, Mode::Clipboard | Mode::Remote) {
        return Err(
            "--count only applies to mirror and --device captures (clipboard and remote \
             need a human step per shot)"
                .to_string(),
        );
    }
    if args.interval.is_some() && args.count < 2 {
        return Err("--interval requires --count 2 or more".to_string());
    }
    if args.udid.is_some() && !args.auto && args.mode != Mode::Device {
        return Err("--udid only applies to --device and --auto captures".to_string());
    }
    if args.count > 1 {
        if let Some(p) = &args.output {
            let treat_as_dir = p.is_dir() || p.to_string_lossy().ends_with('/');
            if !treat_as_dir {
                return Err(
                    "--count needs -o to be a directory (or omitted), not a fixed file".to_string(),
                );
            }
        }
    }
    Ok(())
}

/// Reduce a user label to a filename-safe slug: lowercase alphanumeric runs
/// joined by single dashes, at most 40 chars.
fn sanitize_label(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut pending_dash = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(c.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    out.truncate(40);
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        return Err(format!(
            "--label needs at least one ASCII letter or digit, got: {raw}"
        ));
    }
    Ok(out)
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

fn output_filename(label: Option<&str>) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let sequence = FILENAME_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    // The label sits right after the prefix so newest_screenshot()'s
    // clios-screenshot-*.png filter still matches labeled captures.
    let label = label.map(|l| format!("{l}-")).unwrap_or_default();
    format!(
        "clios-screenshot-{label}{}-{}-{nanos:09}-{sequence}.png",
        timestamp(),
        std::process::id()
    )
}

/// Resolve where the new screenshot should be written.
fn resolve_output(output: Option<PathBuf>, label: Option<&str>) -> Result<PathBuf, String> {
    resolve_output_with_filename(output, output_filename(label))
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
            name.starts_with("clios-screenshot-")
                && name.ends_with(".png")
                // A directory (or other non-file) named like a screenshot
                // must not win; path() follows symlinks, DirEntry doesn't.
                && e.path().is_file()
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

    fn to_json(&self) -> String {
        let mut obj = json::Obj::new();
        self.fill_json(&mut obj);
        obj.finish()
    }
}

fn captures_json(captures: &[CaptureInfo]) -> String {
    json::array(captures.iter().map(CaptureInfo::to_json))
}

/// One --auto leg's story: probed-and-skipped, tried-and-failed, or won.
struct Attempt {
    mode: &'static str,
    outcome: &'static str, // "ok" | "skipped" | "failed"
    detail: String,
}

fn attempts_json(attempts: &[Attempt]) -> String {
    json::array(attempts.iter().map(|a| {
        json::Obj::new()
            .str("mode", a.mode)
            .str("outcome", a.outcome)
            .str("detail", &a.detail)
            .finish()
    }))
}

/// A capture mode wired into the --auto chain. The probe is a cheap
/// readiness test (Err = skip reason); the attempt performs one capture.
/// Probes and attempts are injected so the fallback logic itself is
/// testable without hardware.
struct AutoLeg<'a> {
    mode: Mode,
    probe: Box<dyn Fn() -> Result<(), String> + 'a>,
    attempt: Box<dyn Fn() -> Result<PathBuf, String> + 'a>,
}

/// Try each leg in order: skip when the probe says not ready, fall through
/// when an attempt fails, stop at the first success.
fn run_auto_engine(legs: Vec<AutoLeg>) -> (Vec<Attempt>, Result<(Mode, PathBuf), String>) {
    let mut attempts = Vec::new();
    for leg in legs {
        let name = mode_name(leg.mode);
        match (leg.probe)() {
            Err(reason) => {
                eprintln!("auto: skipping {name} ({reason})");
                attempts.push(Attempt {
                    mode: name,
                    outcome: "skipped",
                    detail: reason,
                });
            }
            Ok(()) => {
                eprintln!("auto: trying {name}");
                match (leg.attempt)() {
                    Ok(path) => {
                        attempts.push(Attempt {
                            mode: name,
                            outcome: "ok",
                            detail: String::new(),
                        });
                        return (attempts, Ok((leg.mode, path)));
                    }
                    Err(e) => {
                        eprintln!("auto: {name} failed ({e})");
                        attempts.push(Attempt {
                            mode: name,
                            outcome: "failed",
                            detail: e,
                        });
                    }
                }
            }
        }
    }
    (
        attempts,
        Err("auto: no capture mode is ready or succeeded".to_string()),
    )
}

/// The production --auto chain: mirror, then USB device, then (for single
/// captures only) the remote Focus automation. Clipboard is excluded — it
/// needs a human on the phone, so it stays an explicit choice. With --udid
/// only the device leg can honor the target, so the others report a skip.
fn build_auto_legs(args: &Args) -> Vec<AutoLeg<'_>> {
    let capture_to = move |mode: Mode, wait: u64, args: &Args| -> Result<PathBuf, String> {
        let path = resolve_output(args.output.clone(), args.label.as_deref())?;
        capture_once(mode, &path, wait, args.udid.as_deref()).map(|()| path)
    };
    let udid = args.udid.as_deref();
    fn udid_skip(mode: &str) -> String {
        format!("--udid pins capture to a USB device; {mode} cannot target one")
    }

    let mut legs = vec![
        AutoLeg {
            mode: Mode::Mirror,
            probe: Box::new(move || {
                if udid.is_some() {
                    return Err(udid_skip("mirror"));
                }
                if !window::screen_recording_permission() {
                    return Err("no Screen Recording permission".to_string());
                }
                // Don't auto-launch the app here: waiting out its startup
                // just to fall back would make --auto sluggish.
                if window::find_onscreen().is_none() {
                    return Err("iPhone Mirroring window not on screen".to_string());
                }
                Ok(())
            }),
            attempt: Box::new(move || capture_to(Mode::Mirror, 0, args)),
        },
        AutoLeg {
            mode: Mode::Device,
            probe: Box::new(move || {
                let tool = device::find_pymobiledevice3()
                    .map_err(|_| "pymobiledevice3 not found".to_string())?;
                match udid {
                    Some(udid) => {
                        if !device::udid_connected(&tool, udid) {
                            return Err(format!("device {udid} not connected over USB"));
                        }
                    }
                    None => {
                        if !device::usb_device_connected(&tool) {
                            return Err("no iPhone connected over USB".to_string());
                        }
                    }
                }
                Ok(())
            }),
            attempt: Box::new(move || capture_to(Mode::Device, 0, args)),
        },
    ];
    if args.count == 1 {
        legs.push(AutoLeg {
            mode: Mode::Remote,
            probe: Box::new(move || {
                if udid.is_some() {
                    return Err(udid_skip("remote"));
                }
                let name = remote::trigger_shortcut_name();
                match remote::shortcut_exists(&name) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(format!("trigger shortcut '{name}' not found")),
                    Err(e) => Err(e),
                }
            }),
            attempt: Box::new(move || capture_to(Mode::Remote, args.wait, args)),
        });
    }
    legs
}

struct Outcome {
    /// Capture mode that produced the files; None for --last.
    mode: Option<&'static str>,
    label: Option<String>,
    captures: Vec<CaptureInfo>,
    /// --auto's per-leg story; empty for explicit modes.
    attempts: Vec<Attempt>,
    duration_ms: u128,
}

impl Outcome {
    fn to_json(&self) -> String {
        let mut obj = json::Obj::new();
        obj.bool("ok", true);
        obj.opt_str("mode", self.mode);
        obj.opt_str("label", self.label.as_deref());
        if !self.attempts.is_empty() {
            obj.raw("attempts", &attempts_json(&self.attempts));
        }
        match self.captures.as_slice() {
            // Single capture keeps the flat shape agents parse most often.
            [only] => {
                only.fill_json(&mut obj);
            }
            many => {
                obj.u64("count", many.len() as u64);
                obj.raw("captures", &captures_json(many));
            }
        }
        obj.u64("duration_ms", self.duration_ms as u64);
        obj.finish()
    }

    /// The final path — what plain mode's contract promises as the last line.
    fn last_path(&self) -> &Path {
        &self.captures.last().expect("outcome has captures").path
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

fn capture_once(mode: Mode, path: &Path, wait: u64, udid: Option<&str>) -> Result<(), String> {
    match mode {
        Mode::Clipboard => clipboard::capture_clipboard(path, wait),
        Mode::Device => device::capture_device(path, udid),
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
            label: None,
            captures: vec![CaptureInfo::describe(&path, iso8601_from_epoch(mtime))],
            attempts: Vec::new(),
            duration_ms: started.elapsed().as_millis(),
        });
    }

    if args.delay > 0.0 {
        eprintln!("⧗ delaying {}s before capture", args.delay);
        std::thread::sleep(std::time::Duration::from_secs_f64(args.delay));
    }

    // Inspect a saved file, warn if it isn't a PNG, and stream its path in
    // multi-capture plain mode (the last stdout line stays a saved path).
    let finish_capture = |path: &Path| -> CaptureInfo {
        let info = CaptureInfo::describe(path, iso8601_from_epoch(epoch_now()));
        if info.width.is_none() {
            eprintln!(
                "warning: saved file does not look like a PNG: {}",
                info.path.display()
            );
        }
        if !args.json && args.count > 1 {
            println!("{}", info.path.display());
        }
        info
    };

    let mut captures: Vec<CaptureInfo> = Vec::with_capacity(args.count as usize);
    let mut attempts: Vec<Attempt> = Vec::new();
    let mode = if args.auto {
        let (auto_attempts, result) = run_auto_engine(build_auto_legs(&args));
        attempts = auto_attempts;
        match result {
            Ok((mode, path)) => {
                captures.push(finish_capture(&path));
                mode
            }
            Err(message) => {
                let mut fail = Fail {
                    code: "capture_failed",
                    message,
                    hint: Some("run clios-screenshot setup --check"),
                    retryable: false,
                    raw_fields: Vec::new(),
                };
                fail.raw_fields.push(("attempts", attempts_json(&attempts)));
                return Err(fail);
            }
        }
    } else {
        args.mode
    };

    let name = mode_name(mode);
    for i in (captures.len() as u32)..args.count {
        if i > 0 {
            let interval = args.interval.unwrap_or(1.0);
            eprintln!(
                "⧗ waiting {interval}s before capture {} of {}",
                i + 1,
                args.count
            );
            std::thread::sleep(std::time::Duration::from_secs_f64(interval));
        }
        let attempt = resolve_output(args.output.clone(), args.label.as_deref()).and_then(|path| {
            capture_once(mode, &path, args.wait, args.udid.as_deref()).map(|()| path)
        });
        let path = match attempt {
            Ok(path) => path,
            Err(m) => {
                let mut fail = Fail::classify(Some(name), m);
                // A mid-burst failure still reports what was saved.
                if !captures.is_empty() {
                    fail.raw_fields.push(("captures", captures_json(&captures)));
                }
                if !attempts.is_empty() {
                    fail.raw_fields.push(("attempts", attempts_json(&attempts)));
                }
                return Err(fail);
            }
        };
        captures.push(finish_capture(&path));
    }
    Ok(Outcome {
        mode: Some(name),
        label: args.label,
        captures,
        attempts,
        duration_ms: started.elapsed().as_millis(),
    })
}

fn run_setup(rest: &[String]) -> Result<bool, String> {
    let mut section = None;
    let mut check_only = false;
    let mut json_output = false;
    for arg in rest {
        match arg.as_str() {
            "--check" => check_only = true,
            "--json" => json_output = true,
            other => {
                if section.is_some() {
                    return Err(format!(
                        "setup takes at most one section, got a second: {other}"
                    ));
                }
                section = Some(setup::Section::parse(other).ok_or(format!(
                    "Unknown setup section: {other} (expected mirror, clipboard, device, or remote)"
                ))?);
            }
        }
    }
    if json_output && !check_only {
        return Err("--json requires --check (interactive setup has no JSON form)".to_string());
    }
    setup::run(section, check_only, json_output)
}

/// List USB-connected devices. With `json`, usbmux's own JSON array passes
/// through verbatim; text mode renders one line per device.
fn run_devices(rest: &[String], json_output: bool) -> Result<(), Fail> {
    for arg in rest {
        if arg != "--json" {
            return Err(Fail::usage(format!(
                "Unknown argument for devices: {arg} (only --json applies)"
            )));
        }
    }
    let raw = device::list_devices_raw().map_err(|m| Fail::classify(Some("device"), m))?;
    if json_output {
        println!("{raw}");
        return Ok(());
    }
    let objects = device::split_top_level_objects(&raw);
    if objects.is_empty() {
        return Err(Fail::classify(
            Some("device"),
            "No iPhone detected over USB. Plug the phone in with a cable and unlock it \
             once to confirm Trust if prompted."
                .to_string(),
        ));
    }
    for obj in objects {
        let field =
            |key: &str| device::extract_string_field(obj, key).unwrap_or_else(|| "?".to_string());
        println!(
            "{}\t{} ({}, iOS {}) {}",
            field("Identifier"),
            field("DeviceName"),
            field("ProductType"),
            field("ProductVersion"),
            field("ConnectionType"),
        );
    }
    Ok(())
}

fn run_config(rest: &[String], json_output: bool) -> Result<(), String> {
    let rest: Vec<&str> = rest
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect();
    match rest.as_slice() {
        [] => {
            if json_output {
                println!("{}", config::show_json());
            } else {
                config::show();
            }
            Ok(())
        }
        ["dir", value] => {
            let path = config::set_default_dir(value)?;
            if json_output {
                println!(
                    "{}",
                    json::Obj::new()
                        .bool("ok", true)
                        .str("dir", &path.to_string_lossy())
                        .finish()
                );
            } else {
                println!("default screenshot directory set to {}", path.display());
            }
            Ok(())
        }
        _ => Err("usage: clios-screenshot config [dir <path>]".to_string()),
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // Even usage errors should come back as JSON when the caller asked for
    // it, so detect the flag before parsing can fail.
    let json_requested = argv.iter().any(|a| a == "--json");
    if argv.first().map(String::as_str) == Some("config") {
        match run_config(&argv[1..], json_requested) {
            Ok(()) => return,
            Err(message) => {
                eprintln!("error: {message}");
                if json_requested {
                    println!("{}", Fail::usage(message).to_json());
                }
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
                if json_requested {
                    println!("{}", Fail::usage(message).to_json());
                }
                std::process::exit(1);
            }
        }
    }

    if argv.first().map(String::as_str) == Some("devices") {
        match run_devices(&argv[1..], json_requested) {
            Ok(()) => return,
            Err(fail) => {
                eprintln!("error: {}", fail.message);
                if json_requested {
                    println!("{}", fail.to_json());
                }
                std::process::exit(1);
            }
        }
    }
    let result = parse_args()
        .and_then(|args| validate(&args).map(|()| args))
        .map_err(Fail::usage)
        .and_then(run);
    match result {
        Ok(outcome) => {
            if json_requested {
                println!("{}", outcome.to_json());
            } else if outcome.captures.len() == 1 {
                // Multi-capture runs already streamed their paths.
                println!("{}", outcome.last_path().display());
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

    fn parse(argv: &[&str]) -> Result<Args, String> {
        parse_args_from(argv.iter().map(|s| s.to_string()))
            .and_then(|args| validate(&args).map(|()| args))
    }

    #[test]
    fn generated_filenames_are_unique_within_same_second() {
        let first = output_filename(None);
        let second = output_filename(None);
        assert_ne!(first, second);
        assert!(first.starts_with("clios-screenshot-"));
        assert!(first.ends_with(".png"));
    }

    #[test]
    fn labeled_filenames_keep_the_last_glob_invariant() {
        let name = output_filename(Some("login-error"));
        assert!(name.starts_with("clios-screenshot-login-error-"));
        assert!(name.ends_with(".png"));
    }

    #[test]
    fn sanitize_label_slugs_messy_input() {
        assert_eq!(sanitize_label("Login Error!").unwrap(), "login-error");
        assert_eq!(sanitize_label("__a--b__").unwrap(), "a-b");
        assert_eq!(
            sanitize_label("Onboarding Step 3").unwrap(),
            "onboarding-step-3"
        );
        assert_eq!(sanitize_label("héllo").unwrap(), "h-llo");
    }

    #[test]
    fn sanitize_label_rejects_empty_results() {
        assert!(sanitize_label("!!!").is_err());
        assert!(sanitize_label("").is_err());
        assert_eq!(sanitize_label("émoji 📱").unwrap(), "moji");
    }

    #[test]
    fn sanitize_label_caps_length_without_trailing_dash() {
        let long = "a-".repeat(40); // sanitizes to a-a-a-..., truncation lands on a dash
        let slug = sanitize_label(&long).unwrap();
        assert!(slug.len() <= 40);
        assert!(!slug.ends_with('-'));
    }

    #[test]
    fn parse_accepts_label_delay_and_json_together() {
        let args = parse(&["--device", "--json", "--label", "My Shot", "--delay", "1.5"]).unwrap();
        assert!(args.json);
        assert_eq!(args.label.as_deref(), Some("my-shot"));
        assert_eq!(args.delay, 1.5);
    }

    #[test]
    fn parse_rejects_bad_delay_values() {
        assert!(parse(&["--delay", "-1"]).is_err());
        assert!(parse(&["--delay", "abc"]).is_err());
        assert!(parse(&["--delay"]).is_err());
    }

    #[test]
    fn parse_bounds_time_values_instead_of_panicking() {
        // 1e100 seconds would overflow Duration::from_secs_f64 and panic.
        assert!(parse(&["--delay", "1e100"]).is_err());
        assert!(parse(&["--delay", "86401"]).is_err());
        assert!(parse(&["--delay", "86400"]).is_ok());
        assert!(parse(&["--count", "2", "--interval", "1e100"]).is_err());
        assert!(parse(&["--count", "2", "--interval", "86400"]).is_ok());
        // u64::MAX seconds would overflow Instant + Duration deadline math.
        assert!(parse(&["--clipboard", "--wait", "18446744073709551615"]).is_err());
        assert!(parse(&["--clipboard", "--wait", "86401"]).is_err());
        assert!(parse(&["--clipboard", "--wait", "86400"]).is_ok());
    }

    #[test]
    fn validate_rejects_capture_flags_with_last() {
        assert!(parse(&["--last", "--label", "x"]).is_err());
        assert!(parse(&["--last", "--delay", "1"]).is_err());
        assert!(parse(&["--last", "--wait", "5"]).is_err());
        assert!(parse(&["--last", "--json"]).is_ok());
    }

    #[test]
    fn validate_keeps_wait_mode_rule() {
        assert!(parse(&["--device", "--wait", "5"]).is_err());
        assert!(parse(&["--wait", "5"]).is_err());
        assert!(parse(&["--clipboard", "--wait", "5"]).is_ok());
        assert!(parse(&["--remote", "--wait", "5"]).is_ok());
    }

    #[test]
    fn parse_rejects_conflicting_modes() {
        assert!(parse(&["--clipboard", "--device"]).is_err());
    }

    #[test]
    fn parse_accepts_count_and_interval_for_batch_modes() {
        let args = parse(&["--count", "3", "--interval", "0.5"]).unwrap();
        assert_eq!(args.count, 3);
        assert_eq!(args.interval, Some(0.5));
        assert!(parse(&["--device", "--count", "2"]).is_ok());
    }

    #[test]
    fn parse_rejects_bad_count_values() {
        assert!(parse(&["--count", "0"]).is_err());
        assert!(parse(&["--count", "-2"]).is_err());
        assert!(parse(&["--count", "abc"]).is_err());
        assert!(parse(&["--count"]).is_err());
    }

    #[test]
    fn validate_rejects_count_for_manual_modes() {
        assert!(parse(&["--clipboard", "--count", "2"]).is_err());
        assert!(parse(&["--remote", "--count", "2"]).is_err());
        assert!(parse(&["--last", "--count", "2"]).is_err());
    }

    #[test]
    fn validate_rejects_interval_without_count() {
        assert!(parse(&["--interval", "1"]).is_err());
        assert!(parse(&["--count", "1", "--interval", "1"]).is_err());
        assert!(parse(&["--interval", "0"]).is_err());
    }

    #[test]
    fn validate_rejects_count_with_fixed_output_file() {
        assert!(parse(&["--count", "2", "-o", "/tmp/fixed.png"]).is_err());
        assert!(parse(&["--count", "2", "-o", "/tmp/somewhere/"]).is_ok());
    }

    #[test]
    fn validate_udid_needs_device_or_auto() {
        assert!(parse(&["--udid", "ABC"]).is_err());
        assert!(parse(&["--clipboard", "--udid", "ABC"]).is_err());
        assert!(parse(&["--remote", "--udid", "ABC"]).is_err());
        assert!(parse(&["--udid"]).is_err());
        assert_eq!(
            parse(&["--device", "--udid", "ABC"])
                .unwrap()
                .udid
                .as_deref(),
            Some("ABC")
        );
        assert!(parse(&["--auto", "--udid", "ABC"]).is_ok());
    }

    #[test]
    fn validate_auto_conflicts() {
        assert!(parse(&["--auto", "--device"]).is_err());
        assert!(parse(&["--auto", "--clipboard"]).is_err());
        assert!(parse(&["--auto", "--remote"]).is_err());
        assert!(parse(&["--auto", "--last"]).is_err());
    }

    #[test]
    fn validate_auto_accepts_the_full_flag_set() {
        let args = parse(&[
            "--auto",
            "-o",
            "/tmp/x/",
            "--json",
            "--label",
            "y",
            "--delay",
            "1",
            "--count",
            "2",
            "--interval",
            "0.5",
            "--wait",
            "30",
        ])
        .unwrap();
        assert!(args.auto && args.json);
        assert_eq!(args.wait, 30, "--wait bounds the remote leg under --auto");
    }

    // --- auto engine (probes/attempts injected, no hardware) ---

    fn leg<'a>(
        mode: Mode,
        probe: impl Fn() -> Result<(), String> + 'a,
        attempt: impl Fn() -> Result<PathBuf, String> + 'a,
    ) -> AutoLeg<'a> {
        AutoLeg {
            mode,
            probe: Box::new(probe),
            attempt: Box::new(attempt),
        }
    }

    fn story(attempts: &[Attempt]) -> Vec<(&'static str, &'static str)> {
        attempts.iter().map(|a| (a.mode, a.outcome)).collect()
    }

    #[test]
    fn auto_engine_stops_at_first_success() {
        let (attempts, result) = run_auto_engine(vec![
            leg(Mode::Mirror, || Ok(()), || Ok(PathBuf::from("/tmp/a.png"))),
            leg(
                Mode::Device,
                || panic!("must not probe past a win"),
                || unreachable!(),
            ),
        ]);
        let (mode, path) = result.unwrap();
        assert!(mode == Mode::Mirror && path == Path::new("/tmp/a.png"));
        assert_eq!(story(&attempts), [("mirror", "ok")]);
    }

    #[test]
    fn auto_engine_skips_unready_legs() {
        let (attempts, result) = run_auto_engine(vec![
            leg(
                Mode::Mirror,
                || Err("no permission".into()),
                || unreachable!(),
            ),
            leg(Mode::Device, || Ok(()), || Ok(PathBuf::from("/tmp/b.png"))),
        ]);
        assert_eq!(result.unwrap().0, Mode::Device);
        assert_eq!(story(&attempts), [("mirror", "skipped"), ("device", "ok")]);
        assert_eq!(attempts[0].detail, "no permission");
    }

    #[test]
    fn auto_engine_falls_through_failed_attempts() {
        let (attempts, result) = run_auto_engine(vec![
            leg(Mode::Mirror, || Ok(()), || Err("window vanished".into())),
            leg(Mode::Device, || Ok(()), || Ok(PathBuf::from("/tmp/c.png"))),
        ]);
        assert_eq!(result.unwrap().0, Mode::Device);
        assert_eq!(story(&attempts), [("mirror", "failed"), ("device", "ok")]);
    }

    #[test]
    fn auto_engine_reports_when_everything_skips() {
        let (attempts, result) = run_auto_engine(vec![
            leg(Mode::Mirror, || Err("a".into()), || unreachable!()),
            leg(Mode::Device, || Err("b".into()), || unreachable!()),
            leg(Mode::Remote, || Err("c".into()), || unreachable!()),
        ]);
        assert!(result.is_err());
        assert_eq!(
            story(&attempts),
            [
                ("mirror", "skipped"),
                ("device", "skipped"),
                ("remote", "skipped")
            ]
        );
    }

    #[test]
    fn auto_engine_reports_mixed_skip_and_fail() {
        let (attempts, result) = run_auto_engine(vec![
            leg(
                Mode::Mirror,
                || Err("no permission".into()),
                || unreachable!(),
            ),
            leg(Mode::Device, || Ok(()), || Err("tunnel down".into())),
            leg(Mode::Remote, || Ok(()), || Err("timed out".into())),
        ]);
        assert!(result.is_err());
        assert_eq!(
            story(&attempts),
            [
                ("mirror", "skipped"),
                ("device", "failed"),
                ("remote", "failed")
            ]
        );
        assert_eq!(attempts[2].detail, "timed out");
    }

    #[test]
    fn auto_engine_handles_empty_leg_list() {
        let (attempts, result) = run_auto_engine(Vec::new());
        assert!(attempts.is_empty() && result.is_err());
    }

    #[test]
    fn auto_legs_exclude_remote_for_batch_captures() {
        let mut args = parse(&["--auto"]).unwrap();
        assert_eq!(build_auto_legs(&args).len(), 3);
        args.count = 3;
        let legs = build_auto_legs(&args);
        assert_eq!(
            legs.len(),
            2,
            "remote needs a human-free repeat, excluded from bursts"
        );
        assert!(legs.iter().all(|l| l.mode != Mode::Remote));
    }

    #[test]
    fn auto_legs_with_udid_skip_mirror_and_remote() {
        let args = parse(&["--auto", "--udid", "ABC"]).unwrap();
        let legs = build_auto_legs(&args);
        assert_eq!(
            legs.len(),
            3,
            "legs stay visible so attempts tell the story"
        );
        let mirror_reason = (legs[0].probe)().unwrap_err();
        assert!(mirror_reason.contains("--udid"), "got: {mirror_reason}");
        let remote_reason = (legs[2].probe)().unwrap_err();
        assert!(remote_reason.contains("--udid"), "got: {remote_reason}");
    }

    #[test]
    fn newest_screenshot_ignores_non_file_decoys() {
        let dir = test_dir("last-decoy");
        let real = dir.join("clios-screenshot-real.png");
        fs::write(&real, b"png").unwrap();
        // Created after the real file, so it would win on mtime alone.
        fs::create_dir(dir.join("clios-screenshot-decoy.png")).unwrap();
        assert_eq!(newest_screenshot(&dir).unwrap(), real);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn newest_screenshot_errors_when_only_decoys_match() {
        let dir = test_dir("last-decoy-only");
        fs::create_dir(dir.join("clios-screenshot-x.png")).unwrap();
        assert!(newest_screenshot(&dir).is_err());
        let _ = fs::remove_dir_all(dir);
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
