# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [0.5.2] - 2026-12-27

### Changed
- Tunnel errors on iOS 17+ now say to run `pipx upgrade pymobiledevice3`
  first: version 10 and later makes its own tunnel without root. Running
  `sudo pymobiledevice3 remote tunneld` is the fallback for older versions.
  The `tunnel_required` code and the JSON shape are unchanged.
- The README lists what iPhone Mirroring needs: iOS 18+, a Mac with Apple
  silicon or a T2 chip, and not available in the EU.

## [0.5.1] - 2026-07-16

### Changed
- The agent skill's binary-missing fallback no longer references a
  developer-machine path; it points straight at
  `cargo install clios-screenshot`. Docs-only; the binary is unchanged.

## [0.5.0] - 2026-07-16

### Added
- `--udid` now composes with `--auto`: the chain is pinned to the device
  leg (mirror and remote report a skip in `attempts` explaining why), and
  only the exact identifier satisfies the probe — no silent fallback to a
  different phone.
- `config --json` and `config dir <path> --json`: the destination layers
  (`env_dir`, `configured_dir`, `effective_dir`) as one JSON object, and
  JSON usage errors for the `config` subcommand.
- A Claude Code agent skill at `skills/clios-screenshot/` built on the
  `--auto --json` interface; install by symlinking it into
  `~/.claude/skills/`.

### Changed
- Clipboard and remote captures write atomically (temp file + rename), so
  an interrupted capture can never truncate an existing screenshot or
  expose a partial image.
- `--delay`, `--interval`, and `--wait` are bounded at 86400 seconds;
  oversized values are `usage` errors instead of Duration-arithmetic
  panics that broke the `--json` error contract.

### Fixed
- `--last` no longer picks a directory (or other non-file) whose name
  matches the screenshot pattern.
- `setup` rejects multiple section arguments instead of silently using
  the last one.

## [0.4.0] - 2026-07-16

### Added
- `--json` on every command: exactly one JSON object on stdout, with stable
  error codes and a `retryable` field for scripting and agents.
- `--auto`: probes mirror, USB device, and remote in order and captures with
  the first mode that's ready, narrating each decision on stderr; `--json`
  reports the full story in an `attempts` array.
- `devices` subcommand (with `--json`) listing trusted USB devices, and
  `--udid` to target a specific one.
- `--count` and `--interval` for batch capture (mirror/device); paths stream
  one per line as each capture lands.
- `--label` to slug the filename and `--delay` to let the UI settle.
- `setup --check`: a read-only pass/fail health report per mode, with a
  `--json` variant reporting per-mode readiness.
- `config dir` for a persistent screenshot destination
  (`-o` > `CLIOS_SCREENSHOT_DIR` > configured dir > cwd).
- A documented agent/scripting interface, plus a CLI integration test
  harness with PATH shims and cross-feature tests.

### Changed
- PNG width/height in `--json` output are read from the file's own IHDR
  header, so blank or wrong-screen grabs can be caught.

## [0.3.0] - 2026-07-16

### Added
- `setup` command: walks every mode interactively, checks prerequisites,
  fixes what it can (opens the right Settings pane, generates the trigger and
  capture shortcuts), and ends each section with a live test capture.
- Progress narration on stderr for remote, clipboard, and app-launch waits.

### Changed
- Rewritten `--help` and README.
- Remote capture waits 2 seconds before the screenshot so the Focus pill and
  banners clear the frame.

### Fixed
- Silent capture failures caused by hidden temp files.

## [0.2.0] - 2026-07-16

### Added
- `--clipboard`: screenshot on the phone, Universal Clipboard delivers it to
  the Mac.
- `--device`: direct USB capture via pymobiledevice3, even mid-interaction.
- `--remote`: the Mac flips a dedicated Focus; the phone screenshots itself
  and sends the image back wirelessly, leaving nothing behind.

### Fixed
- Filename collisions and file-writing races.

## [0.1.0] - 2026-07-16

### Added
- Initial release: capture the iPhone Mirroring window from the terminal
  with a zero-dependency Rust binary. The saved PNG's absolute path is
  always the last line on stdout.

[0.5.2]: https://github.com/ChrisThoma/clios-screenshot/releases/tag/v0.5.2
[0.5.1]: https://github.com/ChrisThoma/clios-screenshot/releases/tag/v0.5.1
[0.5.0]: https://github.com/ChrisThoma/clios-screenshot/releases/tag/v0.5.0
[0.4.0]: https://github.com/ChrisThoma/clios-screenshot/releases/tag/v0.4.0
[0.3.0]: https://github.com/ChrisThoma/clios-screenshot/commit/ab4aad8
[0.2.0]: https://github.com/ChrisThoma/clios-screenshot/commit/05c3cd5
[0.1.0]: https://github.com/ChrisThoma/clios-screenshot/commit/d186060
