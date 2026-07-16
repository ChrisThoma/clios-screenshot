//! clios-screenshot: screenshot your iPhone from the terminal by capturing
//! Apple's iPhone Mirroring window.
//!
//! Contract: on success the absolute path of the saved image is the last
//! line printed to stdout. Everything else goes to stderr.

mod capture;
mod clipboard;
mod device;
mod ffi;
mod remote;
mod window;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static FILENAME_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const USAGE: &str = "\
clios-screenshot — screenshot your iPhone via Apple's iPhone Mirroring

USAGE:
    clios-screenshot [OPTIONS]

OPTIONS:
    -o, --output <PATH>   Save to this file, or into this directory if PATH
                          is an existing directory (or ends with '/')
        --last            Print the newest existing screenshot instead of
                          capturing a new one. With -o, PATH is read as a
                          directory unless it names an existing file.
        --clipboard       Save the image on the Mac clipboard instead of
                          capturing the mirroring window. Combine with an
                          on-phone screenshot + Copy (Universal Clipboard)
                          to capture while the phone is unlocked, at native
                          device resolution.
        --device          Capture directly from the USB-connected iPhone via
                          pymobiledevice3 (optional install). Works while the
                          phone is unlocked and in use; native resolution.
        --remote          Trigger an on-phone screenshot via a Focus-based
                          Shortcuts automation and collect it over Universal
                          Clipboard. Wireless, zero taps; see README for the
                          one-time setup.
        --wait <SECS>     With --clipboard/--remote: wait up to SECS for the
                          image to arrive (default: --remote waits 30)
    -h, --help            Show this help
    -V, --version         Show version

ENVIRONMENT:
    CLIOS_SCREENSHOT_DIR  Default directory for screenshots (default: cwd)

On success the absolute path of the image is the last line on stdout.

Requires macOS 15+ with iPhone Mirroring set up, and Screen Recording
permission for the terminal running this command.";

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
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        output: None,
        last: false,
        mode: Mode::Mirror,
        wait: 0,
    };
    let set_mode = |args: &mut Args, mode: Mode, flag: &str| {
        if args.mode != Mode::Mirror {
            return Err(format!("{flag} conflicts with an earlier mode flag"));
        }
        args.mode = mode;
        Ok(())
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => {
                let value = it.next().ok_or(format!("{arg} requires a path"))?;
                args.output = Some(PathBuf::from(value));
            }
            "--last" => args.last = true,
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

fn run() -> Result<PathBuf, String> {
    let args = parse_args()?;

    if args.last {
        let dir = resolve_last_dir(args.output);
        return newest_screenshot(&dir);
    }

    if args.wait > 0 && !matches!(args.mode, Mode::Clipboard | Mode::Remote) {
        return Err("--wait only applies to --clipboard and --remote".to_string());
    }

    let path = resolve_output(args.output)?;
    match args.mode {
        Mode::Clipboard => clipboard::capture_clipboard(&path, args.wait)?,
        Mode::Device => device::capture_device(&path)?,
        Mode::Remote => remote::capture_remote(&path, args.wait)?,
        Mode::Mirror => {
            let window = window::find_mirroring_window()?;
            for warning in window::preflight_warnings(&window) {
                eprintln!("warning: {warning}");
            }
            capture::capture_window(window.id, &path)?;
        }
    }
    Ok(path)
}

fn main() {
    match run() {
        Ok(path) => println!("{}", absolute(&path).display()),
        Err(message) => {
            eprintln!("error: {message}");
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
