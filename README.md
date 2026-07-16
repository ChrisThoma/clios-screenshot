# clios-screenshot

Screenshot your iPhone from the Mac terminal. Four capture modes cover every
situation — phone on the desk, phone in your hand, cable or no cable — and the
saved PNG's absolute path is always the last line on stdout, so it composes:

```console
$ open "$(clios-screenshot)"
```

The core is a zero-dependency Rust binary that drives Apple's own machinery
(iPhone Mirroring, `screencapture`, Universal Clipboard, Shortcuts) instead of
reverse-engineered device protocols.

## Install

```console
$ cargo install clios-screenshot
$ clios-screenshot setup
```

`setup` walks every mode interactively: it checks each prerequisite, fixes
what it can (opens the right Settings pane, generates the trigger shortcut,
offers to install optional tools), prints exact steps for what Apple keeps
manual, and finishes each section with a live test capture.

`clios-screenshot setup --check` prints a pass/fail report and changes
nothing — run it first if you just want to see where you stand.

## The four modes

| Mode | Phone state | Taps | Cable | Resolution |
| --- | --- | --- | --- | --- |
| *(default)* | locked, nearby | 0 | no | mirror window |
| `--clipboard` | any | 2–3 | no | native |
| `--device` | any | 0 | USB | native |
| `--remote` | any | 0 | no | native |

### Default — mirror capture

```console
$ clios-screenshot
```

Captures the iPhone Mirroring window, launching the app first if needed.
Best when the phone is sitting locked on your desk. Mirroring pauses while
the phone is unlocked and in use — that's what the other three modes are for.

### `--clipboard` — you copy, it saves

```console
$ clios-screenshot --clipboard --wait 30
```

Run it, then on the phone: screenshot (side buttons) → tap the thumbnail →
**Copy**. Universal Clipboard delivers it to the Mac and the command saves it
the moment it arrives. Without `--wait` it saves whatever image is already on
the clipboard. Requires Handoff on both devices (on by default).

### `--device` — direct USB capture

```console
$ clios-screenshot --device
```

Pulls the screenshot straight off the phone via
[pymobiledevice3](https://github.com/doronz88/pymobiledevice3), even
mid-interaction. One-time: `pipx install pymobiledevice3`, Developer Mode on
the phone, and on iOS 17+ a tunnel in a second terminal:
`sudo pymobiledevice3 remote tunneld` (leave it running). Every error message
names the missing piece.

### `--remote` — wireless, zero taps

```console
$ clios-screenshot --remote
```

The Mac flips a dedicated "Clios" Focus; your phone notices, screenshots
itself, copies the image, and turns the Focus back off; Universal Clipboard
delivers it. No messages sent, no files created — nothing left behind on the
phone.

One-time setup (`clios-screenshot setup remote` automates step 2 and guides
the rest):

1. Create a Focus named **Clios** (Settings → Focus → **+** → Custom) and
   enable **Share Across Devices**.
2. On the Mac, add a shortcut named **clios trigger** with the single action
   *Set Focus: Clios On* — `setup` generates this and opens it; you click
   *Add Shortcut* and point it at Clios.
3. On the iPhone, Shortcuts → Automation → **+**: trigger *When Clios turns
   On* (Run Immediately), actions *Take Screenshot* → *Copy to Clipboard* →
   *Set Focus: Clios Off*.

## Reference

```
clios-screenshot [MODE] [OPTIONS]
clios-screenshot setup [mirror|clipboard|device|remote] [--check]

-o, --output <PATH>   Save to PATH, or into it if it's a directory
    --wait <SECS>     --clipboard/--remote: wait for the image to arrive
    --last            Print the newest saved screenshot; capture nothing
```

| Environment variable | Meaning | Default |
| --- | --- | --- |
| `CLIOS_SCREENSHOT_DIR` | Output directory when `-o` is omitted | cwd |
| `CLIOS_SCREENSHOT_TRIGGER_SHORTCUT` | Mac shortcut `--remote` runs | `clios trigger` |

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| Capture is empty / "produced no image" | Grant Screen Recording to your terminal: System Settings → Privacy & Security → Screen & System Audio Recording |
| Mirror capture shows a paused/"Connecting" screen | Phone was in use or session was starting — use `--device`/`--remote`/`--clipboard`, or rerun |
| `window exists but is not on screen` | Un-minimize it: `open -a "iPhone Mirroring"` |
| `--device` mentions a tunnel | `sudo pymobiledevice3 remote tunneld` in another terminal, leave it running |
| `--remote` times out | Phone automation missing or Focus not shared across devices — `clios-screenshot setup remote` |
| Anything else | `clios-screenshot setup --check` |

## Notes

- macOS 15+ (iPhone Mirroring). Default mode is iPhone-only; `--device` also
  works with iPads.
- Mirror captures are at the mirroring window's Retina resolution; the other
  three modes give native device pixels.
- Why not talk to the phone directly? The iOS 17+ USB stack (RemoteXPC/DVT)
  is either months of reverse-engineering or a heavyweight dependency —
  letting Apple's own apps do the transport keeps the binary tiny and
  dependency-free, with pymobiledevice3 as an optional add-on for the USB
  path.

## License

MIT
