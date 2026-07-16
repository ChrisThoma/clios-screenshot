---
name: clios-screenshot
description: Grab a screenshot of the user's iPhone via the clios-screenshot CLI. Picks the best capture mode automatically (iPhone Mirroring window, USB device, or remote trigger) and reports results as JSON. Use when the user says "grab a screenshot", "screenshot my iPhone/phone", "what's on my phone screen", or wants to show what an iOS app they're testing looks like right now.
---

# clios-screenshot

Capture the user's iPhone screen and look at it.

## Capture

```
clios-screenshot --auto --json -o <dir>/ [--label <slug>]
```

`--auto` probes mirror → USB device → remote trigger and uses the first mode that's ready (clipboard is never auto-selected). Stdout is one JSON object:

- `ok: true` → read the PNG at `path`. Also present: `mode` (what was used), `width`, `height`, `bytes`, `duration_ms`, and `attempts[]` (`{mode, outcome, detail}` for each probed leg).
- `ok: false` → `{code, message, hint, retryable}`. If `retryable: true` (`no_window`, `timeout`, `no_clipboard_image`, `capture_failed`), do what `hint` says and retry once. Otherwise see Fallback / Diagnostics.

Use the session scratchpad as `<dir>` unless the user wants the file somewhere specific. Pass `--label` with a short slug describing the shot (it becomes part of the filename). Then read the image and answer the user's actual question; otherwise briefly describe it and note where it was saved.

**Check the image, not just `ok`**: a mirror capture of a dark "iPhone in Use — lock your iPhone to connect" (or "Connecting…") placeholder means the phone is unlocked and mirroring is paused. That's not a real screenshot — retry with `--device` (USB) or `--remote`, or use the clipboard fallback below.

## Fallback: clipboard

If every auto leg fails or is skipped, clipboard capture always works but needs one tap from the user. Tell them: "take a screenshot on the phone and tap Copy", then run:

```
clios-screenshot --clipboard --wait 30 --json -o <dir>/
```

## Useful options

- `--delay <secs>` — wait before capturing (let UI settle after an action).
- `--count <N> [--interval <secs>]` — burst capture (mirror/device only; `-o` must be a directory); JSON gains `count` + `captures[]`.
- `clios-screenshot devices [--json]` — list connected iPhones; pass `--udid <UDID>` to `--auto`/`--device` when more than one is attached.
- `--last -o <dir>/` — re-print the newest existing screenshot without capturing.
- Explicit modes `--device` / `--remote` / `--clipboard` when the user asks for one specifically.

## Diagnostics

`clios-screenshot setup --check --json` — read-only per-mode readiness report (`modes[].ready`, failing `checks[].detail`); safe to run any time. Fixes that need interaction: the **user** runs `clios-screenshot setup` in their own terminal.

Cases the JSON `hint` doesn't fully cover:

- **"window exists but is not on screen"** — iPhone Mirroring is minimized: `open -a "iPhone Mirroring"`, retry.
- **Empty capture / "produced no image"** — the terminal lacks Screen Recording permission: System Settings > Privacy & Security > Screen & System Audio Recording.
- **Capture shows a setup wizard** — iPhone Mirroring has never been paired; the user finishes the wizard once.

## If the binary is missing

Try `~/Development/ios_screenshot/target/release/clios-screenshot`; if that doesn't exist either: `cargo install clios-screenshot` (or `cargo install --path ~/Development/ios_screenshot`).
