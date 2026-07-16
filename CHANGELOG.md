# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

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

[0.4.0]: https://github.com/ChrisThoma/clios-screenshot/releases/tag/v0.4.0
[0.3.0]: https://github.com/ChrisThoma/clios-screenshot/commit/ab4aad8
[0.2.0]: https://github.com/ChrisThoma/clios-screenshot/commit/05c3cd5
[0.1.0]: https://github.com/ChrisThoma/clios-screenshot/commit/d186060
