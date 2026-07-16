//! Persistent settings, stored as simple `key=value` lines in
//! `~/.config/clios-screenshot/config`. Currently the only key is `dir`,
//! the default screenshot destination.

use std::path::{Path, PathBuf};

const DIR_KEY: &str = "dir";

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))?;
    Some(base.join("clios-screenshot").join("config"))
}

fn read_key(key: &str) -> Option<String> {
    let content = std::fs::read_to_string(config_path()?).ok()?;
    content.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == key && !v.trim().is_empty()).then(|| v.trim().to_string())
    })
}

/// The configured default screenshot directory, if any.
pub fn default_dir() -> Option<PathBuf> {
    read_key(DIR_KEY).map(PathBuf::from)
}

/// Persist `dir` as the default screenshot destination. The directory is
/// created and the stored path is absolute, so later invocations from any
/// cwd resolve to the same place.
pub fn set_default_dir(dir: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(dir);
    std::fs::create_dir_all(&path)
        .map_err(|e| format!("Cannot create directory {}: {e}", path.display()))?;
    let path = path
        .canonicalize()
        .map_err(|e| format!("Cannot resolve {}: {e}", path.display()))?;

    let config = config_path().ok_or("Cannot locate a home directory for the config file")?;
    if let Some(parent) = config.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    let mut lines: Vec<String> = std::fs::read_to_string(&config)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.split_once('=').map(|(k, _)| k.trim()) != Some(DIR_KEY))
        .map(str::to_string)
        .collect();
    lines.push(format!("{DIR_KEY}={}", path.display()));
    std::fs::write(&config, lines.join("\n") + "\n")
        .map_err(|e| format!("Cannot write {}: {e}", config.display()))?;
    Ok(path)
}

/// The `config` JSON report: each destination layer plus the one that wins
/// (the -o flag, being per-invocation, is the caller's own knowledge).
pub fn show_json() -> String {
    let env_dir = std::env::var("CLIOS_SCREENSHOT_DIR").ok();
    let configured = default_dir();
    let effective = env_dir
        .clone()
        .map(PathBuf::from)
        .or_else(|| configured.clone())
        .unwrap_or_else(|| PathBuf::from("."));
    crate::json::Obj::new()
        .bool("ok", true)
        .opt_str("env_dir", env_dir.as_deref())
        .opt_str(
            "configured_dir",
            configured.as_deref().map(Path::to_string_lossy).as_deref(),
        )
        .str("effective_dir", &effective.to_string_lossy())
        .finish()
}

/// Print the effective destination and where each layer comes from.
pub fn show() {
    println!("destination resolution order:");
    println!("  1. -o/--output flag        (per invocation)");
    match std::env::var("CLIOS_SCREENSHOT_DIR") {
        Ok(v) => println!("  2. CLIOS_SCREENSHOT_DIR    = {v}   <- active"),
        Err(_) => println!("  2. CLIOS_SCREENSHOT_DIR    (not set)"),
    }
    match default_dir() {
        Some(d) => println!("  3. configured dir          = {}", d.display()),
        None => println!(
            "  3. configured dir          (not set; set with: clios-screenshot config dir <path>)"
        ),
    }
    println!("  4. current directory");
}
