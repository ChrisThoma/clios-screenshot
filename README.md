# clios-screenshot

Screenshot your iPhone from the Mac terminal — no cables, no reverse-engineered
protocols, no dependencies.

Instead of talking to the device over USB, `clios-screenshot` captures Apple's
own **iPhone Mirroring** window using only macOS system facilities: a
hand-written CoreGraphics binding to find the window, and the system
`screencapture` binary to grab it. The crate has **zero dependencies**.

```console
$ clios-screenshot
/Users/you/clios-screenshot-20260716-102616.png
```

The absolute path of the saved PNG is always the last line on stdout, so it
composes cleanly with scripts and agents:

```console
$ open "$(clios-screenshot)"
```

## Install

```console
$ cargo install clios-screenshot
```

Or from a checkout: `cargo install --path .`

## One-time setup

1. **iPhone Mirroring** (macOS 15+): open the app once and pair it with your
   iPhone (same Apple ID, phone locked and nearby).
2. **Screen Recording permission**: the first capture will prompt; grant it to
   your terminal in System Settings → Privacy & Security → Screen & System
   Audio Recording.

After that, `clios-screenshot` launches iPhone Mirroring by itself when needed.

## Usage

```
clios-screenshot [OPTIONS]

  -o, --output <PATH>   Save to this file, or into this directory if PATH is
                        an existing directory (or ends with '/')
      --last            Print the newest existing screenshot instead of
                        capturing a new one
  -h, --help            Show help
  -V, --version         Show version

Environment:
  CLIOS_SCREENSHOT_DIR  Default directory for screenshots (default: cwd)
```

## Limitations

- Captures at the mirrored window's resolution (Retina-scaled), not the
  device's native pixels. Great for sharing and review; not for pixel-perfect
  asset work.
- iPhone only — macOS doesn't mirror iPads.
- Mirroring pauses while the phone is unlocked/in use; the capture will show
  the paused screen until you click Resume in the iPhone Mirroring window.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `window exists but is not on screen` | The iPhone Mirroring window is minimized or on another Space: `open -a "iPhone Mirroring"` |
| Capture is empty / "produced no image" | Grant Screen Recording permission to your terminal, then rerun |
| Capture shows "Connecting to iPhone…" | The session was still starting — run it again |
| Capture shows a setup wizard | Finish iPhone Mirroring's first-run pairing once |

## Why this approach?

Driving the iOS device protocols directly (usbmuxd → lockdown → RemoteXPC →
DVT) means either months of reverse-engineering or depending on someone else's
implementation of it. Letting Apple's iPhone Mirroring do the heavy lifting
keeps this tool tiny, wireless, and dependency-free.

## License

MIT
