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

## Phone in your hand? (capture while unlocked)

iPhone Mirroring pauses whenever the phone is unlocked — so the default mode
can't see the screen you're actively using. Three ways around it, all at
**native device resolution**:

### `--clipboard` — manual, wireless, no setup

On the phone: screenshot (side buttons) → tap the thumbnail → **Copy**.
Universal Clipboard brings it to the Mac:

```console
$ clios-screenshot --clipboard            # image already copied
$ clios-screenshot --clipboard --wait 30  # start first, then copy on the phone
```

Needs Handoff enabled on both devices (it usually already is).

### `--device` — zero taps, USB cable

Captures straight from the phone via
[pymobiledevice3](https://github.com/doronz88/pymobiledevice3) (optional
runtime dependency, `pipx install pymobiledevice3`), even mid-interaction:

```console
$ clios-screenshot --device
```

Requires Developer Mode on the phone; on iOS 17+ a tunnel daemon must be
running (`sudo pymobiledevice3 remote tunneld`, leave it open). Error messages
walk you through whatever's missing.

### `--remote` — zero taps, wireless

A Focus-based Shortcuts automation: the Mac flips a dedicated Focus, the phone
notices, screenshots itself, copies the result, turns the Focus back off, and
Universal Clipboard delivers it. **No trigger messages, no leftover files —
zero residue on the phone.**

One-time setup:
1. Create a Focus named **Clios** (Settings → Focus → +). Enable Focus →
   **Share Across Devices**.
2. Mac Shortcuts app: shortcut named **clios trigger** with one action:
   *Set Focus* → turn **Clios** ON.
3. iPhone Shortcuts app → Automation: **When Clios Focus turns on** → *Run
   Immediately*, actions: *Take Screenshot* → *Copy to Clipboard* → *Set
   Focus: Clios OFF*.

```console
$ clios-screenshot --remote               # waits up to 30s by default
```

Override the trigger shortcut name with `CLIOS_SCREENSHOT_TRIGGER_SHORTCUT`.

## Limitations

- The default (mirroring) mode captures at the mirrored window's resolution
  (Retina-scaled), not native pixels, and pauses while the phone is
  unlocked/in use — use `--clipboard`, `--device`, or `--remote` for that
  (all native resolution).
- iPhone only — macOS doesn't mirror iPads (`--device` works for iPads,
  though).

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
