//! clios-screenshot: screenshot your iPhone from the terminal by capturing
//! Apple's iPhone Mirroring window.
//!
//! Contract: on success the absolute path of the saved image is the last
//! line printed to stdout. Everything else goes to stderr.

mod capture;
mod ffi;
mod window;

use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "\
clios-screenshot — screenshot your iPhone via Apple's iPhone Mirroring

USAGE:
    clios-screenshot [OPTIONS]

OPTIONS:
    -o, --output <PATH>   Save to this file, or into this directory if PATH
                          is an existing directory (or ends with '/')
        --last            Print the newest existing screenshot instead of
                          capturing a new one
    -h, --help            Show this help
    -V, --version         Show version

ENVIRONMENT:
    CLIOS_SCREENSHOT_DIR  Default directory for screenshots (default: cwd)

On success the absolute path of the image is the last line on stdout.

Requires macOS 15+ with iPhone Mirroring set up, and Screen Recording
permission for the terminal running this command.";

struct Args {
    output: Option<PathBuf>,
    last: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        output: None,
        last: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" | "--output" => {
                let value = it.next().ok_or(format!("{arg} requires a path"))?;
                args.output = Some(PathBuf::from(value));
            }
            "--last" => args.last = true,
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

/// Resolve where the new screenshot should be written.
fn resolve_output(output: Option<PathBuf>) -> Result<PathBuf, String> {
    let filename = format!("clios-screenshot-{}.png", timestamp());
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
        let dir = args.output.unwrap_or_else(default_dir);
        return newest_screenshot(&dir);
    }

    let window = window::find_mirroring_window()?;
    for warning in window::preflight_warnings(&window) {
        eprintln!("warning: {warning}");
    }

    let path = resolve_output(args.output)?;
    capture::capture_window(window.id, &path)?;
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
